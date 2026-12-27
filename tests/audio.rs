//! Buffer-rendered audio tests for the macroquad port (plan §3.6, §4 R7):
//! pure remap goldens from Godot `vehicle.gd` / JS `Audio.js`, runtime audio state stepping,
//! 3-gear RPM curve, spatial attenuation from the camera/listener transform, impact one-shots,
//! engine sample/synth mode switching and decoded OGG sample playback. No audio device is used:
//! every mix assertion renders into a `Vec<f32>` with [`AudioEngine::render_into`].

use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use starter_kit_racing::audio::engine_synth::ENGINE_SYNTH_SAMPLE_RATE;
use starter_kit_racing::audio::impact::{IMPACT_SAMPLE_RATE, ImpactSoundMode};
use starter_kit_racing::audio::{
    AudioEngine, AudioState, EngineSoundMode, GearModel, ImpactRequest, Sample, SampleBank,
    db_to_linear, distance_attenuation, distance_cutoff, engine_pitch_step, engine_pitch_target,
    engine_throttle_factor, engine_volume_db_step, engine_volume_db_target, gear_model_load,
    impact_volume_db, is_audible, remap, sample_engine_speed, sample_engine_volume_db,
    skid_pitch_step, skid_pitch_target, skid_volume_db_step, skid_volume_db_target,
    step_gear_model, synth_engine_gain, synth_gain_step, synth_gain_target, synth_load, synth_rpm,
};
use starter_kit_racing::camera::{self, CameraRig};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::Game;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::math::{Transform, Vec3};
use starter_kit_racing::physics::ImpactEvent;
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::{ControllerStyle, VehicleInput, VehicleState};

const DT: f32 = 1.0 / 60.0;
const TOL: f32 = 1e-4;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_audio_{pid}_{id}_{label}",
            pid = std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the unique temp directory is created");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assets_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn rms(buffer: &[f32]) -> f64 {
    let sum_sq: f64 = buffer.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / buffer.len() as f64).sqrt()
}

fn max_abs(buffer: &[f32]) -> f32 {
    buffer
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
}

/// Synthetic sample bank: constant engine sample, a one-sample impulse engine sample helper,
/// silent skid and a short impact one-shot.
fn constant_bank(engine_value: f32) -> SampleBank {
    SampleBank {
        engine: Sample::new(vec![engine_value; 64], IMPACT_SAMPLE_RATE),
        engine_motorcycle: Sample::new(vec![engine_value; 64], IMPACT_SAMPLE_RATE),
        impact: Sample::new(vec![0.5; 256], IMPACT_SAMPLE_RATE),
        skid: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
    }
}

/// Engine sample with one impulse at index 0 in a 64-sample loop: the pulse repeats every
/// `64 / pitch` output frames, which exposes the playback-rate remap directly in the buffer.
fn impulse_bank() -> SampleBank {
    let mut engine = vec![0.0_f32; 64];
    engine[0] = 1.0;
    SampleBank {
        engine: Sample::new(engine.clone(), IMPACT_SAMPLE_RATE),
        engine_motorcycle: Sample::new(engine, IMPACT_SAMPLE_RATE),
        impact: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
        skid: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
    }
}

fn seeded_state(engine_volume_db: f32, engine_pitch: f32) -> AudioState {
    AudioState {
        engine_volume_db,
        engine_pitch,
        ..Default::default()
    }
}

fn listener_at(position: Vec3) -> Transform {
    Transform::from_translation(position)
}

fn vehicle_at(position: Vec3) -> Transform {
    Transform::from_translation(position)
}

// ---------------------------------------------------------------------------
// Pure formula goldens (ported from the Bevy-era audio section)
// ---------------------------------------------------------------------------

#[test]
fn audio_tuning_holds_the_godot_and_js_audio_numbers() {
    let t = Tuning::default();
    assert_close(t.engine_volume_db_min, -15.0, "engine volume db min");
    assert_close(t.engine_volume_db_max, -5.0, "engine volume db max");
    assert_close(t.engine_volume_input_max, 1.5, "engine volume input max");
    assert_close(t.engine_volume_rate, 5.0, "engine volume rate");
    assert_close(t.engine_pitch_min, 0.5, "engine pitch min");
    assert_close(t.engine_pitch_max, 3.0, "engine pitch max");
    assert_close(t.engine_pitch_rate, 2.0, "engine pitch rate");
    assert_close(
        t.engine_throttle_pitch_bonus,
        0.2,
        "engine throttle pitch bonus",
    );
    assert_close(
        t.engine_throttle_pitch_threshold,
        0.1,
        "engine throttle pitch threshold",
    );
    assert_close(t.skid_volume_db_min, -10.0, "skid volume db min");
    assert_close(t.skid_volume_db_max, 0.0, "skid volume db max");
    assert_close(t.skid_volume_db_off, -80.0, "skid volume db off");
    assert_close(t.skid_volume_rate, 10.0, "skid volume rate");
    assert_close(t.skid_intensity_max, 2.0, "skid intensity max");
    assert_close(t.skid_pitch_min, 1.0, "skid pitch min");
    assert_close(t.skid_pitch_max, 3.0, "skid pitch max");
    assert_close(t.skid_pitch_rate, 0.1, "skid pitch rate");
    assert_close(t.impact_max_velocity, 6.0, "impact max velocity");
    assert_close(t.impact_volume_db_min, -20.0, "impact volume db min");
    assert_close(t.impact_volume_db_max, 0.0, "impact volume db max");
    assert_eq!(t.engine_gear_count, 3, "gear count");
    assert_close(t.engine_upshift_rpm, 0.92, "upshift rpm");
    assert_close(t.engine_downshift_rpm, 0.35, "downshift rpm");
    assert_close(t.engine_shift_cooldown, 0.35, "shift cooldown");
    assert_close(t.engine_shift_cut, 0.12, "shift cut");
    assert_close(t.engine_rpm_rise_rate, 4.0, "rise rate");
    assert_close(t.engine_rpm_fall_rate, 4.0, "fall rate");
    assert_close(t.engine_rpm_rise_load_base, 0.3, "rise load base");
    assert_close(t.engine_in_gear_gain, 0.85, "in gear gain");
    assert_close(t.engine_load_rpm_gain, 0.2, "load rpm gain");
    assert_close(t.engine_rpm_clamp_max, 1.05, "rpm clamp max");
    assert_close(t.engine_upshift_rpm_reset, 0.45, "upshift rpm reset");
    assert_close(t.engine_downshift_rpm_reset, 0.78, "downshift rpm reset");
    assert_close(t.engine_upshift_load_gate, 0.1, "upshift load gate");
    assert_close(t.synth_rpm_idle, 1000.0, "synth rpm idle");
    assert_close(t.synth_rpm_max, 6700.0, "synth rpm max");
    assert_close(t.synth_gain_min, 0.06, "synth gain min");
    assert_close(t.synth_gain_max, 0.3, "synth gain max");
    assert_close(t.synth_gain_input_max, 1.5, "synth gain input max");
    assert_close(t.synth_gain_time_constant, 0.08, "synth gain time constant");
    assert_close(t.impact_duration, 0.6, "impact duration");
    assert_close(t.impact_hard_velocity, 2.5, "impact hard velocity");
    assert_close(t.impact_hardness_soft, 0.4, "impact hardness soft");
    assert_close(t.impact_hardness_hard, 1.0, "impact hardness hard");
    assert_eq!(t.impact_variations, 3, "impact variations");
    assert_close(t.impact_normalize_peak, 0.9, "impact normalize peak");
    assert_close(t.audio_max_distance, 60.0, "audio max distance");
}

