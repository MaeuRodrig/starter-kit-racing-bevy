//! Engine-free audio formulas for M7 (S1, S3, S5, S6, S7, S8).
//!
//! This module contains only pure math: no physics backend, no Bevy systems, no audio device.
//! Sample volume/pitch remaps follow Godot `origin/kit-Racing-godot/scripts/vehicle.gd:149-196`;
//! the 3-gear model and synth parameter mapping follow JS `origin/kit-Racing-js/js/Audio.js`.
//! Tuning values come from `crate::config::Tuning` so tuning a value changes `config.rs` only.

pub mod engine_synth;
pub mod impact;

use std::sync::Arc;

use bevy::audio::{
    AudioPlayer, AudioSinkPlayback, AudioSource, PlaybackMode, PlaybackSettings, SpatialAudioSink,
    Volume,
};
use bevy::prelude::*;

use self::engine_synth::{ENGINE_SYNTH_SAMPLE_RATE, EngineSynth, EngineSynthParams};
use self::impact::{ImpactSoundMode, ImpactSynth, ImpactSynthBank};
use crate::config::Tuning;
use crate::physics::{ImpactQueue, take_impacts};
use crate::scene_assets::AssetHandles;
use crate::vehicle::visuals::drift_intensity;
use crate::vehicle::{BodyTilt, VehicleBody, VehicleInput, VehicleState};

/// Linear interpolation matching Godot `lerp(from, to, weight) = from + (to - from) * weight`.
fn lerp(from: f32, to: f32, weight: f32) -> f32 {
    from + (to - from) * weight
}

/// Godot `remap(value, in_min, in_max, out_min, out_max)`:
/// `out_min + (value - in_min) * (out_max - out_min) / (in_max - in_min)`.
/// Source: `vehicle.gd:154,157,173,192` and JS `Audio.js:376,415`.
#[must_use]
pub fn remap(value: f32, in_min: f32, in_max: f32, out_min: f32, out_max: f32) -> f32 {
    out_min + (value - in_min) * (out_max - out_min) / (in_max - in_min)
}

/// Convert decibels to a linear amplitude: `10^(db / 20)`.
/// Godot `db_to_linear` (used by `AudioStreamPlayer3D.volume_db`, `vehicle.gd:154,173,192`).
#[must_use]
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Godot speed factor: `clamp(abs(linear_speed), 0.0, 1.0)` (`vehicle.gd:151`).
/// The shared plan speed `VehicleState.speed` is already 0..1; this still clamps and takes abs.
#[must_use]
pub fn engine_speed_factor(speed: f32) -> f32 {
    speed.abs().clamp(0.0, 1.0)
}

/// Godot throttle factor: `clamp(abs(input.z), 0.0, 1.0)` (`vehicle.gd:152`).
/// `input.z` is `VehicleInput.throttle` (S8).
#[must_use]
pub fn engine_throttle_factor(throttle: f32) -> f32 {
    throttle.abs().clamp(0.0, 1.0)
}

/// Engine volume target in dB: Godot `vehicle.gd:154`
/// `remap(speed_factor + throttle_factor * 0.5, 0.0, 1.5, -15.0, -5.0)`.
/// The input ceiling, dB floor/ceiling come from `Tuning`.
#[must_use]
pub fn engine_volume_db_target(speed: f32, throttle: f32, tuning: &Tuning) -> f32 {
    let speed_factor = engine_speed_factor(speed);
    let throttle_factor = engine_throttle_factor(throttle);
    remap(
        speed_factor + throttle_factor * 0.5,
        0.0,
        tuning.engine_volume_input_max,
        tuning.engine_volume_db_min,
        tuning.engine_volume_db_max,
    )
}

/// Engine volume smoothing step: Godot `vehicle.gd:155`
/// `lerp(volume_db, target_volume, delta * 5.0)`.
#[must_use]
pub fn engine_volume_db_step(current_db: f32, target_db: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp(current_db, target_db, delta * tuning.engine_volume_rate)
}

