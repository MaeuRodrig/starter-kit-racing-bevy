//! Engine-free audio formulas and the buffer-rendered mixer for the macroquad port
//! (plan §3.6, §4 R7).
//!
//! Sample volume/pitch remaps follow Godot `vehicle.gd:149-196`; the 3-gear model and synth
//! parameter mapping follow JS `Audio.js`; the procedural synth cores live in
//! [`engine_synth`] and [`impact`]. The mixer renders into caller-owned buffers through
//! [`AudioEngine::render_into`] (tests run headless, no device), while [`output`] opens the single
//! `cpal` output stream in the windowed loop. Tuning values come from
//! [`crate::config::Tuning`] so tuning a value changes `config.rs` only.

pub mod engine_synth;
pub mod impact;
pub mod output;

use std::f32::consts::PI;
use std::fs;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use self::engine_synth::{EngineSynthParams, EngineSynthVoice};
use self::impact::{ImpactSoundMode, ImpactSynthBank};
use crate::config::Tuning;
use crate::gfx::assets::audio_path;
use crate::math::{Transform, Vec3};
use crate::physics::{BodyHandle, ImpactEvent};
use crate::vehicle::visuals::drift_intensity;
use crate::vehicle::{VehicleInput, VehicleState};

/// Default unit size in metres for inverse-distance spatial attenuation (Godot
/// `AudioStreamPlayer3D` default `unit_size = 10`).
pub const SPATIAL_UNIT_SIZE: f32 = 10.0;

/// Default output sample rate for headless renders and the fallback before a device is opened.
pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;

/// Number of pooled one-shot impact voices mixed concurrently (no allocation in the callback).
const IMPACT_VOICE_POOL: usize = 8;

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
/// `input.z` is `VehicleInput.throttle`.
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

/// Inverse-distance spatial attenuation derived from the listener distance (Godot
/// `AudioStreamPlayer3D` default `unit_size = 10`): unity within 10 m, `10 / distance` beyond,
/// and silent past `Tuning::audio_max_distance` (the off-screen gate).
#[must_use]
pub fn distance_attenuation(distance: f32, tuning: &Tuning) -> f32 {
    if !is_audible(distance, tuning) {
        return 0.0;
    }
    let d = distance.abs().max(SPATIAL_UNIT_SIZE);
    SPATIAL_UNIT_SIZE / d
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
// Runtime audio state (pure data) and engine/skid/impact mode selection
// ---------------------------------------------------------------------------

/// One pending impact one-shot request produced from an [`ImpactEvent`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactRequest {
    /// Relative contact speed in m/s (`ImpactEvent::relative_speed`).
    pub relative_speed: f32,
    /// Impact volume in dB from [`impact_volume_db`] (Godot `vehicle.gd:192`).
    pub volume_db: f32,
    /// World-space contact midpoint (`ImpactEvent::point`).
    pub point: Vec3,
}

/// Runtime audio state shared by the update step and the mixer voices; pure data: no audio
/// handles or device types.
#[derive(Debug, Clone, PartialEq)]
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
    /// Distance in metres from the vehicle to the audio listener.
    pub listener_distance: f32,
    /// Off-screen gate: false beyond [`Tuning::audio_max_distance`]; all audible outputs are muted.
    pub audible: bool,
    /// Pending impact one-shot requests collected from the drained impact events.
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

/// Which engine source is audible: the Godot sample loop is the default; `Synth` mutes the sample
/// player and drives the procedural synth voice instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineSoundMode {
    /// Godot `EngineSound` sample playback (`engine.ogg`), the default.
    #[default]
    Sample,
    /// Procedural `EngineWorklet.js` synth replaces the sample engine.
    Synth,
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

// ---------------------------------------------------------------------------
// Decoded OGG sample bank (lewton Vorbis decode, mono downmix)
// ---------------------------------------------------------------------------

/// One decoded mono OGG sample: sample storage shared across voice references and the source
/// sample rate used to convert a pitch scale into an output-frame step.
#[derive(Debug, Clone)]
pub struct Sample {
    /// Decoded mono `f32` frames (all channels averaged to mono).
    pub samples: Arc<[f32]>,
    /// Native sample rate of the decoded stream in Hz.
    pub sample_rate: u32,
}