#[test]
fn audio_engine_remaps_follow_vehicle_gd() {
    let t = Tuning::default();
    assert_close(engine_throttle_factor(0.4), 0.4, "throttle factor");
    assert_close(
        engine_throttle_factor(-0.6),
        0.6,
        "throttle factor uses abs",
    );
    assert_close(engine_throttle_factor(2.0), 1.0, "throttle factor clamps");

    assert_close(
        engine_volume_db_target(0.0, 0.0, &t),
        -15.0,
        "engine volume at rest",
    );
    assert_close(
        engine_volume_db_target(1.0, 1.0, &t),
        -5.0,
        "engine volume full speed and throttle",
    );
    assert_close(
        engine_volume_db_target(0.5, 0.0, &t),
        -11.666_667,
        "engine volume half speed",
    );
    assert_close(
        engine_volume_db_target(0.25, 0.5, &t),
        -11.666_667,
        "engine volume throttle adds half weight",
    );
    assert_close(
        engine_volume_db_target(-0.5, -0.5, &t),
        -10.0,
        "engine volume uses abs speed and throttle",
    );
    assert_close(
        engine_volume_db_step(-15.0, -5.0, DT, &t),
        -14.166_667,
        "engine volume step",
    );

    assert_close(engine_pitch_target(0.0, 0.0, &t), 0.5, "pitch at rest");
    assert_close(engine_pitch_target(1.0, 0.0, &t), 3.0, "pitch full speed");
    assert_close(engine_pitch_target(0.5, 0.0, &t), 1.75, "pitch half speed");
    assert_close(
        engine_pitch_target(0.5, 0.2, &t),
        1.95,
        "pitch throttle bonus above threshold",
    );
    assert_close(
        engine_pitch_target(0.5, 0.1, &t),
        1.75,
        "pitch throttle bonus is strict above 0.1",
    );
    assert_close(
        engine_pitch_target(0.5, -0.2, &t),
        1.95,
        "pitch throttle bonus uses abs throttle",
    );
    assert_close(
        engine_pitch_step(0.5, 3.0, DT, &t),
        0.583_333_3,
        "engine pitch step",
    );
}

#[test]
fn audio_skid_and_impact_remaps_follow_vehicle_gd() {
    let t = Tuning::default();
    assert_close(
        skid_volume_db_target(0.25, &t),
        -80.0,
        "skid off at the threshold",
    );
    assert_close(
        skid_volume_db_target(0.2, &t),
        -80.0,
        "skid off below the threshold",
    );
    assert_close(
        skid_volume_db_target(0.26, &t),
        -9.942_857,
        "skid volume just above the threshold",
    );
    assert_close(
        skid_volume_db_target(1.0, &t),
        -5.714_285_5,
        "skid volume at mid intensity",
    );
    assert_close(
        skid_volume_db_target(2.0, &t),
        0.0,
        "skid volume at max intensity",
    );
    assert_close(
        skid_volume_db_target(3.5, &t),
        0.0,
        "skid volume clamps above max",
    );
    assert_close(
        skid_volume_db_step(-80.0, 0.0, DT, &t),
        -66.666_664,
        "skid volume step",
    );
    assert_close(skid_pitch_target(0.0, &t), 1.0, "skid pitch floor");
    assert_close(skid_pitch_target(2.0, &t), 2.0, "skid pitch mid");
    assert_close(
        skid_pitch_target(-2.5, &t),
        2.5,
        "skid pitch uses abs speed",
    );
    assert_close(skid_pitch_target(4.0, &t), 3.0, "skid pitch ceiling");
    assert_close(
        skid_pitch_step(1.0, 3.0, &t),
        1.2,
        "skid pitch step is a per-frame 0.1 lerp",
    );

    assert_close(impact_volume_db(0.0, &t), -20.0, "impact at rest");
    assert_close(impact_volume_db(3.0, &t), -10.0, "impact mid speed");
    assert_close(impact_volume_db(6.0, &t), 0.0, "impact ceiling");
    assert_close(impact_volume_db(9.0, &t), 0.0, "impact clamps above 6");
    assert_close(impact_volume_db(-1.0, &t), -20.0, "impact clamps below 0");

    assert_close(db_to_linear(0.0), 1.0, "0 dB is unity");
    assert_close(db_to_linear(-20.0), 0.1, "-20 dB");
    assert_close(db_to_linear(-15.0), 0.177_827_9, "-15 dB");
    assert_close(db_to_linear(-5.0), 0.562_341_3, "-5 dB");
    assert_close(remap(0.75, 0.0, 1.5, 0.06, 0.3), 0.18, "generic remap");
    assert!(is_audible(0.0, &t), "at the listener is audible");
    assert!(is_audible(60.0, &t), "at the max distance is audible");
    assert!(!is_audible(60.001, &t), "beyond max distance is off-screen");
    assert!(!is_audible(120.0, &t), "far away is off-screen");
    assert_close(distance_cutoff(0.0), 24_000.0, "cutoff at listener");
    assert_close(distance_cutoff(6.0), 24_000.0, "cutoff floor distance 6");
    assert!(
        distance_cutoff(30.0) < distance_cutoff(10.0),
        "distance cutoff darkens with distance"
    );
    assert_close(
        distance_cutoff(100.0),
        1_200.0,
        "cutoff clamps at 1.2 kHz far away",
    );
    assert_close(
        distance_attenuation(0.0, &t),
        1.0,
        "spatial gain is unity at the unit distance",
    );
    assert_close(distance_attenuation(10.0, &t), 1.0, "unity at unit_size");
    assert_close(
        distance_attenuation(20.0, &t),
        0.5,
        "inverse distance attenuation",
    );
    assert_close(
        distance_attenuation(61.0, &t),
        0.0,
        "beyond audio_max_distance is silent",
    );
}

