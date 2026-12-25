//! Camera tests (plan §5 M4, §6): pure follow/zoom/aim math against golden numbers derived from
//! the Godot source (`origin/kit-Racing-godot/scripts/view.gd`,
//! `origin/kit-Racing-godot/scenes/main.tscn` `View` + `Camera` nodes), plus the headless
//! follow-camera acceptance checks on the real schedules.
//!
//! `view.gd` per fixed step (delta = 1/60):
//! - `self.position = self.position.lerp(target.get_vehicle_position(), delta * 4)`
//! - `camera.position.z = lerp(camera.position.z, remap(clamp(|linear_speed|, 0, 1), 0, 1, 10, 20), delta * 0.5)`

use std::time::Duration;

use bevy::math::Vec3;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;

use starter_kit_racing::camera::{
    self, CameraRig, FollowCamera, camera_projection, camera_transform, follow_position,
    speed_distance, view_basis, zoom_distance,
};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::physics::VehicleVisualTransform;
use starter_kit_racing::vehicle::{Vehicle, VehicleBody, VehicleState, visuals};

const TOL: f32 = 1e-4;
const DT: f32 = 1.0 / 60.0;

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_vec_close(actual: Vec3, expected: Vec3, what: &str) {
    assert!(
        (actual - expected).length() < TOL,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn tuning_holds_the_view_gd_camera_numbers() {
    let t = Tuning::default();
    assert_close(t.camera_fov_deg, 40.0, "fov 40 (main.tscn Camera)");
    assert_close(t.camera_far, 60.0, "far 60 (main.tscn Camera)");
    assert_close(t.camera_near, 0.05, "near 0.05 (Godot Camera3D default)");
    assert_close(t.camera_yaw_deg, 45.0, "45 degree azimuth (View basis)");
    assert_close(
        t.camera_elevation_deg,
        35.0,
        "35 degree elevation (View basis)",
    );
    assert_eq!(
        t.camera_view_start,
        Vec3::new(3.5, 0.0, 5.0),
        "View origin in main.tscn"
    );
    assert_close(
        t.camera_distance_start,
        16.0,
        "Camera local z 16 in main.tscn",
    );
    assert_close(t.camera_follow_rate, 4.0, "view.gd delta * 4");
    assert_close(t.camera_zoom_rate, 0.5, "view.gd delta * 0.5");
    assert_close(t.camera_distance_near, 10.0, "remap near 10");
    assert_close(t.camera_distance_far, 20.0, "remap far 20");
}

#[test]
fn speed_distance_remaps_speed_to_10_20() {
    let t = Tuning::default();
    assert_close(speed_distance(0.0, &t), 10.0, "standstill");
    assert_close(speed_distance(0.5, &t), 15.0, "half speed");
    assert_close(speed_distance(1.0, &t), 20.0, "full speed");
    // `clamp(abs(speed), 0, 1)`: above the ceiling and reversing both stay in range.
    assert_close(speed_distance(2.5, &t), 20.0, "above ceiling clamps");
    assert_close(speed_distance(-0.5, &t), 15.0, "reverse uses |speed|");
}

#[test]
fn follow_position_lerps_the_view_toward_the_vehicle_at_delta_times_4() {
    let t = Tuning::default();
    // lerp(0, 10, 4/60) = 10 * 0.0666667
    assert_vec_close(
        follow_position(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), DT, &t),
        Vec3::new(0.6666667, 0.0, 0.0),
        "first fixed step",
    );
    // The View starts at (3.5, 0, 5) in main.tscn and the vehicle model at spawn sits at
    // (3.5, 0.5 - 0.65, 5) = (3.5, -0.15, 5).
    assert_vec_close(
        follow_position(Vec3::new(3.5, 0.0, 5.0), Vec3::new(3.5, -0.15, 5.0), DT, &t),
        Vec3::new(3.5, -0.01, 5.0),
        "spawn ease",
    );
    // Godot `Vector3.lerp` does not clamp t: t = delta * 4 = 2.0 extrapolates past the target.
    assert_vec_close(
        follow_position(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 0.5, &t),
        Vec3::new(20.0, 0.0, 0.0),
        "unclamped t extrapolates (Godot parity)",
    );
    // t = 1.0 lands exactly on the target (delta 0.25 * 4).
    assert_vec_close(
        follow_position(Vec3::ZERO, Vec3::new(10.0, 2.0, -4.0), 0.25, &t),
        Vec3::new(10.0, 2.0, -4.0),
        "t = 1 lands on the target",
    );
}

#[test]
fn zoom_distance_lerps_the_camera_z_at_delta_times_half() {
    let t = Tuning::default();
    // 16 + (10 - 16) * (0.5 / 60) = 16 - 0.05
    assert_close(
        zoom_distance(16.0, 10.0, DT, &t),
        15.95,
        "easing in toward standstill",
    );
    // 16 + (20 - 16) * (0.5 / 60) = 16 + 0.0333333
    assert_close(
        zoom_distance(16.0, 20.0, DT, &t),
        16.033333,
        "easing out toward full speed",
    );
    // Godot `lerp` does not clamp t: t = delta * 0.5 = 2.0 extrapolates.
    assert_close(
        zoom_distance(16.0, 10.0, 4.0, &t),
        4.0,
        "unclamped t extrapolates (Godot parity)",
    );
}

#[test]
// The golden values are the 6-decimal literals Godot prints in `main.tscn`; several of them are
// close to mathematical constants, which the lint would rewrite into non-golden numbers.
#[allow(clippy::approx_constant)]
fn view_basis_matches_the_godot_scene_transform() {
    let t = Tuning::default();
    let basis = view_basis(&t);
    // main.tscn View transform (Godot prints Transform3D as rows; the columns are the basis):
    // basis.x = (0.707107, 0, -0.707107), basis.y = (-0.40558, 0.819152, -0.40558),
    // basis.z = (0.579228, 0.573576, 0.579228) = 45 degree azimuth, 35 degree elevation.
    assert_vec_close(
        basis * Vec3::X,
        Vec3::new(0.707107, 0.0, -0.707107),
        "right axis",
    );
    assert_vec_close(
        basis * Vec3::Y,
        Vec3::new(-0.40558, 0.819152, -0.40558),
        "up axis",
    );
    assert_vec_close(
        basis * Vec3::Z,
        Vec3::new(0.579228, 0.573576, 0.579228),
        "back axis",
    );
    // The JS reference offset ((9.27, 9.18, 9.27) in `js/Camera.js`, printed to 2 decimals) is the
    // same direction at distance 16: 16 * (0.579228, 0.573576, 0.579228) = (9.267648, 9.177223, ...).
    let offset = basis * Vec3::Z * 16.0;
    for (actual, expected, what) in [
        (offset.x, 9.27, "JS offset x"),
        (offset.y, 9.18, "JS offset y"),
        (offset.z, 9.27, "JS offset z"),
    ] {
        assert!(
            (actual - expected).abs() < 0.005,
            "{what}: JS prints {expected} to 2 decimals, got {actual}"
        );
    }
}

#[test]
fn camera_transform_places_the_camera_at_the_godot_scene_placement() {
    let t = Tuning::default();
    let view = Vec3::new(3.5, 0.0, 5.0);
    let transform = camera_transform(view, 16.0, &t);
    // (3.5, 0, 5) + 16 * (0.579228, 0.573576, 0.579228)
    assert_vec_close(
        transform.translation,
        Vec3::new(12.767648, 9.177223, 14.267648),
        "camera world position",
    );
    assert_close(
        (transform.translation - view).length(),
        16.0,
        "distance to the view origin",
    );
    // The camera looks along its -Z at the view origin (the vehicle).
    let look = transform.rotation * Vec3::NEG_Z;
    let to_view = (view - transform.translation).normalize();
    assert_vec_close(look, to_view, "camera aims at the followed point");
    // The 10..20 zoom range keeps the camera inside the far plane (60) for every speed.
    let near_speed = camera_transform(view, 10.0, &t).translation;
    let far_speed = camera_transform(view, 20.0, &t).translation;
    assert_close((near_speed - view).length(), 10.0, "distance 10");
    assert_close((far_speed - view).length(), 20.0, "distance 20");
}

#[test]
fn camera_projection_uses_fov_40_and_far_60() {
    let t = Tuning::default();
    let Projection::Perspective(p) = camera_projection(&t) else {
        panic!("the follow camera uses a perspective projection");
    };
    assert_close(p.fov, 40.0_f32.to_radians(), "fov 40 degrees");
    assert_close(p.near, 0.05, "near plane");
    assert_close(p.far, 60.0, "far plane 60");
}

#[test]
fn camera_rig_starts_at_the_godot_view_placement() {
    let t = Tuning::default();
    let rig = CameraRig::new(&t);
    assert_vec_close(rig.view_position, Vec3::new(3.5, 0.0, 5.0), "View origin");
    assert_close(rig.distance, 16.0, "Camera local z");
    let transform: Transform = camera::rig_transform(&rig, &t);
    assert_vec_close(
        transform.translation,
        Vec3::new(12.767648, 9.177223, 14.267648),
        "initial camera transform",
    );
}

/// Headless app with `visuals::place_vehicle_model` and `camera::follow_vehicle` in `Update`
/// (the real schedule wiring from `src/main.rs`) and a 60 Hz fixed step.
fn camera_app(frame_delta_secs: f32) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    app.insert_resource(Tuning::default());
    app.insert_resource(Time::<Fixed>::from_hz(60.0));
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        frame_delta_secs as f64,
    )));
    app.add_systems(
        Update,
        (
            visuals::place_vehicle_model,
            camera::follow_vehicle.after(visuals::place_vehicle_model),
        ),
    );
    app.finish();
    app.update();
    app
}