impl Sample {
    /// Wraps decoded mono samples and their source sample rate.
    #[must_use]
    pub fn new(samples: Vec<f32>, sample_rate: u32) -> Self {
        Self {
            samples: Arc::from(samples),
            sample_rate: sample_rate.max(1),
        }
    }
}

/// The four shipped OGG samples decoded once at load (`engine`, `engine-motorcycle`, `impact`,
/// `skid`).
#[derive(Debug, Clone)]
pub struct SampleBank {
    pub engine: Sample,
    pub engine_motorcycle: Sample,
    pub impact: Sample,
    pub skid: Sample,
}

impl SampleBank {
    /// Decodes all four `assets/audio/*.ogg` samples under `assets_root`.
    pub fn load(assets_root: &Path) -> Result<Self, String> {
        let load = |name: &str| -> Result<Sample, String> {
            let path = assets_root.join(audio_path(name));
            let bytes =
                fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
            decode_ogg(&bytes).map_err(|error| format!("decode {}: {error}", path.display()))
        };
        Ok(Self {
            engine: load("engine")?,
            engine_motorcycle: load("engine-motorcycle")?,
            impact: load("impact")?,
            skid: load("skid")?,
        })
    }
}

/// Decodes an OGG Vorbis byte stream into a mono `f32` [`Sample`] (channels are averaged).
///
/// Uses `lewton` 0.10.2 because symphonia 0.6.1 as configured with only its `vorbis` feature
/// decodes packets but ships no OGG container demuxer.
pub fn decode_ogg(bytes: &[u8]) -> Result<Sample, String> {
    let cursor = Cursor::new(bytes);
    let mut reader = lewton::inside_ogg::OggStreamReader::new(cursor)
        .map_err(|error| format!("read ogg headers: {error}"))?;
    let sample_rate = reader.ident_hdr.audio_sample_rate;
    let mut mono: Vec<f32> = Vec::new();
    loop {
        let packet = reader
            .read_dec_packet_generic::<Vec<Vec<f32>>>()
            .map_err(|error| format!("decode vorbis packet: {error}"))?;
        let Some(channels) = packet else {
            break;
        };
        if channels.is_empty() {
            continue;
        }
        if channels.len() == 1 {
            mono.extend_from_slice(&channels[0]);
        } else {
            let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
            let channel_count = channels.len() as f32;
            for frame in 0..frames {
                let mut sum = 0.0_f32;
                for channel in &channels {
                    sum += channel[frame];
                }
                mono.push(sum / channel_count);
            }
        }
    }
    if mono.is_empty() {
        return Err("ogg stream decoded no samples".to_owned());
    }
    Ok(Sample::new(mono, sample_rate))
}

// ---------------------------------------------------------------------------
// Buffer-rendered mixer (`cpal` callback / headless tests)
// ---------------------------------------------------------------------------

/// Pooled one-shot impact voice: a shared sample pointer and a fractional playback position.
struct ImpactVoice {
    samples: Arc<[f32]>,
    sample_rate: u32,
    position: f64,
    gain: f32,
    spatial_gain: f32,
    active: bool,
}

impl ImpactVoice {
    fn empty() -> Self {
        Self {
            samples: Arc::from(Vec::<f32>::new()),
            sample_rate: 1,
            position: 0.0,
            gain: 0.0,
            spatial_gain: 0.0,
            active: false,
        }
    }
}

/// All mutable mixer state; protected by [`AudioEngine`]'s mutex so the `cpal` callback and the
/// game loop share one engine without separate threads or per-voice allocations.
pub(crate) struct AudioEngineInner {
    tuning: Tuning,
    sample_rate: u32,
    state: AudioState,
    engine_mode: EngineSoundMode,
    impact_mode: ImpactSoundMode,
    listener_position: Vec3,
    samples: Option<SampleBank>,
    engine_position: f64,
    skid_position: f64,
    engine_lp: f32,
    distance_lp_coeff: f32,
    synth_params: Arc<EngineSynthParams>,
    synth: EngineSynthVoice,
    impact_voices: Vec<ImpactVoice>,
    next_impact_voice: usize,
    impact_bank: Option<ImpactSynthBank>,
}