/// Engine pitch target: Godot `vehicle.gd:157-158`
/// `remap(speed_factor, 0.0, 1.0, 0.5, 3)`, then `+ 0.2` when `throttle_factor > 0.1`.
#[must_use]
pub fn engine_pitch_target(speed: f32, throttle: f32, tuning: &Tuning) -> f32 {
    let speed_factor = engine_speed_factor(speed);
    let throttle_factor = engine_throttle_factor(throttle);
    let mut target = remap(
        speed_factor,
        0.0,
        1.0,
        tuning.engine_pitch_min,
        tuning.engine_pitch_max,
    );
    if throttle_factor > tuning.engine_throttle_pitch_threshold {
        target += tuning.engine_throttle_pitch_bonus;
    }
    target
}

/// Engine pitch smoothing step: Godot `vehicle.gd:160`
/// `lerp(pitch_scale, target_pitch, delta * 2.0)`.
#[must_use]
pub fn engine_pitch_step(
    current_pitch: f32,
    target_pitch: f32,
    delta: f32,
    tuning: &Tuning,
) -> f32 {
    lerp(
        current_pitch,
        target_pitch,
        delta * tuning.engine_pitch_rate,
    )
}

/// Skid volume target in dB: Godot `vehicle.gd:163-173`.
/// Strict gate `drift_intensity > 0.25` (the shared `Tuning::drift_threshold`);
/// off is `-80.0 dB` (`Tuning::skid_volume_db_off`), otherwise
/// `remap(clamp(drift_intensity, 0.25, 2.0), 0.25, 2.0, -10.0, 0.0)`.
#[must_use]
pub fn skid_volume_db_target(intensity: f32, tuning: &Tuning) -> f32 {
    if intensity > tuning.drift_threshold {
        remap(
            intensity.clamp(tuning.drift_threshold, tuning.skid_intensity_max),
            tuning.drift_threshold,
            tuning.skid_intensity_max,
            tuning.skid_volume_db_min,
            tuning.skid_volume_db_max,
        )
    } else {
        tuning.skid_volume_db_off
    }
}

/// Skid volume smoothing step: Godot `vehicle.gd:176`
/// `lerp(volume_db, target_volume, 10.0 * delta)`.
#[must_use]
pub fn skid_volume_db_step(current_db: f32, target_db: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp(current_db, target_db, tuning.skid_volume_rate * delta)
}

/// Skid pitch target: Godot `vehicle.gd:175`
/// `clamp(abs(linear_speed), 1.0, 3.0)`.
#[must_use]
pub fn skid_pitch_target(speed: f32, tuning: &Tuning) -> f32 {
    speed
        .abs()
        .clamp(tuning.skid_pitch_min, tuning.skid_pitch_max)
}

/// Skid pitch smoothing step: Godot `vehicle.gd:175`
/// `lerp(pitch_scale, target, 0.1)` — a per-physics-frame lerp with no delta factor.
#[must_use]
pub fn skid_pitch_step(current_pitch: f32, target_pitch: f32, tuning: &Tuning) -> f32 {
    lerp(current_pitch, target_pitch, tuning.skid_pitch_rate)
}

/// Impact volume in dB: Godot `vehicle.gd:192-193`
/// `clampf(remap(impact_velocity, 0.0, 6.0, -20.0, 0.0), -20.0, 0.0)`.
/// Callers pass `|linear_velocity · body.basis.z|` (not abs'd here) so the clamp guards both ends.
#[must_use]
pub fn impact_volume_db(relative_speed: f32, tuning: &Tuning) -> f32 {
    remap(
        relative_speed,
        0.0,
        tuning.impact_max_velocity,
        tuning.impact_volume_db_min,
        tuning.impact_volume_db_max,
    )
    .clamp(tuning.impact_volume_db_min, tuning.impact_volume_db_max)
}

/// Off-screen gate: audible while the listener distance is at most `Tuning::audio_max_distance`
/// (the plan camera far plane, 60 m; S1 "no audio when off-screen").
#[must_use]
pub fn is_audible(distance: f32, tuning: &Tuning) -> bool {
    distance.abs() <= tuning.audio_max_distance
}

