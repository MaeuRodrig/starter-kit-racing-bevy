//! Headless runtime-audio tests for M7 T3 (S1, S3, S4, S5, S6, S8): the `AudioState` resource
//! and the pure-state update systems driven from `VehicleState`/`VehicleInput`/`BodyTilt` and
//! `ImpactQueue`. No audio device, no asset server, no physics plugin; golden numbers come from
//! the T1 formulas (Godot `vehicle.gd:149-196` and JS `Audio.js`).

use std::time::Duration;

use bevy::audio::{AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, Volume};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;

use starter_kit_racing::audio::engine_synth::{EngineSynth, EngineSynthParams};
use starter_kit_racing::audio::{
    AudioListener, AudioState, EngineSoundMode, EngineSynthHandle, GearModel, ImpactRequest,
    ImpactSound, SampleEngineSound, SkidSound, SynthEngineSound, VehicleAudioPlugin,
    sample_engine_speed, sample_engine_volume_db, spawn_impact_sounds, spawn_vehicle_audio,
    sync_synth_params, synth_engine_gain, synth_gain_step, synth_rpm,
};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::physics::{ImpactEvent, ImpactQueue};
use starter_kit_racing::scene_assets::{AUDIO_SAMPLES, AssetHandles};
use starter_kit_racing::vehicle::{
    BodyTilt, ControllerStyle, VehicleBody, VehicleInput, VehicleState,
};

const FIXED_DT_SECS: f64 = 1.0 / 60.0;
const DT: f32 = 1.0 / 60.0;
const TOL: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Headless app with `VehicleAudioPlugin`, the shared resources and a seeded clock.
fn audio_app_with_style(tuning: Tuning, style: Option<ControllerStyle>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, VehicleAudioPlugin));
    app.insert_resource(tuning);
    if let Some(style) = style {
        app.insert_resource(style);
    }
    app.insert_resource(VehicleInput::default());
    app.insert_resource(ImpactQueue::default());
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.finish();
    // Prime the clock: `TimePlugin`'s first update has delta 0.
    app.update();
    app
}

fn audio_app(tuning: Tuning) -> App {
    audio_app_with_style(tuning, None)
}

fn spawn_vehicle(app: &mut App, state: VehicleState) -> Entity {
    app.world_mut()
        .spawn((VehicleBody, state, Transform::default()))
        .id()
}

fn spawn_tilt(app: &mut App, lean: f32) -> Entity {
    app.world_mut()
        .spawn((BodyTilt { lean, pitch: 0.0 }, Transform::default()))
        .id()
}

fn spawn_listener(app: &mut App, translation: Vec3) -> Entity {
    app.world_mut()
        .spawn((
            AudioListener,
            GlobalTransform::from_translation(translation),
        ))
        .id()
}

fn set_state(app: &mut App, vehicle: Entity, speed: f32, acceleration: f32) {
    *app.world_mut().get_mut::<VehicleState>(vehicle).unwrap() = VehicleState {
        speed,
        acceleration,
        ..default()
    };
}

fn set_lean(app: &mut App, tilt: Entity, lean: f32) {
    app.world_mut().get_mut::<BodyTilt>(tilt).unwrap().lean = lean;
}

fn set_throttle(app: &mut App, throttle: f32) {
    app.world_mut().resource_mut::<VehicleInput>().throttle = throttle;
}

fn audio(app: &App) -> AudioState {
    app.world().resource::<AudioState>().clone()
}