impl AudioEngineInner {
    fn new(tuning: &Tuning, sample_rate: u32, samples: Option<SampleBank>) -> Self {
        let sample_rate = sample_rate.max(1);
        let mut state = AudioState::default();
        state.skid_volume_db = tuning.skid_volume_db_off;
        state.synth_gain = tuning.synth_gain_min;
        state.synth_rpm = synth_rpm(&state.gear, tuning);
        state.synth_load = 0.0;
        let synth_params = Arc::new(EngineSynthParams::new(state.synth_rpm, state.synth_load));
        let synth = EngineSynthVoice::new(Arc::clone(&synth_params), sample_rate);
        let distance_lp_coeff = lowpass_coeff(distance_cutoff(0.0), sample_rate);
        Self {
            tuning: *tuning,
            sample_rate,
            state,
            engine_mode: EngineSoundMode::default(),
            impact_mode: ImpactSoundMode::default(),
            listener_position: Vec3::ZERO,
            samples,
            engine_position: 0.0,
            skid_position: 0.0,
            engine_lp: 0.0,
            distance_lp_coeff,
            synth_params,
            synth,
            impact_voices: (0..IMPACT_VOICE_POOL)
                .map(|_| ImpactVoice::empty())
                .collect(),
            next_impact_voice: 0,
            impact_bank: None,
        }
    }

    fn update_lp_coeff(&mut self) {
        let cutoff = distance_cutoff(self.state.listener_distance);
        self.distance_lp_coeff = lowpass_coeff(cutoff, self.sample_rate);
    }

    fn sync_synth_params(&self) {
        self.synth_params.set_rpm(self.state.synth_rpm);
        self.synth_params.set_load(self.state.synth_load);
    }

    fn update_listener(&mut self, listener: &Transform, vehicle_position: Vec3) {
        let distance = listener.translation.distance(vehicle_position);
        self.listener_position = listener.translation;
        self.state.listener_distance = distance;
        self.state.audible = is_audible(distance, &self.tuning);
        self.update_lp_coeff();
    }

    fn update_engine(&mut self, state: &VehicleState, input: &VehicleInput, lean: f32, delta: f32) {
        let tuning = self.tuning;
        let throttle = input.throttle;

        let engine_volume_target = engine_volume_db_target(state.speed, throttle, &tuning);
        let engine_pitch_target = engine_pitch_target(state.speed, throttle, &tuning);
        let next_engine_volume = engine_volume_db_step(
            self.state.engine_volume_db,
            engine_volume_target,
            delta,
            &tuning,
        );
        let next_engine_pitch =
            engine_pitch_step(self.state.engine_pitch, engine_pitch_target, delta, &tuning);

        let intensity = drift_intensity(state, lean, &tuning);
        let skid_volume_target = skid_volume_db_target(intensity, &tuning);
        let skid_pitch_target = skid_pitch_target(state.speed, &tuning);
        let next_skid_volume = skid_volume_db_step(
            self.state.skid_volume_db,
            skid_volume_target,
            delta,
            &tuning,
        );
        let next_skid_pitch = skid_pitch_step(self.state.skid_pitch, skid_pitch_target, &tuning);

        step_gear_model(&mut self.state.gear, delta, state.speed, throttle, &tuning);
        let next_synth_rpm = synth_rpm(&self.state.gear, &tuning);
        let next_synth_load = synth_load(&self.state.gear, gear_model_load(throttle), &tuning);
        let synth_gain_target = synth_gain_target(state.speed, throttle, &tuning);
        let next_synth_gain =
            synth_gain_step(self.state.synth_gain, synth_gain_target, delta, &tuning);

        self.state.engine_volume_db = next_engine_volume;
        self.state.engine_pitch = next_engine_pitch;
        self.state.skid_volume_db = next_skid_volume;
        self.state.skid_pitch = next_skid_pitch;
        self.state.synth_rpm = next_synth_rpm;
        self.state.synth_load = next_synth_load;
        self.state.synth_gain = next_synth_gain;

        if !self.state.audible {
            self.state.engine_volume_db = tuning.skid_volume_db_off;
            self.state.skid_volume_db = tuning.skid_volume_db_off;
            self.state.synth_gain = 0.0;
        }
        self.sync_synth_params();
    }