/// JS `Audio.js:24-30` `distanceCutoff(distance)`:
/// `clamp(24000 * (6 / max(distance, 6))^1.9, 1200, 24000)` Hz.
#[must_use]
pub fn distance_cutoff(distance: f32) -> f32 {
    const MAX_CUTOFF_HZ: f32 = 24_000.0;
    const MIN_CUTOFF_HZ: f32 = 1_200.0;
    const MIN_DISTANCE: f32 = 6.0;
    const FALLOFF: f32 = 1.9;
    let d = distance.max(MIN_DISTANCE);
    (MAX_CUTOFF_HZ * (MIN_DISTANCE / d).powf(FALLOFF)).clamp(MIN_CUTOFF_HZ, MAX_CUTOFF_HZ)
}

/// JS `Audio.js:328-331` engine load: forward throttle only, `clamp(max(0, throttle), 0, 1)`.
/// Brake/reverse must let RPM fall so downshifts can fire as the car decelerates.
#[must_use]
pub fn gear_model_load(throttle: f32) -> f32 {
    throttle.max(0.0).clamp(0.0, 1.0)
}

/// Three-gear RPM state from JS `Audio.js` (constructor state: rpm 0, gear 0, cooldown 0;
/// `Audio.js:110-118`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GearModel {
    /// RPM on the normalised 0..1.05 scale (JS `this.rpm`).
    pub rpm: f32,
    /// Current gear index `0..NUM_GEARS` (JS `this.gear`).
    pub gear: i32,
    /// Remaining seconds that block the next shift (JS `this.shiftCooldown`).
    pub shift_cooldown: f32,
}

/// One JS `Audio.js:333-358` update step of the 3-gear model:
///
/// - `absSpeed = clamp(|speed|, 0, 1)`, `load = gear_model_load(throttle)`
/// - `gearWindow = 1 / NUM_GEARS`; `inGear = clamp((absSpeed - gear * gearWindow) / gearWindow, 0, 1)`
/// - `targetRpm = clamp(inGear * 0.85 + load * 0.2, 0, 1.05)`
/// - rising rate `4 * (0.3 + load)`, falling rate `4`, `lerp(rpm, targetRpm, min(1, dt * rate))`
/// - decrement cooldown; when it reaches zero, upshift above 0.92 rpm in a non-top gear with
///   `load > 0.1` (rpm resets to 0.45), else downshift below 0.35 rpm above the bottom gear
///   (rpm resets to 0.78); either shift starts a 0.35 s cooldown.
pub fn step_gear_model(
    model: &mut GearModel,
    delta: f32,
    speed: f32,
    throttle: f32,
    tuning: &Tuning,
) {
    let abs_speed = engine_speed_factor(speed);
    let load = gear_model_load(throttle);

    let gear_count = tuning.engine_gear_count.max(1) as f32;
    let max_gear = tuning.engine_gear_count.saturating_sub(1) as i32;
    let gear_window = 1.0 / gear_count;
    let gear_start = model.gear as f32 * gear_window;
    let in_gear = ((abs_speed - gear_start) / gear_window).clamp(0.0, 1.0);

    let target_rpm = (in_gear * tuning.engine_in_gear_gain + load * tuning.engine_load_rpm_gain)
        .clamp(0.0, tuning.engine_rpm_clamp_max);

    let rate = if target_rpm > model.rpm {
        tuning.engine_rpm_rise_rate * (tuning.engine_rpm_rise_load_base + load)
    } else {
        tuning.engine_rpm_fall_rate
    };
    model.rpm = lerp(model.rpm, target_rpm, (delta * rate).min(1.0));

    model.shift_cooldown = (model.shift_cooldown - delta).max(0.0);

    if model.shift_cooldown == 0.0 {
        if model.rpm > tuning.engine_upshift_rpm
            && model.gear < max_gear
            && load > tuning.engine_upshift_load_gate
        {
            model.gear += 1;
            model.rpm = tuning.engine_upshift_rpm_reset;
            model.shift_cooldown = tuning.engine_shift_cooldown;
        } else if model.rpm < tuning.engine_downshift_rpm && model.gear > 0 {
            model.gear -= 1;
            model.rpm = tuning.engine_downshift_rpm_reset;
            model.shift_cooldown = tuning.engine_shift_cooldown;
        }
    }
}