#[test]
fn audio_engine_gear_model_follows_the_js_three_gear_curve() {
    let t = Tuning::default();
    assert_close(gear_model_load(0.7), 0.7, "load is forward throttle");
    assert_close(gear_model_load(-0.5), 0.0, "brake or reverse is no load");
    assert_close(gear_model_load(1.5), 1.0, "load clamps");

    let initial = GearModel::default();
    assert_close(initial.rpm, 0.0, "initial rpm");
    assert_eq!(initial.gear, 0, "initial gear");
    assert_close(initial.shift_cooldown, 0.0, "initial cooldown");

    let mut model = GearModel::default();
    step_gear_model(&mut model, DT, 0.5, 0.0, &t);
    assert_close(model.rpm, 0.017, "gear model rpm after one rising step");
    assert_eq!(model.gear, 0);

    let mut model = GearModel {
        rpm: 0.5,
        gear: 0,
        shift_cooldown: 0.0,
    };
    step_gear_model(&mut model, DT, 0.0, 0.0, &t);
    assert_close(
        model.rpm,
        0.5 * (1.0 - 4.0 * DT),
        "gear model rpm after one falling step",
    );

    let mut model = GearModel::default();
    let mut saw_gear_one = false;
    for _ in 0..240 {
        step_gear_model(&mut model, DT, 1.0, 1.0, &t);
        if model.gear == 1 {
            saw_gear_one = true;
        }
        assert!(model.gear <= 2, "never exceeds the top gear");
        assert!(model.rpm <= 1.05 + TOL, "rpm stays clamped");
    }
    assert!(saw_gear_one, "upshifts through gear one");
    assert_eq!(model.gear, 2, "settles in the top gear at full speed");
    assert!(model.rpm > 0.92, "top gear revs high");

    let mut model = GearModel {
        rpm: 1.0,
        gear: 2,
        shift_cooldown: 0.0,
    };
    let mut saw_gear_one = false;
    for _ in 0..240 {
        step_gear_model(&mut model, DT, 0.0, 0.0, &t);
        if model.gear == 1 {
            saw_gear_one = true;
        }
        assert!(model.gear >= 0, "never drops below the bottom gear");
    }
    assert!(saw_gear_one, "downshifts through gear one");
    assert_eq!(model.gear, 0, "settles in the bottom gear at rest");
    assert!(model.rpm < 0.35, "bottom gear revs low at rest");

    let mut model = GearModel {
        rpm: 0.95,
        gear: 0,
        shift_cooldown: 0.0,
    };
    step_gear_model(&mut model, DT, 1.0, 0.0, &t);
    assert_eq!(model.gear, 0, "no upshift without load");

    let mut model = GearModel {
        rpm: 0.30,
        gear: 1,
        shift_cooldown: 0.0,
    };
    step_gear_model(&mut model, DT, 0.0, 0.0, &t);
    assert_eq!(model.gear, 0, "downshift at low rpm");
    assert_close(model.rpm, 0.78, "downshift resets rpm to 0.78");
    assert_close(model.shift_cooldown, 0.35, "downshift starts the cooldown");

    let mut model = GearModel {
        rpm: 0.95,
        gear: 0,
        shift_cooldown: 0.1,
    };
    step_gear_model(&mut model, DT, 1.0, 1.0, &t);
    assert_eq!(model.gear, 0, "cooldown blocks the upshift");
    assert_close(
        model.shift_cooldown,
        0.1 - DT,
        "cooldown counts down with delta",
    );

    let model = GearModel {
        rpm: 0.5,
        gear: 1,
        shift_cooldown: 0.0,
    };
    assert_close(synth_rpm(&model, &t), 3850.0, "synth rpm at half scale");
    assert_close(
        synth_load(&model, 0.8, &t),
        0.8,
        "synth load when not shifting",
    );
    let shifting = GearModel {
        rpm: 0.5,
        gear: 1,
        shift_cooldown: 0.3,
    };
    assert_close(
        synth_load(&shifting, 0.8, &t),
        0.0,
        "synth load is cut at the start of a shift",
    );
    let settled = GearModel {
        rpm: 0.5,
        gear: 1,
        shift_cooldown: 0.2,
    };
    assert_close(
        synth_load(&settled, 0.8, &t),
        0.8,
        "synth load returns once the cut window ends",
    );

    assert_close(synth_gain_target(0.0, 0.0, &t), 0.06, "synth gain at rest");
    assert_close(
        synth_gain_target(1.0, 1.0, &t),
        0.3,
        "synth gain at full speed and throttle",
    );
    assert_close(
        synth_gain_target(0.5, 0.5, &t),
        0.18,
        "synth gain at half speed and throttle",
    );
    assert_close(
        synth_gain_step(0.06, 0.3, 0.08, &t),
        0.06 + 0.24 * 0.632_120_6,
        "synth gain exponential step",
    );
}