    fn on_impacts(&mut self, impacts: &[ImpactEvent], vehicle: BodyHandle) {
        if impacts.is_empty() || !self.state.audible {
            return;
        }
        let tuning = self.tuning;
        for event in impacts {
            if event.body != vehicle {
                continue;
            }
            self.state.impact_requests.push(ImpactRequest {
                relative_speed: event.relative_speed,
                volume_db: impact_volume_db(event.relative_speed, &tuning),
                point: event.point,
            });
            self.state.impact_request_count += 1;
        }
    }

    fn spawn_pending_impacts(&mut self) {
        let requests = std::mem::take(&mut self.state.impact_requests);
        if !self.state.audible {
            return;
        }
        for request in requests {
            self.trigger_impact(request);
        }
    }

    fn trigger_impact(&mut self, request: ImpactRequest) {
        let source = match self.impact_mode {
            ImpactSoundMode::Sample => self.samples.as_ref().map(|bank| bank.impact.clone()),
            ImpactSoundMode::Synth => {
                if self.impact_bank.is_none() {
                    self.impact_bank = Some(ImpactSynthBank::new(&self.tuning));
                }
                let tuning = self.tuning;
                self.impact_bank.as_mut().and_then(|bank| {
                    bank.pick(request.relative_speed, &tuning)
                        .map(|synth| Sample {
                            samples: Arc::clone(&synth.samples),
                            sample_rate: synth.sample_rate,
                        })
                })
            }
        };
        let Some(source) = source else {
            return;
        };
        if source.samples.is_empty() {
            return;
        }
        let distance = self.listener_position.distance(request.point);
        let spatial_gain = if self.state.audible {
            distance_attenuation(distance, &self.tuning)
        } else {
            0.0
        };
        let index = self.next_impact_voice % self.impact_voices.len();
        self.next_impact_voice = self.next_impact_voice.wrapping_add(1);
        self.impact_voices[index] = ImpactVoice {
            samples: source.samples,
            sample_rate: source.sample_rate,
            position: 0.0,
            gain: db_to_linear(request.volume_db),
            spatial_gain,
            active: spatial_gain > 0.0,
        };
    }

    fn active_impact_voices(&self) -> usize {
        self.impact_voices
            .iter()
            .filter(|voice| voice.active)
            .count()
    }

    fn next_sample(&mut self) -> f32 {
        let audible = self.state.audible;
        let spatial_gain = if audible {
            distance_attenuation(self.state.listener_distance, &self.tuning)
        } else {
            0.0
        };
        let output_rate = self.sample_rate as f64;

        let mut vehicle = 0.0_f32;
        if let Some(bank) = &self.samples {
            let engine_volume = db_to_linear(sample_engine_volume_db(
                self.engine_mode,
                &self.state,
                &self.tuning,
            ));
            let engine_step = sample_engine_speed(self.engine_mode, &self.state) as f64
                * bank.engine.sample_rate as f64
                / output_rate;
            let engine_sample =
                looped_sample(&bank.engine.samples, &mut self.engine_position, engine_step);
            vehicle += engine_sample * engine_volume;

            let skid_volume = db_to_linear(self.state.skid_volume_db);
            let skid_step =
                self.state.skid_pitch as f64 * bank.skid.sample_rate as f64 / output_rate;
            let skid_sample = looped_sample(&bank.skid.samples, &mut self.skid_position, skid_step);
            vehicle += skid_sample * skid_volume;
        }

        // The synth voice streams continuously; its gain selects whether it is audible.
        let synth_sample = self.synth.next_sample();
        let synth_gain = synth_engine_gain(self.engine_mode, &self.state);
        vehicle += synth_sample * synth_gain;

        // Distance low-pass (JS `Audio.js` perspective filter) then spatial attenuation.
        self.engine_lp += (vehicle - self.engine_lp) * self.distance_lp_coeff;
        let mut mix = self.engine_lp * spatial_gain;

        for voice in &mut self.impact_voices {
            if !voice.active {
                continue;
            }
            let len = voice.samples.len();
            if len == 0 {
                voice.active = false;
                continue;
            }
            let index = voice.position.floor() as usize;
            if index >= len {
                voice.active = false;
                continue;
            }
            let fraction = (voice.position - index as f64) as f32;
            let current = voice.samples[index];
            let next = if index + 1 < len {
                voice.samples[index + 1]
            } else {
                0.0
            };
            let sample = current + (next - current) * fraction;
            mix += sample * voice.gain * voice.spatial_gain;
            voice.position += voice.sample_rate as f64 / output_rate;
            if voice.position >= len as f64 {
                voice.active = false;
            }
        }

        soft_limit(mix)
    }