#[test]
fn default_state_and_engine_remaps_track_speed_and_throttle() {
    let tuning = Tuning::default();
    let mut app = audio_app(tuning);

    let default = audio(&app);
    assert_eq!(
        default,
        AudioState::default(),
        "plugin initializes defaults"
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

    let vehicle = spawn_vehicle(&mut app, VehicleState::default());
    set_state(&mut app, vehicle, 0.5, 0.5);
    set_throttle(&mut app, 0.2);
    {
        let mut state = app.world_mut().resource_mut::<AudioState>();
        state.engine_volume_db = -10.0;
        state.engine_pitch = 1.5;
    }
    app.update();
    let stepped = audio(&app);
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

    // Rest steady state: full convergence to -15 dB and 0.5 pitch.
    set_state(&mut app, vehicle, 0.0, 0.0);
    set_throttle(&mut app, 0.0);
    for _ in 0..360 {
        app.update();
    }
    let rest = audio(&app);
    assert_close(rest.engine_volume_db, -15.0, "rest engine volume floor");
    assert_close(rest.engine_pitch, 0.5, "rest engine pitch floor");

    // Full speed/full throttle: -5 dB and 3.2 pitch.
    set_state(&mut app, vehicle, 1.0, 1.0);
    set_throttle(&mut app, 1.0);
    for _ in 0..360 {
        app.update();
    }
    let full = audio(&app);
    assert_close(full.engine_volume_db, -5.0, "full engine volume ceiling");
    assert_close(
        full.engine_pitch,
        3.2,
        "full pitch 3.0 + throttle bonus 0.2",
    );
}

#[test]
fn skid_audio_gate_and_pitch_lerp() {
    let tuning = Tuning::default();
    let mut app = audio_app(tuning);
    let vehicle = spawn_vehicle(&mut app, VehicleState::default());
    let tilt = spawn_tilt(&mut app, 0.0);

    // Drift intensity exactly 0.25: strict `>` gate keeps skid silent.
    set_state(&mut app, vehicle, 0.5, 0.25);
    set_lean(&mut app, tilt, 0.0);
    app.update();
    let silent = audio(&app);
    assert_eq!(
        silent.skid_volume_db, -80.0,
        "threshold keeps skid at -80 dB"
    );
    assert_close(silent.skid_pitch, 1.0, "pitch below speed 1 stays 1.0");

    // speed |2.5 - 2.5| + |0.4| * 2 = 0.8 > 0.25.
    set_state(&mut app, vehicle, 2.5, 2.5);
    set_lean(&mut app, tilt, 0.4);
    app.update();
    let first = audio(&app);
    // intensity 0.8 -> target remap(.8, .25, 2, -10, 0) = -6.857143; step from -80 at 10*delta.
    assert_close(
        first.skid_volume_db,
        -80.0 + 73.142_86_f32 * (10.0 * DT),
        "skid volume rises toward the remapped dB",
    );
    assert_close(first.skid_pitch, 1.15, "pitch lerps 0.1 toward clamp(2.5)");

    app.update();
    let second = audio(&app);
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
    let mut app = audio_app(tuning);
    let vehicle = spawn_vehicle(&mut app, VehicleState::default());
    let other = app.world_mut().spawn(Transform::default()).id();

    {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        queue.0.push(ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(1.0, 2.0, 3.0),
        });
        queue.0.push(ImpactEvent {
            body: other,
            relative_speed: 9.0,
            point: Vec3::new(9.0, 9.0, 9.0),
        });
        queue.0.push(ImpactEvent {
            body: vehicle,
            relative_speed: 6.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        });
    }
    app.update();

    assert!(
        app.world().resource::<ImpactQueue>().0.is_empty(),
        "queue drained"
    );
    let first = audio(&app);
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

    // Next update with an empty queue adds no repeat.
    app.update();
    let second = audio(&app);
    assert_eq!(
        second.impact_requests.len(),
        2,
        "no replay from an empty queue"
    );
    assert_eq!(second.impact_request_count, 2);

    // Non-vehicle contact alone is ignored and still drained.
    app.world_mut()
        .resource_mut::<ImpactQueue>()
        .0
        .push(ImpactEvent {
            body: other,
            relative_speed: 4.0,
            point: Vec3::new(7.0, 8.0, 9.0),
        });
    app.update();
    assert!(
        app.world().resource::<ImpactQueue>().0.is_empty(),
        "ignored event drained"
    );
    let third = audio(&app);
    assert_eq!(
        third.impact_requests.len(),
        2,
        "NPC contact adds no request"
    );
    assert_eq!(third.impact_request_count, 2);

    // No vehicle body: drain and ignore without panicking.
    let mut no_vehicle = audio_app(Tuning::default());
    let stray = no_vehicle.world_mut().spawn(Transform::default()).id();
    no_vehicle
        .world_mut()
        .resource_mut::<ImpactQueue>()
        .0
        .push(ImpactEvent {
            body: stray,
            relative_speed: 4.0,
            point: Vec3::ZERO,
        });
    no_vehicle.update();
    assert!(no_vehicle.world().resource::<ImpactQueue>().0.is_empty());
    let empty = audio(&no_vehicle);
    assert!(empty.impact_requests.is_empty());
    assert_eq!(empty.impact_request_count, 0);
}