/// Synth RPM parameter: JS `Audio.js:365`
/// `RPM_IDLE + (RPM_MAX - RPM_IDLE) * rpm` with `RPM_IDLE = 1000`, `RPM_MAX = 6700`
/// (`EngineWorklet.js:23-24`, `Tuning::synth_rpm_idle` / `synth_rpm_max`).
#[must_use]
pub fn synth_rpm(model: &GearModel, tuning: &Tuning) -> f32 {
    tuning.synth_rpm_idle + (tuning.synth_rpm_max - tuning.synth_rpm_idle) * model.rpm
}

/// Synth load parameter: JS `Audio.js:366-367`.
/// Throttle is cut to zero during the start-of-shift window
/// `shift_cooldown > SHIFT_COOLDOWN - SHIFT_CUT` (the "bra-ap braap" sputter), otherwise
/// forward throttle load `gear_model_load(throttle)`.
#[must_use]
pub fn synth_load(model: &GearModel, throttle: f32, tuning: &Tuning) -> f32 {
    let shifting = model.shift_cooldown > tuning.engine_shift_cooldown - tuning.engine_shift_cut;
    if shifting {
        0.0
    } else {
        gear_model_load(throttle)
    }
}

/// Synth gain target: JS `Audio.js:368`
/// `remap(absSpeed + load * 0.5, 0, 1.5, 0.06, 0.3)` with abs speed clamped to 0..1
/// and load from forward throttle.
#[must_use]
pub fn synth_gain_target(speed: f32, throttle: f32, tuning: &Tuning) -> f32 {
    let abs_speed = engine_speed_factor(speed);
    let load = gear_model_load(throttle);
    remap(
        abs_speed + load * 0.5,
        0.0,
        tuning.synth_gain_input_max,
        tuning.synth_gain_min,
        tuning.synth_gain_max,
    )
}

/// Synth gain exponential approach step for WebAudio
/// `gain.setTargetAtTime(target, now, timeConstant)` (JS `Audio.js:369`, time constant 0.08):
/// `current + (target - current) * (1 - exp(-delta / timeConstant))`.
#[must_use]
pub fn synth_gain_step(current: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    let time_constant = tuning.synth_gain_time_constant;
    let factor = 1.0 - (-delta / time_constant).exp();
    current + (target - current) * factor
}

// ---------------------------------------------------------------------------
// Runtime audio state and pure-state update systems (plan §3.3 `EngineAudioState`)
// ---------------------------------------------------------------------------

/// Game-owned audio listener marker; T4 attaches it to the follow camera beside Bevy's
/// `SpatialListener`. [`update_listener_distance`] reads its `GlobalTransform`.
#[derive(Component)]
pub struct AudioListener;

/// One pending impact one-shot request produced from an [`ImpactEvent`](crate::physics::ImpactEvent).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactRequest {
    /// Relative contact speed in m/s (`ImpactEvent::relative_speed`).
    pub relative_speed: f32,
    /// Impact volume in dB from [`impact_volume_db`] (Godot `vehicle.gd:192`).
    pub volume_db: f32,
    /// World-space contact midpoint (`ImpactEvent::point`).
    pub point: Vec3,
}

/// Runtime audio state shared by the update systems and (in T4) the playback systems; the
/// plan's `EngineAudioState` resource (§3.3). Pure data: no audio handles or device types.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct AudioState {
    /// Current engine sample volume in dB (Godot `EngineSound.volume_db`).
    pub engine_volume_db: f32,
    /// Current engine sample pitch scale (Godot `EngineSound.pitch_scale`).
    pub engine_pitch: f32,
    /// Current skid sample volume in dB (Godot `ScreechSound.volume_db`).
    pub skid_volume_db: f32,
    /// Current skid sample pitch scale (Godot `ScreechSound.pitch_scale`).
    pub skid_pitch: f32,
    /// Three-gear RPM model state (JS `Audio.js`).
    pub gear: GearModel,
    /// Procedural engine synth master gain target state (JS `engineGain`, 0.06..0.3).
    pub synth_gain: f32,
    /// Procedural engine synth RPM parameter (real RPM, idle..redline).
    pub synth_rpm: f32,
    /// Procedural engine synth load parameter (0..1, cut to 0 during shifts).
    pub synth_load: f32,
    /// Distance in metres from the vehicle body to the audio listener.
    pub listener_distance: f32,
    /// Off-screen gate: false beyond [`Tuning::audio_max_distance`]; all audible outputs are muted.
    pub audible: bool,
    /// Pending impact one-shot requests collected from the drained impact queue.
    pub impact_requests: Vec<ImpactRequest>,
    /// Total number of impact requests produced by the audio systems.
    pub impact_request_count: usize,
}