    fn render_into(&mut self, buf: &mut [f32], frames: usize) {
        let count = frames.min(buf.len());
        for sample in &mut buf[..count] {
            *sample = self.next_sample();
        }
    }
}

/// One-pole low-pass coefficient for a cutoff frequency at `sample_rate`: `1 - exp(-2π f / sr)`.
fn lowpass_coeff(cutoff_hz: f32, sample_rate: u32) -> f32 {
    1.0 - (-2.0 * PI * cutoff_hz / sample_rate.max(1) as f32).exp()
}

/// Reads a looping sample at a fractional `position` with linear interpolation, then advances by
/// `step` frames (pitch-scaled source/output rate).
fn looped_sample(samples: &[f32], position: &mut f64, step: f64) -> f32 {
    let len = samples.len();
    if len == 0 {
        return 0.0;
    }
    let len_f = len as f64;
    let wrapped = position.rem_euclid(len_f);
    let index = wrapped.floor() as usize;
    let fraction = (wrapped - index as f64) as f32;
    let current = samples[index];
    let next = if index + 1 < len {
        samples[index + 1]
    } else {
        samples[0]
    };
    let value = current + (next - current) * fraction;
    *position = (*position + step).rem_euclid(len_f);
    value
}

/// Soft limiter keeping the mix inside `(-1, 1)` so sums of loud voices never clip.
fn soft_limit(sample: f32) -> f32 {
    sample.tanh()
}

/// The audio mixer and runtime audio state (plan §3.6, §4 R7).
///
/// Cloneable handle sharing one mutex-protected engine: the windowed loop keeps the handle for
/// per-frame state updates and impact requests while the `cpal` output callback renders from the
/// same engine. Headless tests render into a `Vec<f32>` with [`AudioEngine::render_into`].
#[derive(Clone)]
pub struct AudioEngine {
    inner: Arc<Mutex<AudioEngineInner>>,
}

