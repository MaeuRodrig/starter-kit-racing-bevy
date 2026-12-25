//! App wiring only: plugins, resources, schedule ordering (plan §3.1).
//!
//! M0 boot scene: a 1280×720 window on a grey 60×60 ground plane with one sphere vehicle and
//! its ground ray. M1 adds the track: GLB cell visuals, static wall boxes per cell kind, the 3
//! static NPC trucks and the Godot vehicle spawn point.

use bevy::audio::{AddAudioSource, SpatialListener};
use bevy::prelude::*;
use bevy::window::WindowResolution;

use starter_kit_racing::audio::engine_synth::EngineSynth;
use starter_kit_racing::audio::impact::{ImpactSoundMode, ImpactSynth};
use starter_kit_racing::audio::{self, EngineSoundMode, VehicleAudioPlugin};
use starter_kit_racing::camera;
use starter_kit_racing::config::Tuning;
use starter_kit_racing::effects::{drift_marks, smoke};
use starter_kit_racing::game::lap_timer::{self, LapTimer};
use starter_kit_racing::input::{self, TouchStick};
use starter_kit_racing::physics::{self, PhysicsBackendPlugin, PhysicsStepSet};
use starter_kit_racing::scene_assets::AssetHandles;
use starter_kit_racing::track;
use starter_kit_racing::vehicle::respawn::{RespawnPoint, respawn_step};
use starter_kit_racing::vehicle::touch;
use starter_kit_racing::vehicle::variant::{self, VehicleVariant};
use starter_kit_racing::vehicle::{
    ControllerStyle, VehicleInput, arcade, controller, suspension, visuals,
};

const WINDOW_WIDTH: u32 = 1280;
const WINDOW_HEIGHT: u32 = 720;

/// 60×60 ground plane (half extents), top face at `GROUND_SURFACE_Y`.
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);
const GROUND_SURFACE_Y: f32 = 0.0;

fn main() {
    let tuning = Tuning::default();

    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Starter Kit Racing".into(),
                    resolution: WindowResolution::new(WINDOW_WIDTH, WINDOW_HEIGHT),
                    ..default()
                }),
                ..default()
            }),
            PhysicsBackendPlugin,
        ))
        .add_audio_source::<EngineSynth>()
        .add_audio_source::<ImpactSynth>()
        .add_plugins(VehicleAudioPlugin)
        .insert_resource(tuning)
        .insert_resource(Time::<Fixed>::from_hz(tuning.fixed_hz))
        .insert_resource(ControllerStyle::Arcade)
        .insert_resource(EngineSoundMode::Sample)
        .init_resource::<ImpactSoundMode>()
        .insert_resource(RespawnPoint(track::VEHICLE_SPAWN))
        .init_resource::<VehicleInput>()
        .init_resource::<TouchStick>()
        .insert_resource(LapTimer::new(
            track::cells::default_track(),
            "",
            lap_timer::default_storage_dir(),
        ))
        .add_systems(Startup, setup_scene)
        .add_systems(
            Update,
            (
                (
                    input::sample_keyboard,
                    input::sample_gamepad,
                    input::update_touch_stick,
                    touch::apply_touch_auto_gas,
                    visuals::place_vehicle_model,
                    visuals::sync_vehicle_model,
                    visuals::attach_vehicle_markers,
                    variant::motorcycle_lean,
                    visuals::tilt_body,
                    variant::fork_yaw,
                    visuals::spin_wheels,
                )
                    .chain(),
                camera::follow_vehicle.after(visuals::place_vehicle_model),
                smoke::update_smoke.after(visuals::spin_wheels),
                drift_marks::update_drift_marks.after(visuals::spin_wheels),
                audio::spawn_impact_sounds.after(audio::collect_impact_sounds),
                audio::sync_sample_engine_sink.after(audio::update_engine_audio),
                audio::sync_skid_sink.after(audio::update_engine_audio),
                audio::sync_synth_sink.after(audio::update_engine_audio),
                audio::sync_synth_params.after(audio::update_engine_audio),
                lap_timer::update_lap_timer.after(touch::apply_touch_auto_gas),
            ),
        )
        .add_systems(
            FixedUpdate,
            (
                controller::apply_style_switch.before(PhysicsStepSet::PreStep),
                arcade::drive
                    .in_set(PhysicsStepSet::PreStep)
                    .run_if(resource_equals(ControllerStyle::Arcade)),
                suspension::drive
                    .in_set(PhysicsStepSet::PreStep)
                    .run_if(resource_equals(ControllerStyle::Suspension)),
                respawn_step.after(PhysicsStepSet::PreStep),
            ),
        )
        .run();
}

/// Spawns camera, light, the grey ground plane and the vehicle body with its truck model.
fn setup_scene(world: &mut World) {
    let tuning = *world.resource::<Tuning>();
    physics::set_gravity(world, Vec3::new(0.0, -tuning.gravity, 0.0));

    // M4: the Godot `View` + `Camera` follow rig (view.gd), replacing the M0 static camera.
    // M7: the camera is also the spatial audio listener.
    let camera = camera::spawn_follow_camera(world, &tuning);
    world
        .entity_mut(camera)
        .insert((SpatialListener::default(), audio::AudioListener));
    world.spawn((
        DirectionalLight::default(),
        Transform::from_xyz(4.0, 8.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    let grey = Color::srgb(0.5, 0.5, 0.5);
    let ground_material = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: grey,
            perceptual_roughness: 0.9,
            ..default()
        });
    let ground_mesh = world.resource_mut::<Assets<Mesh>>().add(Cuboid::new(
        GROUND_HALF_EXTENTS.x * 2.0,
        GROUND_HALF_EXTENTS.y * 2.0,
        GROUND_HALF_EXTENTS.z * 2.0,
    ));

    let ground = physics::spawn_static_cuboid(
        world,
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    physics::set_body_position(
        world,
        ground,
        Vec3::new(0.0, GROUND_SURFACE_Y - GROUND_HALF_EXTENTS.y, 0.0),
    );
    world
        .entity_mut(ground)
        .insert((Mesh3d(ground_mesh), MeshMaterial3d(ground_material)));

    // M1: load the copied Godot assets and spawn the default 16-cell track, its static wall
    // boxes and the 3 static NPC trucks.
    let handles = AssetHandles::load(world.resource::<AssetServer>());
    world.insert_resource(handles.clone());
    track::spawn_track(world, &handles);

    // The style resource picks the body shape (arcade sphere, suspension chassis cuboid); the
    // runtime style switch rebuilds the body through the same helper. The truck visual is the
    // GLB model root, placed by `visuals` from the body pose.
    let style = *world.resource::<ControllerStyle>();
    controller::spawn_vehicle_body(world, style, track::VEHICLE_SPAWN);
    let model_root = variant::spawn_vehicle_model(world, &handles, VehicleVariant::Truck);
    let _ = audio::spawn_vehicle_audio(world, &handles, model_root);

    // M7 T5: render the procedural impact bank (2 hardness sets x seeded variations).
    let impact_bank = audio::impact::spawn_impact_assets(world, &tuning);
    world.insert_resource(impact_bank);

    // M6: the pooled smoke sprites share the smoke sprite texture loaded with the assets.
    smoke::spawn_smoke_pool(world, handles.smoke.clone());

    // M6: the persistent drift-marks ribbon (one mesh + material asset, ring-buffered segments).
    drift_marks::spawn_drift_marks(world);
}