fn spawn_vehicle(app: &mut App, position: Vec3, speed: f32) -> Entity {
    app.world_mut()
        .spawn((
            Vehicle,
            VehicleBody,
            Transform::from_translation(position),
            GlobalTransform::from_translation(position),
            VehicleState { speed, ..default() },
            VehicleVisualTransform::default(),
        ))
        .id()
}

#[test]
fn follow_camera_lerps_to_the_vehicle_position_and_settles() {
    let mut app = camera_app(DT);
    spawn_vehicle(&mut app, Vec3::new(3.5, 0.5, 5.0), 0.0);
    let camera = camera::spawn_follow_camera(app.world_mut(), &Tuning::default());

    // Godot's View starts at (3.5, 0, 5); the vehicle model at spawn is (3.5, -0.15, 5).
    let mut previous = Vec3::new(3.5, 0.0, 5.0);
    let target = Vec3::new(3.5, -0.15, 5.0);
    let mut last_remaining = f32::INFINITY;

    for frame in 0..120 {
        app.update();
        let world = app.world_mut();
        let rig = *world.entity(camera).get::<CameraRig>().expect("camera rig");

        // Each frame moves the View toward the vehicle model position and never reverses.
        let step = rig.view_position - previous;
        assert!(
            step.dot(target - previous) >= 0.0,
            "frame {frame}: the view moved away from the vehicle ({step:?})"
        );
        let remaining = (target - rig.view_position).length();
        assert!(
            remaining <= last_remaining + TOL,
            "frame {frame}: distance to the vehicle grew ({last_remaining} -> {remaining})"
        );
        last_remaining = remaining;
        previous = rig.view_position;
    }

    // 4/60 per frame over 120 frames: the 0.15 m spawn gap has vanished.
    assert!(
        last_remaining < 1e-3,
        "the view settles on the vehicle model position, remaining {last_remaining}"
    );

    // The distance eases from 16 toward the standstill target 10 at 0.5/60 per frame.
    // 6 * (1 - 0.5/60)^2400 leaves a sub-1e-6 residual; 2280 more frames after the 120 above.
    for _ in 0..2280 {
        app.update();
    }
    let world = app.world_mut();
    let rig = *world.entity(camera).get::<CameraRig>().expect("camera rig");
    let transform = *world
        .entity(camera)
        .get::<Transform>()
        .expect("camera transform");
    assert_close(rig.distance, 10.0, "settled standstill distance");
    assert_close(
        (transform.translation - rig.view_position).length(),
        rig.distance,
        "camera arm length",
    );
    // The camera still aims at the followed point (the vehicle model position).
    let look = transform.rotation * Vec3::NEG_Z;
    let to_view = (rig.view_position - transform.translation).normalize();
    assert_vec_close(look, to_view, "camera aims at the view origin");
}