// ---------------------------------------------------------------------------
// Runtime audio state stepping (ported from the Bevy-era audio suite)
// ---------------------------------------------------------------------------

fn default_engine(tuning: Tuning) -> AudioEngine {
    AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE)
}

#[test]
fn default_state_and_engine_remaps_track_speed_and_throttle() {
    let tuning = Tuning::default();
    let engine = default_engine(tuning);

    let default = engine.state();
    assert_eq!(
        default,
        AudioState::default(),
        "engine initializes defaults"
    );
    assert_close(default.engine_volume_db, 0.0, "Godot engine volume default");
    assert_close(default.engine_pitch, 1.0, "Godot engine pitch default");
    assert_eq!(default.skid_volume_db, -80.0, "skid starts silent");
    assert_close(default.skid_pitch, 1.0, "Godot skid pitch default");
    assert_eq!(
        default.gear,
        GearModel::default(),
        "gear model starts at rest"
    );
    assert_close(default.synth_gain, 0.06, "JS synth gain floor");
    assert_close(default.synth_rpm, 1000.0, "gear-model idle rpm");
    assert_close(default.synth_load, 0.0, "no throttle load");
    assert_close(default.listener_distance, 0.0, "no listener: distance 0");
    assert!(default.audible, "no listener: audible");
    assert!(default.impact_requests.is_empty());
    assert_eq!(default.impact_request_count, 0);

    let state = VehicleState {
        speed: 0.5,
        acceleration: 0.5,
        ..Default::default()
    };
    let input = VehicleInput {
        throttle: 0.2,
        steer: 0.0,
    };
    let mut seeded = seeded_state(-10.0, 1.5);
    seeded.synth_gain = 0.06;
    engine.set_state(seeded);
    engine.update_engine(&state, &input, 0.0, DT);
    let stepped = engine.state();
    // T1 goldens: speed 0.5, throttle 0.2 -> volume target -11.0 dB, pitch target 1.95.
    assert_close(
        stepped.engine_volume_db,
        -10.0 - 1.0 / 12.0,
        "engine volume step from -10 dB toward -11 dB at delta*5",
    );
    assert_close(
        stepped.engine_pitch,
        1.5 + 0.45 * (2.0 * DT),
        "engine pitch step from 1.5 toward 1.95 at delta*2",
    );

    let rest = VehicleState::default();
    let idle = VehicleInput::default();
    for _ in 0..360 {
        engine.update_engine(&rest, &idle, 0.0, DT);
    }
    let rest_state = engine.state();
    assert_close(
        rest_state.engine_volume_db,
        -15.0,
        "rest engine volume floor",
    );
    assert_close(rest_state.engine_pitch, 0.5, "rest engine pitch floor");

    let full = VehicleState {
        speed: 1.0,
        acceleration: 1.0,
        ..Default::default()
    };
    let full_input = VehicleInput {
        throttle: 1.0,
        steer: 0.0,
    };
    for _ in 0..360 {
        engine.update_engine(&full, &full_input, 0.0, DT);
    }
    let full_state = engine.state();
    assert_close(
        full_state.engine_volume_db,
        -5.0,
        "full engine volume ceiling",
    );
    assert_close(
        full_state.engine_pitch,
        3.2,
        "full pitch 3.0 + throttle bonus 0.2",
    );
}

#[test]
fn skid_audio_gate_and_pitch_lerp() {
    let tuning = Tuning::default();
    let engine = default_engine(tuning);
    let input = VehicleInput::default();

    // Drift intensity exactly 0.25: strict `>` gate keeps skid silent.
    let state = VehicleState {
        speed: 0.5,
        acceleration: 0.25,
        ..Default::default()
    };
    engine.update_engine(&state, &input, 0.0, DT);
    let silent = engine.state();
    assert_eq!(
        silent.skid_volume_db, -80.0,
        "threshold keeps skid at -80 dB"
    );
    assert_close(silent.skid_pitch, 1.0, "pitch below speed 1 stays 1.0");

    // speed |2.5 - 2.5| + |0.4| * 2 = 0.8 > 0.25.
    let state = VehicleState {
        speed: 2.5,
        acceleration: 2.5,
        ..Default::default()
    };
    engine.update_engine(&state, &input, 0.4, DT);
    let first = engine.state();
    // intensity 0.8 -> target remap(.8, .25, 2, -10, 0) = -6.857143; step from -80 at 10*delta.
    assert_close(
        first.skid_volume_db,
        -80.0 + 73.142_86_f32 * (10.0 * DT),
        "skid volume rises toward the remapped dB",
    );
    assert_close(first.skid_pitch, 1.15, "pitch lerps 0.1 toward clamp(2.5)");

    engine.update_engine(&state, &input, 0.4, DT);
    let second = engine.state();
    assert_close(
        second.skid_volume_db,
        first.skid_volume_db + (-6.857_143_f32 - first.skid_volume_db) * (10.0 * DT),
        "second skid volume step",
    );
    assert_close(
        second.skid_pitch,
        1.15 + (2.5 - 1.15) * 0.1,
        "second skid pitch lerp",
    );
}