#[test]
fn offscreen_listener_gate_silences_and_restores_audio() {
    let tuning = Tuning::default();
    let mut app = audio_app(tuning);
    let vehicle = spawn_vehicle(&mut app, VehicleState::default());
    let tilt = spawn_tilt(&mut app, 0.4);
    let listener = spawn_listener(&mut app, Vec3::new(100.0, 0.0, 0.0));
    set_state(&mut app, vehicle, 0.8, 0.8);
    set_throttle(&mut app, 0.5);
    let _ = tilt;

    // 100 m away > 60 m max distance: off-screen.
    app.update();
    let offscreen = audio(&app);
    assert_close(offscreen.listener_distance, 100.0, "listener distance");
    assert!(
        !offscreen.audible,
        "beyond audio_max_distance is not audible"
    );
    assert_eq!(offscreen.engine_volume_db, -80.0, "engine forced silent");
    assert_eq!(offscreen.skid_volume_db, -80.0, "skid forced silent");
    assert_close(offscreen.synth_gain, 0.0, "synth gain forced zero");

    // Off-screen impacts are drained and dropped.
    app.world_mut()
        .resource_mut::<ImpactQueue>()
        .0
        .push(ImpactEvent {
            body: vehicle,
            relative_speed: 4.0,
            point: Vec3::ZERO,
        });
    app.update();
    assert!(
        app.world().resource::<ImpactQueue>().0.is_empty(),
        "event drained"
    );
    let dropped = audio(&app);
    assert!(
        dropped.impact_requests.is_empty(),
        "off-screen impact dropped"
    );
    assert_eq!(dropped.impact_request_count, 0);

    // Move the listener within 60 m: audible again and stepping resumes from -80 dB.
    *app.world_mut()
        .get_mut::<GlobalTransform>(listener)
        .unwrap() = GlobalTransform::from_translation(Vec3::new(30.0, 0.0, 0.0));
    app.world_mut()
        .resource_mut::<ImpactQueue>()
        .0
        .push(ImpactEvent {
            body: vehicle,
            relative_speed: 3.0,
            point: Vec3::new(1.0, 0.0, 0.0),
        });
    app.update();
    let restored = audio(&app);
    assert_close(restored.listener_distance, 30.0, "listener moved in range");
    assert!(restored.audible, "within audio_max_distance is audible");
    // speed 0.8, throttle 0.5 -> target -8 dB; one step from -80 at delta*5.
    assert_close(
        restored.engine_volume_db,
        -80.0 + (-8.0 + 80.0) * (5.0 * DT),
        "engine volume stepping resumes from silence",
    );
    // Drift intensity 0.8 -> skid target -6.857143; step from -80 at 10*delta.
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

    // No listener at all: distance 0 and audible.
    let mut no_listener = audio_app(Tuning::default());
    let vehicle = spawn_vehicle(&mut no_listener, VehicleState::default());
    set_state(&mut no_listener, vehicle, 0.8, 0.8);
    set_throttle(&mut no_listener, 0.5);
    no_listener.update();
    let audible = audio(&no_listener);
    assert_close(audible.listener_distance, 0.0, "no listener: distance 0");
    assert!(audible.audible, "no listener: audible");
    assert_close(
        audible.engine_volume_db,
        -8.0 * (5.0 * DT),
        "normal engine step without a listener",
    );

    // No vehicle body: listener distance and audibility state stay unchanged.
    let mut no_vehicle = audio_app(Tuning::default());
    let _listener = spawn_listener(&mut no_vehicle, Vec3::new(10.0, 0.0, 0.0));
    {
        let mut state = no_vehicle.world_mut().resource_mut::<AudioState>();
        state.listener_distance = 5.0;
        state.audible = false;
    }
    no_vehicle.update();
    let kept = audio(&no_vehicle);
    assert_close(
        kept.listener_distance,
        5.0,
        "no vehicle keeps listener distance",
    );
    assert!(!kept.audible, "no vehicle keeps audibility");
}