#[test]
fn camera_distance_remaps_speed_to_10_20() {
    let tuning = Tuning::default();
    for (speed, expected) in [(0.0_f32, 10.0_f32), (0.25, 12.5), (0.5, 15.0), (1.0, 20.0)] {
        let mut app = camera_app(DT);
        spawn_vehicle(&mut app, Vec3::new(3.5, 0.5, 5.0), speed);
        let camera = camera::spawn_follow_camera(app.world_mut(), &tuning);

        for frame in 0..2400 {
            app.update();
            let world = app.world_mut();
            let rig = *world.entity(camera).get::<CameraRig>().expect("camera rig");
            let transform = *world
                .entity(camera)
                .get::<Transform>()
                .expect("camera transform");
            assert!(
                (10.0 - TOL..=20.0 + TOL).contains(&rig.distance),
                "speed {speed} frame {frame}: distance {} outside 10..20",
                rig.distance
            );
            // The camera rides a rigid arm: world distance to the view origin equals `distance`.
            assert_close(
                (transform.translation - rig.view_position).length(),
                rig.distance,
                "camera arm length",
            );
        }
        let world = app.world_mut();
        let rig = *world.entity(camera).get::<CameraRig>().expect("camera rig");
        // The f32 lerp stalls once `gap * rate` drops below half an ulp (at 20.0 the ulp is
        // 1.9e-6, so the fixed point sits up to 0.23 mm short of the target): 0.5 mm tolerance.
        assert!(
            (rig.distance - expected).abs() < 5e-4,
            "settled distance at speed {speed}: expected {expected}, got {}",
            rig.distance
        );
    }
}