#[test]
fn impact_events_produce_one_shot_requests_per_vehicle_contact() {
    let tuning = Tuning::default();
    let engine = default_engine(tuning);
    let vehicle = starter_kit_racing::physics::BodyHandle(0);
    let other = starter_kit_racing::physics::BodyHandle(1);

    let events = [
        ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(1.0, 2.0, 3.0),
        },
        ImpactEvent {
            body: other,
            relative_speed: 9.0,
            point: Vec3::new(9.0, 9.0, 9.0),
        },
        ImpactEvent {
            body: vehicle,
            relative_speed: 6.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        },
    ];
    engine.on_impacts(&events, vehicle);

    let first = engine.state();
    assert_eq!(
        first.impact_requests.len(),
        2,
        "one request per vehicle contact"
    );
    assert_eq!(first.impact_request_count, 2, "request counter increments");
    assert_eq!(
        first.impact_requests[0],
        ImpactRequest {
            relative_speed: 3.0,
            volume_db: -10.0,
            point: Vec3::new(1.0, 2.0, 3.0),
        },
        "3 m/s relative speed maps to -10 dB"
    );
    assert_eq!(
        first.impact_requests[1],
        ImpactRequest {
            relative_speed: 6.0,
            volume_db: 0.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        },
        "6 m/s relative speed maps to 0 dB"
    );

    // Mixing drains pending requests into voices once; an empty impact slice adds no repeat.
    engine.mix_update(
        &listener_at(Vec3::ZERO),
        &vehicle_at(Vec3::ZERO),
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );
    assert!(
        engine.state().impact_requests.is_empty(),
        "requests are consumed when mixed into one-shot voices"
    );
    assert_eq!(engine.state().impact_request_count, 2);

    engine.on_impacts(&[], vehicle);
    assert_eq!(engine.state().impact_request_count, 2);
    assert_eq!(
        engine.state().impact_requests.len(),
        0,
        "no replay from an empty impact slice"
    );

    // Non-vehicle contact alone is ignored.
    let stray = [ImpactEvent {
        body: other,
        relative_speed: 4.0,
        point: Vec3::new(7.0, 8.0, 9.0),
    }];
    engine.on_impacts(&stray, vehicle);
    assert!(engine.state().impact_requests.is_empty());
    assert_eq!(engine.state().impact_request_count, 2);
}

#[test]
fn offscreen_listener_gate_silences_and_restores_audio() {
    let tuning = Tuning::default();
    let engine = default_engine(tuning);
    let state = VehicleState {
        speed: 0.8,
        acceleration: 0.8,
        ..Default::default()
    };
    let input = VehicleInput {
        throttle: 0.5,
        steer: 0.0,
    };
    let vehicle = starter_kit_racing::physics::BodyHandle(0);

    // 100 m away > 60 m max distance: off-screen.
    engine.mix_update(
        &listener_at(Vec3::new(100.0, 0.0, 0.0)),
        &vehicle_at(Vec3::ZERO),
        &state,
        &input,
        0.4,
        DT,
    );
    let offscreen = engine.state();
    assert_close(offscreen.listener_distance, 100.0, "listener distance");
    assert!(
        !offscreen.audible,
        "beyond audio_max_distance is not audible"
    );
    assert_eq!(offscreen.engine_volume_db, -80.0, "engine forced silent");
    assert_eq!(offscreen.skid_volume_db, -80.0, "skid forced silent");
    assert_close(offscreen.synth_gain, 0.0, "synth gain forced zero");

    // Off-screen impacts are drained and dropped.
    let event = [ImpactEvent {
        body: vehicle,
        relative_speed: 4.0,
        point: Vec3::ZERO,
    }];
    engine.on_impacts(&event, vehicle);
    assert!(engine.state().impact_requests.is_empty());
    assert_eq!(engine.state().impact_request_count, 0);

    // Move the listener within 60 m: audible again and stepping resumes from -80 dB.
    engine.mix_update(
        &listener_at(Vec3::new(30.0, 0.0, 0.0)),
        &vehicle_at(Vec3::ZERO),
        &state,
        &input,
        0.4,
        DT,
    );
    engine.on_impacts(
        &[ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(1.0, 0.0, 0.0),
        }],
        vehicle,
    );
    let restored = engine.state();
    assert_close(restored.listener_distance, 30.0, "listener moved in range");
    assert!(restored.audible, "within audio_max_distance is audible");
    // speed 0.8, throttle 0.5 -> target -8 dB; one step from -80 at delta*5.
    assert_close(
        restored.engine_volume_db,
        -80.0 + (-8.0 + 80.0) * (5.0 * DT),
        "engine volume stepping resumes from silence",
    );
    assert_close(
        restored.skid_volume_db,
        -80.0 + 73.142_86_f32 * (10.0 * DT),
        "skid volume stepping resumes from silence",
    );
    assert_close(
        restored.synth_gain,
        synth_gain_step(0.0, 0.228, DT, &tuning),
        "synth gain steps toward 0.228",
    );
    assert_eq!(restored.impact_requests.len(), 1, "audible impact accepted");
    assert_eq!(restored.impact_requests[0].volume_db, -10.0);

    // Without a listener update, defaults stay at distance 0/audible and normal stepping runs.
    let fresh = default_engine(tuning);
    fresh.update_engine(&state, &input, 0.4, DT);
    let audible = fresh.state();
    assert_close(audible.listener_distance, 0.0, "no listener: distance 0");
    assert!(audible.audible, "no listener: audible");
    assert_close(
        audible.engine_volume_db,
        -8.0 * (5.0 * DT),
        "normal engine step without a listener",
    );
}

#[test]
fn gear_model_and_synth_params_follow_three_gear_curve() {
    let tuning = Tuning::default();
    let engine = default_engine(tuning);
    let rest = VehicleState::default();
    let idle = VehicleInput::default();

    for _ in 0..5 {
        engine.update_engine(&rest, &idle, 0.0, DT);
    }
    let rest_state = engine.state();
    assert_eq!(rest_state.gear.gear, 0, "rest stays in gear 0");
    assert_close(rest_state.synth_rpm, 1000.0, "rest synth rpm is idle");

    let full = VehicleState {
        speed: 1.0,
        acceleration: 1.0,
        ..Default::default()
    };
    let full_input = VehicleInput {
        throttle: 1.0,
        steer: 0.0,
    };
    let mut prev_gear = engine.state().gear.gear;
    let mut shifts = Vec::new();
    let mut just_shifted = false;
    for _ in 0..400 {
        engine.update_engine(&full, &full_input, 0.0, DT);
        let state = engine.state();
        if state.gear.gear > prev_gear {
            shifts.push(state.gear.gear);
            assert_close(state.synth_load, 0.0, "shift frame cuts synth load to 0");
            just_shifted = true;
        } else if just_shifted {
            assert_close(state.synth_load, 0.0, "load stays cut inside shift window");
            just_shifted = false;
        }
        prev_gear = state.gear.gear;
    }
    assert_eq!(
        shifts,
        vec![1, 2],
        "full throttle upshifts through gears 1 and 2"
    );

    let top = engine.state();
    assert_eq!(top.gear.gear, 2, "top gear reached");
    assert_close(top.gear.rpm, 1.05, "rpm settles at clamp target 1.05");
    assert_close(
        top.synth_rpm,
        synth_rpm(&top.gear, &tuning),
        "synth rpm follows idle + (redline - idle) * gear rpm",
    );
    assert_close(top.synth_load, 1.0, "full load outside the shift window");
    assert_close(top.synth_gain, 0.3, "synth gain approaches 0.3");
}