impl Default for AudioState {
    fn default() -> Self {
        let tuning = Tuning::default();
        let gear = GearModel::default();
        Self {
            // Godot `AudioStreamPlayer3D` defaults for the engine player.
            engine_volume_db: 0.0,
            engine_pitch: 1.0,
            // Skid starts silent (Godot `target_volume = -80.0`) with unit pitch.
            skid_volume_db: tuning.skid_volume_db_off,
            skid_pitch: 1.0,
            gear,
            synth_gain: tuning.synth_gain_min,
            synth_rpm: synth_rpm(&gear, &tuning),
            synth_load: 0.0,
            listener_distance: 0.0,
            audible: true,
            impact_requests: Vec::new(),
            impact_request_count: 0,
        }
    }
}

/// Computes the vehicle-to-listener distance and audibility gate. Runs before the audio update
/// systems. No listener means the vehicle is audible at distance 0; no vehicle body keeps the
/// current state.
pub fn update_listener_distance(
    vehicles: Query<&Transform, With<VehicleBody>>,
    listeners: Query<&GlobalTransform, With<AudioListener>>,
    tuning: Res<Tuning>,
    mut audio: ResMut<AudioState>,
) {
    let Some(vehicle) = vehicles.iter().next() else {
        return;
    };
    let Some(listener) = listeners.iter().next() else {
        audio.listener_distance = 0.0;
        audio.audible = true;
        return;
    };
    let distance = vehicle.translation.distance(listener.translation());
    audio.listener_distance = distance;
    audio.audible = is_audible(distance, &tuning);
}

/// Advances the engine/skid/synth state from the shared [`VehicleState`], [`VehicleInput`] and
/// the first [`BodyTilt`] lean. Reads only gameplay state, so both controller styles produce
/// identical audio. When [`AudioState::audible`] is false the audible outputs are forced silent
/// while the 3-gear model keeps stepping.
pub fn update_engine_audio(
    time: Res<Time>,
    tuning: Res<Tuning>,
    input: Res<VehicleInput>,
    vehicles: Query<&VehicleState, With<VehicleBody>>,
    tilts: Query<&BodyTilt>,
    mut audio: ResMut<AudioState>,
) {
    let Some(state) = vehicles.iter().next() else {
        return;
    };
    let lean = tilts.iter().next().map(|tilt| tilt.lean).unwrap_or(0.0);
    let delta = time.delta_secs();
    let throttle = input.throttle;

    let engine_volume_target = engine_volume_db_target(state.speed, throttle, &tuning);
    let engine_pitch_target = engine_pitch_target(state.speed, throttle, &tuning);
    let next_engine_volume =
        engine_volume_db_step(audio.engine_volume_db, engine_volume_target, delta, &tuning);
    let next_engine_pitch =
        engine_pitch_step(audio.engine_pitch, engine_pitch_target, delta, &tuning);

    let intensity = drift_intensity(state, lean, &tuning);
    let skid_volume_target = skid_volume_db_target(intensity, &tuning);
    let skid_pitch_target = skid_pitch_target(state.speed, &tuning);
    let next_skid_volume =
        skid_volume_db_step(audio.skid_volume_db, skid_volume_target, delta, &tuning);
    let next_skid_pitch = skid_pitch_step(audio.skid_pitch, skid_pitch_target, &tuning);

    step_gear_model(&mut audio.gear, delta, state.speed, throttle, &tuning);
    let next_synth_rpm = synth_rpm(&audio.gear, &tuning);
    let next_synth_load = synth_load(&audio.gear, gear_model_load(throttle), &tuning);
    let synth_gain_target = synth_gain_target(state.speed, throttle, &tuning);
    let next_synth_gain = synth_gain_step(audio.synth_gain, synth_gain_target, delta, &tuning);

    audio.engine_volume_db = next_engine_volume;
    audio.engine_pitch = next_engine_pitch;
    audio.skid_volume_db = next_skid_volume;
    audio.skid_pitch = next_skid_pitch;
    audio.synth_rpm = next_synth_rpm;
    audio.synth_load = next_synth_load;
    audio.synth_gain = next_synth_gain;

    if !audio.audible {
        audio.engine_volume_db = tuning.skid_volume_db_off;
        audio.skid_volume_db = tuning.skid_volume_db_off;
        audio.synth_gain = 0.0;
    }
}

