//! Camera tests (plan §4 R3, §5): pure follow/zoom/aim math against golden numbers from the Godot
//! source (`origin/kit-Racing-godot/scripts/view.gd`,
//! `origin/kit-Racing-godot/scenes/main.tscn` `View` + `Camera` nodes), plus direct follow-rig
//! stepping (no engine schedule).
//!
//! `view.gd` per fixed step (delta = 1/60):
//! - `self.position = self.position.lerp(target.get_vehicle_position(), delta * 4)`
//! - `camera.position.z = lerp(camera.position.z, remap(clamp(|linear_speed|, 0, 1), 0, 1, 10, 20), delta * 0.5)`

use starter_kit_racing::camera::{
    self, CameraRig, camera_3d, camera_transform, follow_position, speed_distance, view_basis,
    zoom_distance,
};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::math::{Quat, Transform, Vec3};
use starter_kit_racing::vehicle::{VehicleState, model_transform};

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
    let rig = CameraRig::new(&t);
    let camera = camera_3d(&rig, &t);
    assert_close(camera.fovy, 40.0_f32.to_radians(), "fov 40 degrees");
    assert_close(camera.z_near, 0.05, "near plane");
    assert_close(camera.z_far, 60.0, "far plane 60");
    assert_vec_close(
        camera.position,
        camera_transform(t.camera_view_start, t.camera_distance_start, &t).translation,
        "camera position from the rig",
    );
    // The camera looks along its -Z at the view origin (the vehicle).
    let look = (camera.target - camera.position).normalize();
    let to_view = (rig.view_position - camera.position).normalize();
    assert_vec_close(look, to_view, "camera aims at the followed point");
    assert_close(
        (camera.up - view_basis(&t) * Vec3::Y).length(),
        0.0,
        "camera up matches the view basis' Y",
    );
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

#[test]
fn follow_camera_lerps_to_the_vehicle_position_and_settles() {
    let tuning = Tuning::default();
    let mut rig = CameraRig::new(&tuning);

    // Godot's View starts at (3.5, 0, 5); the vehicle model at spawn is (3.5, -0.15, 5).
    let mut previous = Vec3::new(3.5, 0.0, 5.0);
    let target = Vec3::new(3.5, -0.15, 5.0);
    let mut last_remaining = f32::INFINITY;

    for frame in 0..120 {
        camera::follow(&mut rig, target, 0.0, DT, &tuning);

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
        camera::follow(&mut rig, target, 0.0, DT, &tuning);
    }
    let transform = camera::rig_transform(&rig, &tuning);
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
    let target = Vec3::new(3.5, -0.15, 5.0);
    for (speed, expected) in [(0.0_f32, 10.0_f32), (0.25, 12.5), (0.5, 15.0), (1.0, 20.0)] {
        let mut rig = CameraRig::new(&tuning);
        for frame in 0..2400 {
            camera::follow(&mut rig, target, speed, DT, &tuning);
            let transform = camera::rig_transform(&rig, &tuning);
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

    let tuning = Tuning::default();
    let mut rig = CameraRig::new(&tuning);
    let mut accumulator = 0.0_f32;
    let mut body_position = Vec3::new(3.5, 0.5, 5.0);
    let state = VehicleState {
        speed: SPEED,
        ..Default::default()
    };

    let mut samples: Vec<Vec3> = Vec::with_capacity(FRAMES);
    for _ in 0..FRAMES {
        accumulator += FRAME_DT;
        // The body moves once per fixed 60 Hz step (the staircase the camera sees).
        while accumulator >= DT {
            body_position.x += VELOCITY / 60.0;
            accumulator -= DT;
        }
        let body = Transform {
            translation: body_position,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let model = model_transform(body, &state, &tuning);
        camera::follow(&mut rig, model.translation, SPEED, FRAME_DT, &tuning);
        samples.push(camera::rig_transform(&rig, &tuning).translation);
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
    let transform = camera::rig_transform(&rig, &tuning);
    assert!(
        (10.0 - TOL..=20.0 + TOL).contains(&rig.distance),
        "distance {} outside 10..20",
        rig.distance
    );
    let lag = body_position.x - rig.view_position.x;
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
fn camera_3d_carries_the_godot_projection_and_placement() {
    let tuning = Tuning::default();
    let rig = CameraRig::new(&tuning);
    let camera = camera_3d(&rig, &tuning);
    assert_close(camera.fovy, 40.0_f32.to_radians(), "fov 40 degrees");
    assert_close(camera.z_far, 60.0, "far 60");
    assert_close(camera.z_near, 0.05, "near 0.05");
    assert_eq!(
        rig,
        CameraRig::new(&tuning),
        "rig at the Godot scene placement"
    );
    assert_vec_close(
        camera.position,
        camera_transform(
            tuning.camera_view_start,
            tuning.camera_distance_start,
            &tuning,
        )
        .translation,
        "initial camera world position",
    );
}