fn shared_run(style: ControllerStyle) -> AudioState {
    let tuning = Tuning::default();
    let dir = TempDir::new("shared");
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let mut game = Game::with_style(tuning, style, timer);
    game.vehicle_state = VehicleState {
        speed: 0.7,
        acceleration: 0.5,
        ..Default::default()
    };
    game.input = VehicleInput {
        throttle: 0.4,
        steer: 0.0,
    };
    let listener = listener_at(Vec3::new(20.0, 0.0, 0.0));
    let vehicle = vehicle_at(Vec3::ZERO);
    let tip = [ImpactEvent {
        body: game.body,
        relative_speed: 3.5,
        point: Vec3::new(1.0, 0.0, 0.0),
    }];
    for _ in 0..10 {
        game.audio.mix_update(
            &listener,
            &vehicle,
            &game.vehicle_state,
            &game.input,
            0.1,
            DT,
        );
    }
    game.audio.on_impacts(&tip, game.body);
    game.audio.mix_update(
        &listener,
        &vehicle,
        &game.vehicle_state,
        &game.input,
        0.1,
        DT,
    );
    game.audio.state()
}

#[test]
fn shared_speed_mapping_is_identical_across_controller_styles() {
    let arcade = shared_run(ControllerStyle::Arcade);
    let suspension = shared_run(ControllerStyle::Suspension);
    assert_eq!(
        arcade, suspension,
        "both controllers feed the same VehicleState contract to the audio systems"
    );
    assert!(arcade.audible, "listener within 60 m is audible");
    assert_eq!(
        arcade.impact_requests.len(),
        0,
        "impact was mixed into a voice"
    );
    assert_eq!(arcade.impact_request_count, 1);
    assert!(
        arcade.engine_pitch > AudioState::default().engine_pitch,
        "engine pitch follows the shared speed"
    );
    assert_ne!(
        arcade.engine_volume_db,
        AudioState::default().engine_volume_db,
        "engine volume follows speed and throttle"
    );
}

// ---------------------------------------------------------------------------
// Mixer / buffer-rendered playback tests (replacing the old engine plugin tests)
// ---------------------------------------------------------------------------

#[test]
fn engine_sound_mode_selects_sample_or_synth_output() {
    let tuning = Tuning::default();
    assert_eq!(
        EngineSoundMode::default(),
        EngineSoundMode::Sample,
        "Godot sample engine is the default mode"
    );

    let state = AudioState {
        engine_volume_db: -9.5,
        engine_pitch: 1.75,
        synth_gain: 0.21,
        ..Default::default()
    };
    assert_close(
        sample_engine_volume_db(EngineSoundMode::Sample, &state, &tuning),
        state.engine_volume_db,
        "Sample mode uses the engine volume dB",
    );
    assert_close(
        sample_engine_speed(EngineSoundMode::Sample, &state),
        state.engine_pitch,
        "Sample mode uses the engine pitch",
    );
    assert_close(
        synth_engine_gain(EngineSoundMode::Sample, &state),
        0.0,
        "Sample mode mutes the synth gain",
    );

    assert_close(
        sample_engine_volume_db(EngineSoundMode::Synth, &state, &tuning),
        tuning.skid_volume_db_off,
        "Synth mode silences the sample engine at the off dB",
    );
    assert_close(
        sample_engine_volume_db(EngineSoundMode::Synth, &state, &tuning),
        -80.0,
        "Godot off volume is -80 dB",
    );
    assert_close(
        sample_engine_speed(EngineSoundMode::Synth, &state),
        1.0,
        "Synth mode keeps the muted sample at unit speed",
    );
    assert_close(
        synth_engine_gain(EngineSoundMode::Synth, &state),
        state.synth_gain,
        "Synth mode drives the synth gain",
    );
    let offscreen = AudioState {
        synth_gain: 0.0,
        ..state
    };
    assert_close(
        synth_engine_gain(EngineSoundMode::Synth, &offscreen),
        0.0,
        "off-screen synth gain stays silent",
    );
}

#[test]
fn decoded_shipped_oggs_are_finite_non_silent_mono_samples() {
    let bank = SampleBank::load(&assets_root()).expect("decode all shipped OGG samples");
    for (name, sample) in [
        ("engine", &bank.engine),
        ("engine-motorcycle", &bank.engine_motorcycle),
        ("impact", &bank.impact),
        ("skid", &bank.skid),
    ] {
        assert!(!sample.samples.is_empty(), "{name} decodes to samples");
        assert!(
            sample.sample_rate >= 8_000 && sample.sample_rate <= 96_000,
            "{name} reports a plausible sample rate: {}",
            sample.sample_rate
        );
        assert!(
            sample.samples.iter().all(|sample| sample.is_finite()),
            "{name} decoded samples are finite"
        );
        assert!(
            rms(&sample.samples) > 1e-4,
            "{name} decoded samples are non-silent"
        );
        assert!(
            max_abs(&sample.samples) <= 1.0 + TOL,
            "{name} decoded samples stay bounded"
        );
    }
}