/// Drains the fixed-step [`ImpactQueue`] and turns each vehicle contact into one pending
/// [`ImpactRequest`] while audible (Godot `_on_sphere_body_entered` only fires for the player
/// vehicle). Contacts of other bodies are ignored; off-screen or body-less worlds drain and drop.
pub fn collect_impact_sounds(
    mut queue: ResMut<ImpactQueue>,
    tuning: Res<Tuning>,
    vehicles: Query<Entity, With<VehicleBody>>,
    mut audio: ResMut<AudioState>,
) {
    let events = take_impacts(&mut queue);
    if events.is_empty() {
        return;
    }
    let Some(vehicle) = vehicles.iter().next() else {
        return;
    };
    if !audio.audible {
        return;
    }
    for event in events {
        if event.body != vehicle {
            continue;
        }
        audio.impact_requests.push(ImpactRequest {
            relative_speed: event.relative_speed,
            volume_db: impact_volume_db(event.relative_speed, &tuning),
            point: event.point,
        });
        audio.impact_request_count += 1;
    }
}

/// M7 audio runtime plugin: initializes [`AudioState`] and registers the pure-state audio systems
/// in `Update` (listener distance first, then engine/skid/synth and impact collection).
pub struct VehicleAudioPlugin;

impl Plugin for VehicleAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AudioState>();
        app.add_systems(
            Update,
            (
                update_listener_distance,
                update_engine_audio,
                collect_impact_sounds,
            )
                .chain(),
        );
    }
}

// ---------------------------------------------------------------------------
// M7 T4 sample playback wiring (plan §3.3, §5 M7)
// ---------------------------------------------------------------------------

/// Marker for the Godot `EngineSound` spatial loop player fed by `engine.ogg`.
#[derive(Component)]
pub struct SampleEngineSound;

/// Marker for the procedural engine synth spatial loop player (plan §5 M7).
#[derive(Component)]
pub struct SynthEngineSound;

/// Marker for the Godot `ScreechSound` spatial loop player fed by `skid.ogg`.
#[derive(Component)]
pub struct SkidSound;

/// Marker for a one-shot impact entity spawned from an [`ImpactRequest`] (Godot `ImpactSound`).
#[derive(Component)]
pub struct ImpactSound;

/// Which engine source is audible: the Godot sample loop is the default; `Synth` mutes the sample
/// player and drives the procedural [`EngineSynth`] source instead (plan §5 M7 acceptance).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineSoundMode {
    /// Godot `EngineSound` sample playback (`engine.ogg`), the default.
    #[default]
    Sample,
    /// Procedural `EngineWorklet.js` synth replaces the sample engine.
    Synth,
}

/// Shared synth control cell and asset handle: the playback systems write the atomic RPM/load via
/// [`sync_synth_params`] and the streaming decoder reads them once per 128-sample block.
#[derive(Resource, Clone)]
pub struct EngineSynthHandle {
    /// Shared atomic RPM/load cell read by the `EngineSynth` decoder.
    pub params: Arc<EngineSynthParams>,
    /// Handle to the spawned `EngineSynth` asset.
    pub handle: Handle<EngineSynth>,
}