#[test]
fn gear_model_and_synth_params_follow_three_gear_curve() {
    let tuning = Tuning::default();
    let mut app = audio_app(tuning);
    let vehicle = spawn_vehicle(&mut app, VehicleState::default());

    for _ in 0..5 {
        app.update();
    }
    let rest = audio(&app);
    assert_eq!(rest.gear.gear, 0, "rest stays in gear 0");
    assert_close(rest.synth_rpm, 1000.0, "rest synth rpm is idle");

    set_state(&mut app, vehicle, 1.0, 1.0);
    set_throttle(&mut app, 1.0);
    let mut prev_gear = audio(&app).gear.gear;
    let mut shifts = Vec::new();
    let mut just_shifted = false;
    for _ in 0..400 {
        app.update();
        let state = audio(&app);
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

    let full = audio(&app);
    assert_eq!(full.gear.gear, 2, "top gear reached");
    assert_close(full.gear.rpm, 1.05, "rpm settles at clamp target 1.05");
    assert_close(
        full.synth_rpm,
        synth_rpm(&full.gear, &tuning),
        "synth rpm follows idle + (redline - idle) * gear rpm",
    );
    assert_close(full.synth_load, 1.0, "full load outside the shift window");
    assert_close(full.synth_gain, 0.3, "synth gain approaches 0.3");
}

fn shared_run(style: ControllerStyle) -> AudioState {
    let tuning = Tuning::default();
    let mut app = audio_app_with_style(tuning, Some(style));
    let vehicle = spawn_vehicle(
        &mut app,
        VehicleState {
            speed: 0.7,
            acceleration: 0.5,
            ..default()
        },
    );
    let _tilt = spawn_tilt(&mut app, 0.1);
    let _listener = spawn_listener(&mut app, Vec3::new(20.0, 0.0, 0.0));
    set_throttle(&mut app, 0.4);
    app.world_mut()
        .resource_mut::<ImpactQueue>()
        .0
        .push(ImpactEvent {
            body: vehicle,
            relative_speed: 3.5,
            point: Vec3::new(1.0, 0.0, 0.0),
        });
    for _ in 0..10 {
        app.update();
    }
    audio(&app)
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
    assert_eq!(arcade.impact_requests.len(), 1, "impact request collected");
    assert_eq!(arcade.impact_request_count, 1);
    assert!(
        arcade.engine_pitch > AudioState::default().engine_pitch,
        "engine pitch follows the shared speed",
    );
    assert_ne!(
        arcade.engine_volume_db,
        AudioState::default().engine_volume_db,
        "engine volume follows speed and throttle",
    );
}

// ---------------------------------------------------------------------------
// T4 playback wiring tests
// ---------------------------------------------------------------------------

/// Fresh headless app with the asset storages `spawn_vehicle_audio` needs and no audio device.
fn playback_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    app.insert_resource(Assets::<EngineSynth>::default());
    app.insert_resource(Assets::<AudioSource>::default());
    app.finish();
    app
}

fn sample_audio_handles(app: &mut App) -> AssetHandles {
    let mut handles = AssetHandles::default();
    let mut assets = app.world_mut().resource_mut::<Assets<AudioSource>>();
    for (index, name) in AUDIO_SAMPLES.iter().enumerate() {
        let handle = assets.add(AudioSource {
            bytes: std::sync::Arc::from(vec![index as u8]),
        });
        handles.audio.insert(name, handle);
    }
    handles
}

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
        ..default()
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
        ..state.clone()
    };
    assert_close(
        synth_engine_gain(EngineSoundMode::Synth, &offscreen),
        0.0,
        "off-screen synth gain stays silent",
    );
}