#[test]
fn sample_engine_pitch_remap_changes_loop_period_in_rendered_buffer() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(impulse_bank());
    engine.set_state(seeded_state(0.0, 1.0));

    let mut slow = vec![0.0_f32; 192];
    engine.render_into(&mut slow, 192);
    assert!(
        slow[0].abs() > 0.5,
        "pitch 1 plays the loop's impulse at frame 0: {}",
        slow[0]
    );
    assert!(
        slow[64].abs() > 0.5,
        "pitch 1 repeats the loop impulse every 64 frames: {}",
        slow[64]
    );
    assert!(
        slow[32].abs() < 0.05,
        "no impulse at frame 32 at pitch 1: {}",
        slow[32]
    );

    engine.set_state(seeded_state(0.0, 2.0));
    let mut fast = vec![0.0_f32; 192];
    engine.render_into(&mut fast, 192);
    assert!(
        fast[32].abs() > 0.5,
        "pitch 2 reaches the loop impulse at frame 32 (double playback rate): {}",
        fast[32]
    );
    assert!(
        fast[64].abs() > 0.5,
        "pitch 2 reaches the loop again at frame 64: {}",
        fast[64]
    );
    assert!(
        fast[32].abs() > slow[32].abs() + 0.4,
        "doubling pitch advances the sample pointer twice as fast"
    );
}

#[test]
fn sample_engine_volume_remap_scales_rendered_amplitude() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.25));
    engine.set_state(seeded_state(0.0, 1.0));

    let mut loud = vec![0.0_f32; 2048];
    engine.render_into(&mut loud, 2048);
    let loud_rms = rms(&loud[1536..]);

    engine.set_state(seeded_state(-20.0, 1.0));
    let mut quiet = vec![0.0_f32; 2048];
    engine.render_into(&mut quiet, 2048);
    let quiet_rms = rms(&quiet[1536..]);

    assert!(loud_rms > 0.05, "loud engine sample renders: {loud_rms}");
    assert!(
        quiet_rms > 0.001,
        "quiet engine sample renders: {quiet_rms}"
    );
    let ratio = quiet_rms / loud_rms;
    assert!(
        (ratio - 0.1).abs() < 0.02,
        "-20 dB remap scales amplitude by 0.1: ratio {ratio}"
    );
}

#[test]
fn spatial_attenuation_derives_gain_from_listener_transform() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.25));
    engine.set_state(seeded_state(0.0, 1.0));

    let render_at_distance = |distance: f32| -> f32 {
        engine.update_listener(&listener_at(Vec3::new(distance, 0.0, 0.0)), Vec3::ZERO);
        let mut buffer = vec![0.0_f32; 2048];
        engine.render_into(&mut buffer, 2048);
        rms(&buffer[1536..]) as f32
    };

    let near = render_at_distance(10.0);
    let mid = render_at_distance(40.0);
    let edge = render_at_distance(60.0);
    let far = render_at_distance(61.0);

    assert!(near > 0.05, "near listener is audible: {near}");
    assert!(
        mid < near && mid > edge,
        "attenuation falls with distance: near {near}, mid {mid}, edge {edge}"
    );
    assert_eq!(
        far, 0.0,
        "beyond audio_max_distance the rendered buffer is silent"
    );
    assert_close(
        engine.state().listener_distance,
        61.0,
        "listener distance comes from the listener transform",
    );
    assert!(!engine.state().audible, "61 m is off-screen");
}

#[test]
fn spatial_attenuation_uses_the_camera_rig_transform() {
    let tuning = Tuning::default();
    let rig = CameraRig::new(&tuning);
    let camera_transform = camera::rig_transform(&rig, &tuning);
    let vehicle = vehicle_at(Vec3::new(0.0, 0.0, -25.0));
    let expected_distance = camera_transform.translation.distance(vehicle.translation);

    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.mix_update(
        &camera_transform,
        &vehicle,
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );
    let state = engine.state();
    assert_close(
        state.listener_distance,
        expected_distance,
        "listener distance is the camera rig to vehicle distance",
    );
    assert!(
        state.audible,
        "camera rig follow distance stays within audio_max_distance"
    );
}

#[test]
fn engine_synth_mode_replaces_sample_engine_in_the_mix() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.5));
    let state = AudioState {
        engine_volume_db: -6.0,
        engine_pitch: 1.0,
        synth_gain: 0.2,
        synth_rpm: 3500.0,
        synth_load: 0.5,
        ..Default::default()
    };
    engine.set_state(state);

    let mut sample_buffer = vec![0.0_f32; 2048];
    engine.render_into(&mut sample_buffer, 2048);
    assert!(
        rms(&sample_buffer) > 0.01,
        "sample engine renders in Sample mode"
    );

    engine.set_engine_mode(EngineSoundMode::Synth);
    let mut synth_buffer = vec![0.0_f32; 2048];
    engine.render_into(&mut synth_buffer, 2048);
    assert!(
        rms(&synth_buffer) > 0.001,
        "procedural synth renders in Synth mode"
    );
    assert_ne!(
        sample_buffer, synth_buffer,
        "Synth mode replaces the sample engine voice"
    );
    assert!(max_abs(&synth_buffer) <= 1.0, "synth mix stays bounded");
}

#[test]
fn impact_one_shot_sample_plays_once_and_then_goes_silent() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.0));
    engine.set_state(AudioState {
        engine_volume_db: tuning.skid_volume_db_off,
        skid_volume_db: tuning.skid_volume_db_off,
        synth_gain: 0.0,
        ..Default::default()
    });
    let vehicle = starter_kit_racing::physics::BodyHandle(0);
    engine.on_impacts(
        &[ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(1.0, 0.0, 0.0),
        }],
        vehicle,
    );
    engine.mix_update(
        &listener_at(Vec3::ZERO),
        &vehicle_at(Vec3::ZERO),
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );

    let mut first = vec![0.0_f32; 512];
    engine.render_into(&mut first, 512);
    assert!(
        max_abs(&first[..200]) > 0.05,
        "impact one-shot starts audibly: {}",
        max_abs(&first[..200])
    );
    assert!(
        max_abs(&first[300..]) < 1e-6,
        "impact one-shot finishes after the sample length: {}",
        max_abs(&first[300..])
    );
    assert_eq!(engine.active_impact_voices(), 0, "one-shot voice retired");

    let mut later = vec![0.0_f32; 512];
    engine.render_into(&mut later, 512);
    assert!(
        max_abs(&later) < 1e-6,
        "impact does not loop or replay: {}",
        max_abs(&later)
    );
    assert_eq!(
        engine.state().impact_request_count,
        1,
        "counter is not reset after mixing"
    );
}