/// Engine sample volume in dB for the active [`EngineSoundMode`]. `Sample` uses the state's
/// engine dB; `Synth` mutes the sample loop at the off volume (`-80 dB`).
#[must_use]
pub fn sample_engine_volume_db(mode: EngineSoundMode, state: &AudioState, tuning: &Tuning) -> f32 {
    match mode {
        EngineSoundMode::Sample => state.engine_volume_db,
        EngineSoundMode::Synth => tuning.skid_volume_db_off,
    }
}

/// Engine sample playback speed for the active [`EngineSoundMode`]. `Sample` uses the state's
/// engine pitch; `Synth` keeps the muted sample at unit speed.
#[must_use]
pub fn sample_engine_speed(mode: EngineSoundMode, state: &AudioState) -> f32 {
    match mode {
        EngineSoundMode::Sample => state.engine_pitch,
        EngineSoundMode::Synth => 1.0,
    }
}

/// Linear synth master gain for the active [`EngineSoundMode`]. `Synth` uses the state's gain
/// (zero when off-screen); `Sample` keeps the synth muted.
#[must_use]
pub fn synth_engine_gain(mode: EngineSoundMode, state: &AudioState) -> f32 {
    match mode {
        EngineSoundMode::Synth => state.synth_gain,
        EngineSoundMode::Sample => 0.0,
    }
}

fn spatial_loop_settings() -> PlaybackSettings {
    PlaybackSettings {
        mode: PlaybackMode::Loop,
        spatial: true,
        volume: Volume::Linear(0.0),
        ..PlaybackSettings::ONCE
    }
}

fn spawn_audio_entity(
    world: &mut World,
    model_root: Option<Entity>,
    bundle: impl Bundle,
) -> Entity {
    let mut entity = world.spawn(bundle);
    if let Some(root) = model_root {
        entity.insert(ChildOf(root));
    }
    entity.id()
}

/// Startup spawn helper for M7 playback: spawns the spatial loop players for the sample engine
/// (`engine.ogg`, [`SampleEngineSound`]), skid (`skid.ogg`, [`SkidSound`]) and the procedural
/// synth ([`SynthEngineSound`]), and inserts the shared [`EngineSynthHandle`] resource.
///
/// Requires `Assets<EngineSynth>` initialized: the app registers the custom streaming source with
/// `App::add_audio_source::<EngineSynth>()` before `Startup`. When `model_root` is `Some` the three
/// players are parented under it so their `GlobalTransform`s follow the vehicle model; `None`
/// leaves them at the world origin. Returns the parent anchor used (`model_root`).
pub fn spawn_vehicle_audio(
    world: &mut World,
    handles: &AssetHandles,
    model_root: Option<Entity>,
) -> Option<Entity> {
    if let Some(handle) = handles.audio("engine") {
        spawn_audio_entity(
            world,
            model_root,
            (
                AudioPlayer::<AudioSource>(handle.clone()),
                spatial_loop_settings(),
                SampleEngineSound,
                Transform::default(),
            ),
        );
    }
    if let Some(handle) = handles.audio("skid") {
        spawn_audio_entity(
            world,
            model_root,
            (
                AudioPlayer::<AudioSource>(handle.clone()),
                spatial_loop_settings(),
                SkidSound,
                Transform::default(),
            ),
        );
    }

    let params = Arc::new(EngineSynthParams::default());
    let synth = EngineSynth::new(Arc::clone(&params), ENGINE_SYNTH_SAMPLE_RATE);
    let synth_handle = world.resource_mut::<Assets<EngineSynth>>().add(synth);
    spawn_audio_entity(
        world,
        model_root,
        (
            AudioPlayer::<EngineSynth>(synth_handle.clone()),
            spatial_loop_settings(),
            SynthEngineSound,
            Transform::default(),
        ),
    );
    world.insert_resource(EngineSynthHandle {
        params,
        handle: synth_handle,
    });
    model_root
}