fn impact_app(handles: AssetHandles, state: AudioState) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    app.insert_resource(handles);
    app.insert_resource(state);
    app.add_systems(Update, spawn_impact_sounds);
    app.finish();
    app
}

#[test]
fn spawn_impact_sounds_consumes_each_pending_request_once() {
    let mut handles = AssetHandles::default();
    let impact_handle = Handle::<AudioSource>::default();
    handles.audio.insert("impact", impact_handle.clone());

    let requests = vec![
        ImpactRequest {
            relative_speed: 3.0,
            volume_db: -10.0,
            point: Vec3::new(1.0, 2.0, 3.0),
        },
        ImpactRequest {
            relative_speed: 6.0,
            volume_db: 0.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        },
    ];
    let state = AudioState {
        impact_requests: requests.clone(),
        impact_request_count: requests.len(),
        ..default()
    };
    let mut app = impact_app(handles, state);
    app.update();

    let spawned: Vec<(Handle<AudioSource>, PlaybackSettings, Vec3)> = app
        .world_mut()
        .query_filtered::<(&AudioPlayer<AudioSource>, &PlaybackSettings, &Transform), With<ImpactSound>>()
        .iter(app.world())
        .map(|(player, settings, transform)| {
            (player.0.clone(), *settings, transform.translation)
        })
        .collect();
    assert_eq!(spawned.len(), 2, "one entity per pending impact request");
    for request in &requests {
        let (handle, settings, _) = spawned
            .iter()
            .find(|(_, _, translation)| *translation == request.point)
            .unwrap_or_else(|| panic!("impact at {:?} was spawned", request.point));
        assert_eq!(*handle, impact_handle, "impact handle cloned");
        assert!(
            matches!(settings.mode, PlaybackMode::Despawn),
            "one-shot despawns"
        );
        assert!(settings.spatial, "impact is spatial");
        assert_eq!(
            settings.volume,
            Volume::Decibels(request.volume_db),
            "impact uses the request dB volume"
        );
    }
    let drained = app.world().resource::<AudioState>();
    assert!(drained.impact_requests.is_empty(), "requests drained");
    assert_eq!(
        drained.impact_request_count,
        requests.len(),
        "counter is not reset"
    );

    // A second update with an empty queue replays nothing.
    app.update();
    let repeated = app
        .world_mut()
        .query_filtered::<Entity, With<ImpactSound>>()
        .iter(app.world())
        .count();
    assert_eq!(repeated, 2, "empty queue adds no impact entities");

    // Absent impact handle: drain the queue without spawning.
    let no_handle = AudioState {
        impact_requests: vec![ImpactRequest {
            relative_speed: 3.0,
            volume_db: -10.0,
            point: Vec3::ZERO,
        }],
        ..default()
    };
    let mut without_handle = impact_app(AssetHandles::default(), no_handle);
    without_handle.update();
    let count = without_handle
        .world_mut()
        .query_filtered::<Entity, With<ImpactSound>>()
        .iter(without_handle.world())
        .count();
    assert_eq!(count, 0, "missing impact handle spawns nothing");
    assert!(
        without_handle
            .world()
            .resource::<AudioState>()
            .impact_requests
            .is_empty(),
        "requests still drained when the handle is absent"
    );
}