#[test]
fn impact_synth_mode_renders_a_bounded_one_shot_voice() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.0));
    engine.set_state(AudioState {
        engine_volume_db: tuning.skid_volume_db_off,
        skid_volume_db: tuning.skid_volume_db_off,
        synth_gain: 0.0,
        ..Default::default()
    });
    engine.set_impact_mode(ImpactSoundMode::Synth);
    assert_eq!(engine.impact_mode(), ImpactSoundMode::Synth);

    let vehicle = starter_kit_racing::physics::BodyHandle(0);
    let requests = [
        ImpactEvent {
            body: vehicle,
            relative_speed: 1.0,
            point: Vec3::new(1.0, 2.0, 3.0),
        },
        ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        },
    ];
    engine.on_impacts(&requests, vehicle);
    engine.mix_update(
        &listener_at(Vec3::ZERO),
        &vehicle_at(Vec3::ZERO),
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );
    assert_eq!(
        engine.active_impact_voices(),
        2,
        "one synth voice per pending impact request"
    );

    let buffer_len = IMPACT_SAMPLE_RATE as usize;
    let mut buffer = vec![0.0_f32; buffer_len + 512];
    engine.render_into(&mut buffer, buffer_len + 512);
    assert!(
        max_abs(&buffer) > 0.01,
        "synth impact mixes into the buffer: {}",
        max_abs(&buffer)
    );
    assert!(
        buffer
            .iter()
            .all(|sample| sample.is_finite() && sample.abs() <= 1.0),
        "synth impact buffer is finite and clip-free"
    );
    assert_eq!(
        engine.active_impact_voices(),
        0,
        "synth one-shots retire after their finite duration"
    );
}

#[test]
fn missing_sample_bank_drains_requests_and_renders_silence() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_state(AudioState {
        engine_volume_db: tuning.skid_volume_db_off,
        skid_volume_db: tuning.skid_volume_db_off,
        synth_gain: 0.0,
        ..Default::default()
    });
    let vehicle = starter_kit_racing::physics::BodyHandle(0);
    engine.on_impacts(
        &[ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::ZERO,
        }],
        vehicle,
    );
    engine.mix_update(
        &listener_at(Vec3::ZERO),
        &vehicle_at(Vec3::ZERO),
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );
    assert!(
        engine.state().impact_requests.is_empty(),
        "requests still drain when the impact source is absent"
    );
    assert_eq!(
        engine.active_impact_voices(),
        0,
        "missing impact sample spawns no voice"
    );
    let mut buffer = vec![0.0_f32; 512];
    engine.render_into(&mut buffer, 512);
    assert!(
        max_abs(&buffer) < 1e-6,
        "missing sample bank renders silence: {}",
        max_abs(&buffer)
    );
}

#[test]
fn rendered_mix_never_exceeds_unity_even_with_all_voices_loud() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    engine.set_samples(constant_bank(0.9));
    engine.set_engine_mode(EngineSoundMode::Synth);
    let mut state = AudioState {
        engine_volume_db: 0.0,
        engine_pitch: 1.5,
        skid_volume_db: 0.0,
        skid_pitch: 1.5,
        synth_gain: 0.3,
        synth_rpm: 6700.0,
        synth_load: 1.0,
        ..Default::default()
    };
    state.gear.rpm = 1.0;
    engine.set_state(state);
    let vehicle = starter_kit_racing::physics::BodyHandle(0);
    let events: Vec<ImpactEvent> = (0..4)
        .map(|_| ImpactEvent {
            body: vehicle,
            relative_speed: 6.0,
            point: Vec3::ZERO,
        })
        .collect();
    engine.on_impacts(&events, vehicle);
    engine.mix_update(
        &listener_at(Vec3::ZERO),
        &vehicle_at(Vec3::ZERO),
        &VehicleState::default(),
        &VehicleInput::default(),
        0.0,
        DT,
    );

    let frames = 8192;
    let mut buffer = vec![0.0_f32; frames];
    engine.render_into(&mut buffer, frames);
    assert!(
        buffer.iter().all(|sample| sample.is_finite()),
        "mix buffer is finite"
    );
    assert!(
        max_abs(&buffer) <= 1.0,
        "mix stays inside [-1, 1] no clipping: peak {}",
        max_abs(&buffer)
    );
    assert!(rms(&buffer) > 0.01, "loud mix is audible");
}

#[test]
fn skid_sample_voice_renders_with_its_pitch_and_volume() {
    let tuning = Tuning::default();
    let engine = AudioEngine::new(&tuning, ENGINE_SYNTH_SAMPLE_RATE);
    // A 64-frame loop of a sine exposed at index 0..64.
    let skid: Vec<f32> = (0..64)
        .map(|i| (TAU * i as f32 / 64.0).sin() * 0.5)
        .collect();
    engine.set_samples(SampleBank {
        engine: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
        engine_motorcycle: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
        impact: Sample::new(vec![0.0; 64], IMPACT_SAMPLE_RATE),
        skid: Sample::new(skid, IMPACT_SAMPLE_RATE),
    });
    engine.set_state(AudioState {
        engine_volume_db: tuning.skid_volume_db_off,
        skid_volume_db: -6.0,
        skid_pitch: 2.0,
        synth_gain: 0.0,
        ..Default::default()
    });
    let mut buffer = vec![0.0_f32; 1024];
    engine.render_into(&mut buffer, 1024);
    assert!(
        rms(&buffer) > 0.001,
        "skid sample voice renders while audible: {}",
        rms(&buffer)
    );
    assert!(max_abs(&buffer) <= 1.0, "skid sample stays bounded");
    assert_eq!(
        engine.state().skid_pitch,
        2.0,
        "skid playback step follows the pitch remap"
    );
}