/// Syncs the sample engine `SpatialAudioSink` with [`AudioState`] using the active mode's
/// volume/speed selection. No-op when no sink exists (headless / no audio device).
pub fn sync_sample_engine_sink(
    mode: Res<EngineSoundMode>,
    tuning: Res<Tuning>,
    audio: Res<AudioState>,
    mut sinks: Query<&mut SpatialAudioSink, With<SampleEngineSound>>,
) {
    for mut sink in &mut sinks {
        sink.set_volume(Volume::Decibels(sample_engine_volume_db(
            *mode, &audio, &tuning,
        )));
        sink.set_speed(sample_engine_speed(*mode, &audio));
    }
}

/// Syncs the skid `SpatialAudioSink` with [`AudioState`] skid dB/pitch. No-op when no sink exists.
pub fn sync_skid_sink(
    audio: Res<AudioState>,
    _tuning: Res<Tuning>,
    mut sinks: Query<&mut SpatialAudioSink, With<SkidSound>>,
) {
    for mut sink in &mut sinks {
        sink.set_volume(Volume::Decibels(audio.skid_volume_db));
        sink.set_speed(audio.skid_pitch);
    }
}

/// Syncs the synth `SpatialAudioSink` with the active mode's linear gain at unit speed. No-op when
/// no sink exists.
pub fn sync_synth_sink(
    mode: Res<EngineSoundMode>,
    audio: Res<AudioState>,
    mut sinks: Query<&mut SpatialAudioSink, With<SynthEngineSound>>,
) {
    for mut sink in &mut sinks {
        sink.set_volume(Volume::Linear(synth_engine_gain(*mode, &audio)));
        sink.set_speed(1.0);
    }
}

/// Forwards [`AudioState`] synth RPM/load into the shared atomic [`EngineSynthParams`] cell read
/// by the streaming decoder.
pub fn sync_synth_params(handle: Res<EngineSynthHandle>, audio: Res<AudioState>) {
    handle.params.set_rpm(audio.synth_rpm);
    handle.params.set_load(audio.synth_load);
}

/// Spawns one one-shot spatial impact entity per pending [`ImpactRequest`] and drains the queue
/// (Godot `_on_sphere_body_entered` one-shot). In the default [`ImpactSoundMode::Sample`] mode
/// the entity plays the `impact.ogg` sample; in [`ImpactSoundMode::Synth`] mode it plays the next
/// procedural [`ImpactSynth`] from the [`ImpactSynthBank`] bank. Nothing is spawned when the
/// selected source is unavailable (missing sample handle or missing synth bank) and in Synth mode
/// without a bank, but the queue still drains so requests are consumed exactly once.
pub fn spawn_impact_sounds(
    mut commands: Commands,
    handles: Res<AssetHandles>,
    mut audio: ResMut<AudioState>,
    _vehicles: Query<&Transform, With<VehicleBody>>,
    mode: Option<Res<ImpactSoundMode>>,
    mut bank: Option<ResMut<ImpactSynthBank>>,
    tuning: Option<Res<Tuning>>,
) {
    let mode = mode.as_deref().copied().unwrap_or_default();
    let tuning = tuning.as_deref().copied().unwrap_or_default();
    let impact_handle = handles.audio("impact").cloned();
    for request in audio.impact_requests.drain(..) {
        match mode {
            ImpactSoundMode::Sample => {
                let Some(impact_handle) = &impact_handle else {
                    continue;
                };
                commands.spawn((
                    AudioPlayer::<AudioSource>(impact_handle.clone()),
                    impact_one_shot_settings(request.volume_db),
                    ImpactSound,
                    Transform::from_translation(request.point),
                ));
            }
            ImpactSoundMode::Synth => {
                let Some(bank) = bank.as_deref_mut() else {
                    continue;
                };
                let handle = bank.handle_for(request.relative_speed, &tuning);
                commands.spawn((
                    AudioPlayer::<ImpactSynth>(handle),
                    impact_one_shot_settings(request.volume_db),
                    ImpactSound,
                    Transform::from_translation(request.point),
                ));
            }
        }
    }
}

fn impact_one_shot_settings(volume_db: f32) -> PlaybackSettings {
    PlaybackSettings {
        mode: PlaybackMode::Despawn,
        spatial: true,
        volume: Volume::Decibels(volume_db),
        ..PlaybackSettings::ONCE
    }
}