#[test]
fn spawn_vehicle_audio_spawns_spatial_loop_players_parented_to_model_root() {
    let mut app = playback_app();
    app.insert_resource(AudioState::default());
    app.add_systems(Update, sync_synth_params);
    app.finish();

    let handles = sample_audio_handles(&mut app);
    let root = app
        .world_mut()
        .spawn((Transform::default(), GlobalTransform::default()))
        .id();
    let _ = spawn_vehicle_audio(app.world_mut(), &handles, Some(root));

    let sample: Vec<(Handle<AudioSource>, PlaybackSettings, Entity)> = app
        .world_mut()
        .query_filtered::<(&AudioPlayer<AudioSource>, &PlaybackSettings, &ChildOf), With<SampleEngineSound>>()
        .iter(app.world())
        .map(|(player, settings, child)| (player.0.clone(), *settings, child.parent()))
        .collect();
    assert_eq!(sample.len(), 1, "one sample engine player");
    let (sample_handle, sample_settings, sample_parent) = &sample[0];
    assert_eq!(
        *sample_handle,
        *handles.audio("engine").expect("engine sample handle"),
        "sample engine uses the engine sample"
    );
    assert!(
        matches!(sample_settings.mode, PlaybackMode::Loop),
        "engine loops"
    );
    assert!(sample_settings.spatial, "engine is spatial");
    assert_eq!(
        sample_settings.volume,
        Volume::Linear(0.0),
        "engine starts silent until synced"
    );
    assert_eq!(*sample_parent, root, "engine is parented to the model root");

    let skid: Vec<(Handle<AudioSource>, PlaybackSettings, Entity)> = app
        .world_mut()
        .query_filtered::<(&AudioPlayer<AudioSource>, &PlaybackSettings, &ChildOf), With<SkidSound>>()
        .iter(app.world())
        .map(|(player, settings, child)| (player.0.clone(), *settings, child.parent()))
        .collect();
    assert_eq!(skid.len(), 1, "one skid player");
    let (skid_handle, skid_settings, skid_parent) = &skid[0];
    assert_eq!(
        *skid_handle,
        *handles.audio("skid").expect("skid sample handle"),
        "skid uses the skid sample"
    );
    assert!(
        matches!(skid_settings.mode, PlaybackMode::Loop),
        "skid loops"
    );
    assert!(skid_settings.spatial, "skid is spatial");
    assert_eq!(*skid_parent, root, "skid is parented to the model root");

    let synth: Vec<(Handle<EngineSynth>, PlaybackSettings, Entity)> = app
        .world_mut()
        .query_filtered::<(&AudioPlayer<EngineSynth>, &PlaybackSettings, &ChildOf), With<SynthEngineSound>>()
        .iter(app.world())
        .map(|(player, settings, child)| (player.0.clone(), *settings, child.parent()))
        .collect();
    assert_eq!(synth.len(), 1, "one synth player");
    let (synth_handle, synth_settings, synth_parent) = &synth[0];
    let synth_resource = app.world().resource::<EngineSynthHandle>().clone();
    assert_eq!(
        *synth_handle, synth_resource.handle,
        "synth player plays the inserted synth handle"
    );
    assert!(
        matches!(synth_settings.mode, PlaybackMode::Loop),
        "synth loops"
    );
    assert!(synth_settings.spatial, "synth is spatial");
    assert_eq!(
        synth_settings.volume,
        Volume::Linear(0.0),
        "synth starts silent"
    );
    assert_eq!(*synth_parent, root, "synth is parented to the model root");
    assert!(
        app.world()
            .resource::<Assets<EngineSynth>>()
            .get(&synth_resource.handle)
            .is_some(),
        "synth asset was added to Assets<EngineSynth>"
    );

    // `sync_synth_params` forwards AudioState rpm/load into the shared atomic cell.
    {
        let mut state = app.world_mut().resource_mut::<AudioState>();
        state.synth_rpm = 3456.0;
        state.synth_load = 0.72;
    }
    app.update();
    let params = app.world().resource::<EngineSynthHandle>();
    assert!(
        (params.params.rpm() - 3456.0).abs() < TOL,
        "synth rpm forwarded: got {}",
        params.params.rpm()
    );
    assert!(
        (params.params.load() - 0.72).abs() < TOL,
        "synth load forwarded: got {}",
        params.params.load()
    );
    assert!(
        EngineSynthParams::default().rpm() > 0.0,
        "default params carry the idle rpm"
    );
}