#[test]
fn camera_does_not_jitter_at_144hz_updates_with_a_fixed_60hz_step() {
    // Plan §7: "Fixed timestep + visual stutter at high refresh — test at 144 Hz".
    const FRAME_DT: f32 = 1.0 / 144.0;
    const VELOCITY: f32 = 10.0; // m/s along +X, constant
    const SPEED: f32 = 0.5;
    const FRAMES: usize = 144 * 30;

    let mut app = camera_app(FRAME_DT);
    spawn_vehicle(&mut app, Vec3::new(3.5, 0.5, 5.0), SPEED);
    let camera = camera::spawn_follow_camera(app.world_mut(), &Tuning::default());
    // The body moves once per fixed step (the 60 Hz staircase the camera sees).
    app.add_systems(
        FixedUpdate,
        move |mut bodies: Query<&mut Transform, With<VehicleBody>>| {
            for mut transform in &mut bodies {
                transform.translation.x += VELOCITY / 60.0;
            }
        },
    );

    let mut samples: Vec<Vec3> = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        app.update();
        let world = app.world_mut();
        let transform = *world
            .entity(camera)
            .get::<Transform>()
            .expect("camera transform");
        samples.push(transform.translation);
    }

    // Steady state: the last 2 seconds (the distance finished easing to 15 m).
    let window = &samples[samples.len() - 2 * 144..];
    let mut steps = Vec::with_capacity(window.len() - 1);
    for pair in window.windows(2) {
        let step = pair[1] - pair[0];
        steps.push(step);
    }

    // Every frame advances the camera toward the vehicle: no reversal, no stalled frame.
    for (index, step) in steps.iter().enumerate() {
        assert!(
            step.x > 0.0,
            "frame {index}: the camera stalled or reversed (step {step:?})"
        );
    }
    // Smooth follow: frame-to-frame displacement stays in a narrow band instead of the 60 Hz
    // sawtooth (zero-movement frames alternating with jumps) a raw follow would produce.
    let smallest = steps.iter().map(|s| s.x).fold(f32::INFINITY, f32::min);
    let largest = steps.iter().map(|s| s.x).fold(0.0_f32, f32::max);
    assert!(
        largest / smallest < 1.5,
        "per-frame camera displacement sawtooths: min {smallest}, max {largest}"
    );
    // No vertical or lateral bob: the camera only travels along the vehicle's path.
    for (index, step) in steps.iter().enumerate() {
        assert!(
            step.y.abs() < 1e-4 && step.z.abs() < 1e-4,
            "frame {index}: the camera bobbed off the horizontal path (step {step:?})"
        );
    }
    // The lag behind the vehicle is bounded (the lerp keeps up with the 10 m/s body) and the
    // camera stays in the 10..20 m distance band.
    let world = app.world_mut();
    let rig = *world.entity(camera).get::<CameraRig>().expect("camera rig");
    let transform = *world
        .entity(camera)
        .get::<Transform>()
        .expect("camera transform");
    assert!(
        (10.0 - TOL..=20.0 + TOL).contains(&rig.distance),
        "distance {} outside 10..20",
        rig.distance
    );
    let vehicle_x = world
        .query_filtered::<&Transform, With<VehicleBody>>()
        .single(world)
        .expect("one vehicle body")
        .translation
        .x;
    let lag = vehicle_x - rig.view_position.x;
    assert!(
        lag > 0.0 && lag < 5.0,
        "the view trails the body by a bounded lag, got {lag}"
    );
    assert_close(
        (transform.translation - rig.view_position).length(),
        rig.distance,
        "camera arm length",
    );
}

#[test]
fn spawned_follow_camera_carries_the_godot_projection_and_placement() {
    let mut app = camera_app(DT);
    let tuning = Tuning::default();
    let camera = camera::spawn_follow_camera(app.world_mut(), &tuning);
    let world = app.world_mut();

    let entity = world.entity(camera);
    assert!(
        entity.contains::<FollowCamera>(),
        "the follow camera carries the FollowCamera marker"
    );
    assert!(
        entity.contains::<Camera3d>(),
        "the follow camera carries Camera3d"
    );
    let Projection::Perspective(p) = entity.get::<Projection>().expect("projection") else {
        panic!("the follow camera uses a perspective projection");
    };
    assert_close(p.fov, 40.0_f32.to_radians(), "fov 40 degrees");
    assert_close(p.far, 60.0, "far 60");
    assert_close(p.near, 0.05, "near 0.05");
    let rig = *entity.get::<CameraRig>().expect("camera rig");
    assert_eq!(
        rig,
        CameraRig::new(&tuning),
        "rig at the Godot scene placement"
    );
    let transform = *entity.get::<Transform>().expect("camera transform");
    assert_vec_close(
        transform.translation,
        camera_transform(
            tuning.camera_view_start,
            tuning.camera_distance_start,
            &tuning,
        )
        .translation,
        "initial camera world position",
    );
}