impl AudioEngine {
    /// Creates an engine with no sample bank (synth and state updates only; sample voices are
    /// silent until [`AudioEngine::load_samples`] or [`AudioEngine::set_samples`] is called).
    #[must_use]
    pub fn new(tuning: &Tuning, sample_rate: u32) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AudioEngineInner::new(tuning, sample_rate, None))),
        }
    }

    /// Creates an engine backed by a decoded sample bank.
    #[must_use]
    pub fn with_samples(tuning: &Tuning, sample_rate: u32, samples: SampleBank) -> Self {
        Self {
            inner: Arc::new(Mutex::new(AudioEngineInner::new(
                tuning,
                sample_rate,
                Some(samples),
            ))),
        }
    }

    fn lock(&self) -> MutexGuard<'_, AudioEngineInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Snapshot of the runtime audio state.
    #[must_use]
    pub fn state(&self) -> AudioState {
        self.lock().state.clone()
    }

    /// Replaces the runtime audio state (used to seed smoothing state and tests).
    pub fn set_state(&self, state: AudioState) {
        let mut inner = self.lock();
        inner.state = state;
        inner.sync_synth_params();
        inner.update_lp_coeff();
    }

    /// Sets the output sample rate (the windowed loop configures the device rate before opening
    /// the `cpal` stream); the synth voice is recreated at the new rate.
    pub fn set_sample_rate(&self, sample_rate: u32) {
        let mut inner = self.lock();
        let sample_rate = sample_rate.max(1);
        if inner.sample_rate == sample_rate {
            return;
        }
        inner.sample_rate = sample_rate;
        inner.synth = EngineSynthVoice::new(Arc::clone(&inner.synth_params), sample_rate);
        inner.update_lp_coeff();
    }

    /// Output sample rate the mixer renders at.
    #[must_use]
    pub fn sample_rate(&self) -> u32 {
        self.lock().sample_rate
    }

    /// Loads and decodes the four shipped OGG samples from `assets_root`.
    pub fn load_samples(&self, assets_root: &Path) -> Result<(), String> {
        let bank = SampleBank::load(assets_root)?;
        self.set_samples(bank);
        Ok(())
    }

    /// Installs a decoded sample bank for the sample engine/skid/impact voices.
    pub fn set_samples(&self, samples: SampleBank) {
        self.lock().samples = Some(samples);
    }

    /// Selects the active engine source (sample loop or procedural synth).
    pub fn set_engine_mode(&self, mode: EngineSoundMode) {
        self.lock().engine_mode = mode;
    }

    /// Current engine source mode.
    #[must_use]
    pub fn engine_mode(&self) -> EngineSoundMode {
        self.lock().engine_mode
    }

    /// Selects the impact one-shot source (OGG sample or procedural synth buffers).
    pub fn set_impact_mode(&self, mode: ImpactSoundMode) {
        self.lock().impact_mode = mode;
    }

    /// Current impact source mode.
    #[must_use]
    pub fn impact_mode(&self) -> ImpactSoundMode {
        self.lock().impact_mode
    }

    /// Updates the listener distance and off-screen gate from the listener (camera) transform and
    /// the vehicle's world position.
    pub fn update_listener(&self, listener: &Transform, vehicle_position: Vec3) {
        self.lock().update_listener(listener, vehicle_position);
    }

    /// Advances the engine/skid/synth state from the shared [`VehicleState`], [`VehicleInput`] and
    /// body lean. Reads only gameplay state, so both controller styles produce identical audio.
    pub fn update_engine(&self, state: &VehicleState, input: &VehicleInput, lean: f32, delta: f32) {
        self.lock().update_engine(state, input, lean, delta);
    }

    /// Collects one pending impact request per player-vehicle contact while audible (contacts of
    /// other bodies are ignored; off-screen impacts are dropped without counting).
    pub fn on_impacts(&self, impacts: &[ImpactEvent], vehicle: BodyHandle) {
        self.lock().on_impacts(impacts, vehicle);
    }

    /// Per-frame audio update: listener distance from the camera/listener transform, engine/skid/
    /// synth state from the vehicle state, then pending impact requests become one-shot voices.
    pub fn mix_update(
        &self,
        listener: &Transform,
        vehicle: &Transform,
        state: &VehicleState,
        input: &VehicleInput,
        lean: f32,
        delta: f32,
    ) {
        let mut inner = self.lock();
        inner.update_listener(listener, vehicle.translation);
        inner.update_engine(state, input, lean, delta);
        inner.spawn_pending_impacts();
    }

    /// Number of active one-shot impact voices (for tests/diagnostics).
    #[must_use]
    pub fn active_impact_voices(&self) -> usize {
        self.lock().active_impact_voices()
    }

    /// Renders `frames` mono samples into `buf` (clipped to `buf.len()`), no device required.
    pub fn render_into(&self, buf: &mut [f32], frames: usize) {
        self.lock().render_into(buf, frames);
    }

    /// Renders `frames` mono samples, returning them in a freshly allocated buffer (test helper
    /// convenience).
    #[must_use]
    pub fn render_buffer(&self, frames: usize) -> Vec<f32> {
        let mut buffer = vec![0.0_f32; frames];
        self.render_into(&mut buffer, frames);
        buffer
    }

    /// Locks the underlying mixer state (used by the `cpal` output callback).
    pub(crate) fn lock_inner(&self) -> MutexGuard<'_, AudioEngineInner> {
        self.lock()
    }
}