#[test]
fn spawn_vehicle_audio_without_model_root_leaves_players_unparented() {
    let mut app = playback_app();
    let handles = sample_audio_handles(&mut app);
    let _ = spawn_vehicle_audio(app.world_mut(), &handles, None);

    let sample: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<SampleEngineSound>>()
        .iter(app.world())
        .collect();
    let skid: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<SkidSound>>()
        .iter(app.world())
        .collect();
    let synth: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<SynthEngineSound>>()
        .iter(app.world())
        .collect();
    assert_eq!(sample.len(), 1, "one sample engine player");
    assert_eq!(skid.len(), 1, "one skid player");
    assert_eq!(synth.len(), 1, "one synth player");
    for entity in sample.iter().chain(skid.iter()).chain(synth.iter()) {
        assert!(
            app.world().get::<ChildOf>(*entity).is_none(),
            "no model root leaves the player unparented"
        );
        assert_eq!(
            app.world()
                .get::<Transform>(*entity)
                .expect("player has a Transform")
                .translation,
            Vec3::ZERO,
            "unparented players sit at the world origin"
        );
    }
}

/// T5 mode branch: `ImpactSoundMode::Synth` spawns procedural `ImpactSynth` one-shots from the
/// seeded bank (and advances the variation cursor); `Sample` keeps the Godot `impact.ogg`
/// sample behavior unchanged.
#[test]
fn impact_sound_mode_selects_sample_or_synth_one_shots() {
    use starter_kit_racing::audio::impact::{
        ImpactSoundMode, ImpactSynth, ImpactSynthBank, spawn_impact_assets,
    };

    let tuning = Tuning::default();

    // Synth mode with the bank: one ImpactSynth entity per request, handles picked from the bank.
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    app.insert_resource(Assets::<ImpactSynth>::default());
    app.insert_resource(Assets::<AudioSource>::default());
    app.insert_resource(tuning);
    let handles = sample_audio_handles(&mut app);
    app.insert_resource(handles);
    app.insert_resource(ImpactSoundMode::Synth);
    let bank = spawn_impact_assets(app.world_mut(), &tuning);
    let expected_soft = bank.handles[0].clone();
    let expected_hard = bank.handles[4].clone();
    app.insert_resource(bank);

    let requests = vec![
        ImpactRequest {
            relative_speed: 1.0,
            volume_db: -12.5,
            point: Vec3::new(1.0, 2.0, 3.0),
        },
        ImpactRequest {
            relative_speed: 3.0,
            volume_db: -4.0,
            point: Vec3::new(4.0, 5.0, 6.0),
        },
    ];
    app.insert_resource(AudioState {
        impact_requests: requests.clone(),
        impact_request_count: requests.len(),
        ..default()
    });
    app.add_systems(Update, spawn_impact_sounds);
    app.finish();
    app.update();

    let spawned: Vec<(Handle<ImpactSynth>, PlaybackSettings, Vec3)> = app
        .world_mut()
        .query_filtered::<(&AudioPlayer<ImpactSynth>, &PlaybackSettings, &Transform), With<ImpactSound>>()
        .iter(app.world())
        .map(|(player, settings, transform)| (player.0.clone(), *settings, transform.translation))
        .collect();
    assert_eq!(
        spawned.len(),
        2,
        "one synth entity per pending impact request"
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<ImpactSound>>()
            .iter(app.world())
            .count(),
        2,
        "spawned impact entities carry the ImpactSound marker"
    );
    for (request, expected_handle) in requests.iter().zip([&expected_soft, &expected_hard]) {
        let (handle, settings, _) = spawned
            .iter()
            .find(|(_, _, translation)| *translation == request.point)
            .unwrap_or_else(|| panic!("synth impact at {:?} was spawned", request.point));
        assert_eq!(
            *handle, *expected_handle,
            "bank picks soft then hard variation"
        );
        assert!(
            matches!(settings.mode, PlaybackMode::Despawn),
            "synth impact one-shot despawns"
        );
        assert!(settings.spatial, "synth impact is spatial");
        assert_eq!(
            settings.volume,
            Volume::Decibels(request.volume_db),
            "synth impact uses the request dB volume"
        );
    }
    let bank_after = app.world().resource::<ImpactSynthBank>();
    assert_eq!(
        bank_after.next_variation, 2,
        "bank cursor advanced per pick"
    );
    let drained = app.world().resource::<AudioState>();
    assert!(drained.impact_requests.is_empty(), "requests drained");
    assert_eq!(drained.impact_request_count, 2, "counter is not reset");

    // Empty queue on the next update spawns no additional entity.
    app.update();
    let count = app
        .world_mut()
        .query_filtered::<Entity, With<ImpactSound>>()
        .iter(app.world())
        .count();
    assert_eq!(count, 2, "empty queue adds no synth impact entities");

    // Sample mode (default): the sample handle path stays unchanged and does not advance the bank.
    let mut sample_app = App::new();
    sample_app.add_plugins((MinimalPlugins, TransformPlugin));
    sample_app.insert_resource(Assets::<ImpactSynth>::default());
    sample_app.insert_resource(Assets::<AudioSource>::default());
    sample_app.insert_resource(tuning);
    let sample_handles = sample_audio_handles(&mut sample_app);
    let impact_handle = sample_handles
        .audio("impact")
        .expect("impact sample handle")
        .clone();
    sample_app.insert_resource(sample_handles);
    sample_app.insert_resource(ImpactSoundMode::Sample);
    let sample_bank = spawn_impact_assets(sample_app.world_mut(), &tuning);
    sample_app.insert_resource(sample_bank);
    sample_app.insert_resource(AudioState {
        impact_requests: requests.clone(),
        impact_request_count: requests.len(),
        ..default()
    });
    sample_app.add_systems(Update, spawn_impact_sounds);
    sample_app.finish();
    sample_app.update();

    let sample_spawned: Vec<(Handle<AudioSource>, PlaybackSettings, Vec3)> = sample_app
        .world_mut()
        .query_filtered::<(&AudioPlayer<AudioSource>, &PlaybackSettings, &Transform), With<ImpactSound>>()
        .iter(sample_app.world())
        .map(|(player, settings, transform)| (player.0.clone(), *settings, transform.translation))
        .collect();
    assert_eq!(
        sample_spawned.len(),
        2,
        "sample mode spawns one per request"
    );
    for request in &requests {
        let (handle, settings, _) = sample_spawned
            .iter()
            .find(|(_, _, translation)| *translation == request.point)
            .unwrap_or_else(|| panic!("sample impact at {:?} was spawned", request.point));
        assert_eq!(*handle, impact_handle, "sample mode uses impact.ogg handle");
        assert!(
            matches!(settings.mode, PlaybackMode::Despawn),
            "sample impact one-shot despawns"
        );
        assert!(settings.spatial, "sample impact is spatial");
        assert_eq!(
            settings.volume,
            Volume::Decibels(request.volume_db),
            "sample impact uses the request dB volume"
        );
    }
    assert_eq!(
        sample_app
            .world()
            .resource::<ImpactSynthBank>()
            .next_variation,
        0,
        "sample mode leaves the synth bank cursor untouched"
    );
    assert_eq!(
        sample_app
            .world_mut()
            .query_filtered::<Entity, With<ImpactSound>>()
            .iter(sample_app.world())
            .count(),
        2,
        "sample mode spawns no synth entities"
    );

    // Synth mode without a bank degrades gracefully: requests drain, nothing spawns.
    let mut no_bank_app = App::new();
    no_bank_app.add_plugins((MinimalPlugins, TransformPlugin));
    no_bank_app.insert_resource(tuning);
    no_bank_app.insert_resource(AssetHandles::default());
    no_bank_app.insert_resource(ImpactSoundMode::Synth);
    no_bank_app.insert_resource(AudioState {
        impact_requests: requests,
        ..default()
    });
    no_bank_app.add_systems(Update, spawn_impact_sounds);
    no_bank_app.finish();
    no_bank_app.update();
    assert_eq!(
        no_bank_app
            .world_mut()
            .query_filtered::<Entity, With<ImpactSound>>()
            .iter(no_bank_app.world())
            .count(),
        0,
        "synth mode without a bank spawns nothing"
    );
    assert!(
        no_bank_app
            .world()
            .resource::<AudioState>()
            .impact_requests
            .is_empty(),
        "synth mode without a bank still drains requests"
    );
}
