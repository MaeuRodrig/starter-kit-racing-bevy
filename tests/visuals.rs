//! Headless logic-level visual and effects tests for R6 (plan §4 R6, §5): vehicle body tilt,
//! wheel spin/yaw via retained GLB node names, motorcycle variant (fork/lean, single trail),
//! pooled smoke quads (`Particles.js` parity) and the drift-marks ribbon (`DriftMarks.js`
//! parity). Direct calls into the pure modules; no assets loaded, no GPU context, no physics
//! backend.

use starter_kit_racing::config::Tuning;
use starter_kit_racing::effects::FxRng;
use starter_kit_racing::effects::drift_marks::{self, MarkSegment};
use starter_kit_racing::effects::smoke::{self, SmokeParticle, SmokePool};
use starter_kit_racing::gfx::assets::{VEHICLE_ROOT_SCALE, root_scale_for};
use starter_kit_racing::math::{Quat, Vec2, Vec3};
use starter_kit_racing::vehicle::variant::{Fork, MotorcycleLean, VehicleVariant};
use starter_kit_racing::vehicle::visuals::{self, VehicleVisual};
use starter_kit_racing::vehicle::{
    BodyTilt, ControllerStyle, VehicleInput, VehicleState, Wheel, WheelSpin, model_basis,
    model_offset_y_for, model_transform, model_transform_for,
};

const DT: f32 = 1.0 / 60.0;
const TOL: f32 = 1e-4;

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

fn assert_quat_close(
    actual: starter_kit_racing::math::Quat,
    expected: starter_kit_racing::math::Quat,
    what: &str,
) {
    let dot = actual.dot(expected).abs();
    assert!(
        (dot - 1.0).abs() < TOL,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

fn visual_for(variant: VehicleVariant, names: &[&str], tuning: &Tuning) -> VehicleVisual {
    let mut visual = VehicleVisual::new(variant);
    visual.attach_markers(names, tuning);
    visual
}

fn wheel_node<'a>(visual: &'a VehicleVisual, name: &str) -> &'a visuals::WheelVisual {
    visual
        .wheels
        .iter()
        .find(|wheel| wheel.node == name)
        .unwrap_or_else(|| panic!("wheel node {name} exists"))
}

fn rear_wheels(tuning: &Tuning) -> Vec<Vec3> {
    vec![
        tuning.wheel_mount_back,
        Vec3::new(
            -tuning.wheel_mount_back.x,
            tuning.wheel_mount_back.y,
            tuning.wheel_mount_back.z,
        ),
    ]
}

fn wheel_pos(name: &str, position: Vec3) -> (String, Vec3) {
    (name.to_owned(), position)
}

fn ground_point(world: Vec3, tuning: &Tuning) -> Vec3 {
    Vec3::new(world.x, drift_marks::ground_mark_y(0.0, tuning), world.z)
}

fn nearest_rear_wheel_distance(position: Vec3, rear: [Vec3; 2]) -> (usize, f32) {
    let dl = Vec2::new(position.x - rear[0].x, position.z - rear[0].z).length();
    let dr = Vec2::new(position.x - rear[1].x, position.z - rear[1].z).length();
    if dl <= dr { (0, dl) } else { (1, dr) }
}

// --- vehicle visual formulas and variant behavior -------------------------------------------------

#[test]
fn wheel_from_name_maps_the_glb_wheel_nodes_to_mounts_and_flags() {
    let t = Tuning::default();
    assert_close(t.wheel_radius, 0.15, "wheel radius golden");

    let front_left = visuals::wheel_from_name("wheel-front-left", &t).expect("front-left node");
    assert_eq!(
        front_left,
        Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        }
    );
    assert_close(front_left.mount.x, 0.275, "front-left mount x");
    assert_close(front_left.mount.y, 0.15, "front-left mount y");
    assert_close(front_left.mount.z, 0.4285, "front-left mount z");

    let front_right = visuals::wheel_from_name("wheel-front-right", &t).expect("front-right node");
    assert!(front_right.front, "front-right is a front wheel");
    assert!(!front_right.left, "front-right is not left");
    assert_eq!(front_right.radius, t.wheel_radius, "right radius");
    assert_close(
        front_right.mount.x,
        -t.wheel_mount_front.x,
        "right x mirror",
    );
    assert_close(front_right.mount.y, t.wheel_mount_front.y, "right y kept");
    assert_close(front_right.mount.z, t.wheel_mount_front.z, "right z kept");

    let back_left = visuals::wheel_from_name("wheel-back-left", &t).expect("back-left node");
    assert!(!back_left.front, "back-left is not front");
    assert!(back_left.left, "back-left is left");
    assert_eq!(back_left.mount, t.wheel_mount_back, "back-left mount");
    assert_close(back_left.mount.z, -0.3285, "back-left mount z");

    let back_right = visuals::wheel_from_name("wheel-back-right", &t).expect("back-right node");
    assert!(!back_right.front, "back-right is not front");
    assert!(!back_right.left, "back-right is not left");
    assert_close(
        back_right.mount.x,
        -t.wheel_mount_back.x,
        "back-right x mirror",
    );
    assert_close(
        back_right.mount.y,
        t.wheel_mount_back.y,
        "back-right y kept",
    );
    assert_close(
        back_right.mount.z,
        t.wheel_mount_back.z,
        "back-right z kept",
    );

    assert!(visuals::wheel_from_name("body", &t).is_none());
    assert!(visuals::wheel_from_name("underside", &t).is_none());
    assert!(visuals::wheel_from_name("wheel-middle", &t).is_none());
}

#[test]
fn drift_intensity_and_the_smoke_threshold_follow_vehicle_gd() {
    let t = Tuning::default();
    assert_close(t.drift_threshold, 0.25, "Godot drift threshold");
    assert_close(t.drift_lean_weight, 2.0, "Godot lean weight");

    let state = VehicleState {
        speed: 0.6,
        acceleration: 0.3,
        ..VehicleState::default()
    };
    let intensity = visuals::drift_intensity(&state, 0.1, &t);
    assert_close(intensity, 0.5, "drift intensity");
    assert!(
        visuals::should_emit_smoke(intensity, &t),
        "0.5 is above 0.25"
    );

    let level = VehicleState {
        speed: 0.4,
        acceleration: 0.4,
        ..VehicleState::default()
    };
    assert_close(visuals::drift_intensity(&level, -0.2, &t), 0.4, "abs lean");

    let boundary = VehicleState {
        speed: 0.5,
        acceleration: 0.25,
        ..VehicleState::default()
    };
    let at_threshold = visuals::drift_intensity(&boundary, 0.0, &t);
    assert_close(at_threshold, 0.25, "exact threshold intensity");
    assert!(
        !visuals::should_emit_smoke(at_threshold, &t),
        "strictly above 0.25"
    );
    assert!(
        visuals::should_emit_smoke(at_threshold + 0.001, &t),
        "above 0.25 emits"
    );
}

#[test]
fn body_lean_pitch_and_rest_follow_vehicle_gd() {
    let t = Tuning::default();
    assert_close(t.body_lean_gain, 0.2, "Godot 1/5");
    assert_close(t.body_lean_rate, 5.0, "Godot lean rate delta*5");
    assert_close(t.body_pitch_divisor, 6.0, "Godot pitch divisor 6");
    assert_close(t.body_pitch_rate, 10.0, "Godot pitch rate delta*10");

    let lean_target = visuals::body_lean_target(1.0, 0.5, &t);
    assert_close(lean_target, -0.1, "lean target");
    assert_close(
        visuals::body_lean_step(0.0, lean_target, DT, &t),
        -0.1 / 12.0,
        "lean step",
    );

    let pitch_target = visuals::body_pitch_target(0.6, 0.3, &t);
    assert_close(pitch_target, -0.05, "pitch target");
    assert_close(
        visuals::body_pitch_step(0.0, pitch_target, DT, &t),
        -0.05 / 6.0,
        "pitch step",
    );

    assert_eq!(t.body_rest_offset, Vec3::new(0.0, 0.2, 0.0));
    let rest = visuals::body_rest_step(Vec3::new(0.0, 0.4, 0.0), DT, &t);
    assert_close(rest.y, 0.4 - 0.2 / 12.0, "body rest lerp");
}

#[test]
fn wheel_spin_and_front_yaw_follow_vehicle_gd() {
    let t = Tuning::default();
    assert_close(t.wheel_yaw_divisor, 1.5, "Godot -input.x/1.5");
    assert_close(t.wheel_yaw_rate, 10.0, "Godot yaw rate delta*10");

    assert_close(
        visuals::wheel_spin_step(1.0, 0.5, &t),
        1.5,
        "wheel spin accumulates",
    );
    assert_close(
        visuals::wheel_spin_step(0.0, 0.25, &t),
        0.25,
        "wheel spin from rest",
    );

    let target = visuals::wheel_yaw_target(1.0, &t);
    assert_close(target, -1.0 / 1.5, "front yaw target");
    assert_close(
        visuals::wheel_yaw_step(0.0, target, DT, &t),
        (-1.0 / 1.5) / 6.0,
        "front yaw step",
    );
}

#[test]
fn per_style_model_offset_keeps_arcade_parity_and_seats_the_suspension_chassis() {
    let t = Tuning::default();
    assert_close(
        model_offset_y_for(ControllerStyle::Arcade, &t),
        0.65,
        "arcade Godot offset",
    );
    assert_close(t.suspension_model_offset_y, 0.3954, "suspension offset");
    assert_close(
        model_offset_y_for(ControllerStyle::Suspension, &t),
        t.suspension_model_offset_y,
        "suspension picks its own offset",
    );
}

#[test]
fn motorcycle_lean_and_fork_yaw_follow_vehicle_motorcycle_gd() {
    let t = Tuning::default();
    assert_close(t.motorcycle_lean_gain, 1.0, "Godot input.x*linear_speed");
    assert_close(
        t.motorcycle_lean_rate,
        3.0,
        "Godot motorcycle lean rate delta*3",
    );
    assert_close(t.motorcycle_fork_yaw_divisor, 1.5, "Godot -input.x/1.5");
    assert_close(
        t.motorcycle_fork_yaw_rate,
        5.0,
        "Godot fork yaw rate delta*5",
    );

    let lean_target = visuals::motorcycle_lean_target(1.0, 0.5, &t);
    assert_close(lean_target, 0.5, "motorcycle lean target");
    assert_close(
        visuals::motorcycle_lean_step(0.0, lean_target, DT, &t),
        0.5 * 3.0 / 60.0,
        "motorcycle lean step",
    );

    let fork_target = visuals::fork_yaw_target(1.0, &t);
    assert_close(fork_target, -1.0 / 1.5, "fork yaw target");
    assert_close(
        visuals::fork_yaw_step(0.0, fork_target, DT, &t),
        (-1.0 / 1.5) * (5.0 / 60.0),
        "fork yaw step",
    );
}

#[test]
fn smoke_particles_follow_the_js_pool_curves_and_deterministic_jitter() {
    let t = Tuning::default();
    assert_eq!(t.smoke_pool_size, 1280, "JS POOL_SIZE");
    assert_eq!(t.smoke_particles_per_emit, 3, "JS PARTICLES_PER_EMIT");
    assert_close(t.smoke_emit_jitter, 0.15, "JS EMIT_JITTER");
    assert_close(t.smoke_base_size, 1.0, "JS BASE_SIZE");
    assert_close(t.smoke_max_life, 2.5, "JS MAX_LIFE");
    assert_close(t.smoke_opacity_max, 0.25, "JS opacity (1-t)*0.25");
    assert_close(t.smoke_size_start, 0.5, "JS size 0.5 + t*2.5");
    assert_close(t.smoke_size_growth, 2.5, "JS size growth");
    assert_close(t.smoke_velocity_y_min, 0.5, "JS velocity y floor");
    assert_close(t.smoke_velocity_y_range, 0.5, "JS velocity y range");
    assert_close(t.smoke_velocity_xz_spread, 0.2, "JS velocity xz spread");
    assert_close(t.smoke_road_y_offset, 0.05, "JS roadY + 0.05");
    assert_close(t.smoke_damping_rate, 1.0, "JS damping = 1 - dt");
    assert_close(t.smoke_color.x, 94.0 / 255.0, "smoke color r");
    assert_close(t.smoke_color.y, 95.0 / 255.0, "smoke color g");
    assert_close(t.smoke_color.z, 107.0 / 255.0, "smoke color b");

    assert_close(smoke::smoke_t(1.25, &t), 0.5, "elapsed t at half life");
    assert_close(smoke::smoke_opacity(0.25, &t), 0.1875, "opacity at t=0.25");
    assert_close(smoke::smoke_opacity(1.0, &t), 0.0, "opacity at end of life");
    assert_close(smoke::smoke_size(0.8, 0.5, &t), 1.4, "size at t=0.5");
    assert_close(
        smoke::smoke_damping(DT, &t),
        1.0 - DT,
        "velocity damping per step",
    );

    let mut a = FxRng::new(7);
    let mut b = FxRng::new(7);
    for _ in 0..8 {
        let first = smoke::smoke_emit_sample(&mut a, &t);
        let second = smoke::smoke_emit_sample(&mut b, &t);
        assert_eq!(first, second, "same seed produces the same sample");
        assert!(
            first.position_jitter.x.abs() <= t.smoke_emit_jitter * 0.5,
            "x jitter"
        );
        assert!(
            first.position_jitter.z.abs() <= t.smoke_emit_jitter * 0.5,
            "z jitter"
        );
        assert!(
            (0.0..=t.smoke_emit_jitter).contains(&first.position_jitter.y),
            "y jitter"
        );
        assert!(
            (0.5..=1.0).contains(&first.initial_size),
            "initial size range"
        );
        assert!(first.velocity.x.abs() <= 0.1, "velocity x range");
        assert!(first.velocity.z.abs() <= 0.1, "velocity z range");
        assert!((0.5..=1.0).contains(&first.velocity.y), "velocity y range");
    }
    let mut c = FxRng::new(8);
    let mut a = FxRng::new(7);
    assert_ne!(
        smoke::smoke_emit_sample(&mut a, &t),
        smoke::smoke_emit_sample(&mut c, &t)
    );
}

#[test]
fn drift_marks_gate_alpha_and_ribbon_geometry_follow_driftmarks_js() {
    let t = Tuning::default();
    assert_eq!(t.drift_mark_max_segments, 4096, "JS MAX_SEGMENTS");
    assert_close(t.drift_mark_width, 0.08, "JS WIDTH");
    assert_close(t.drift_mark_y_offset, 0.05, "JS Y_OFFSET");
    assert_close(
        t.drift_mark_min_segment_length,
        0.02,
        "JS MIN_SEGMENT_LENGTH",
    );
    assert_close(t.drift_mark_threshold, 0.5, "JS INTENSITY_MIN");
    assert_close(t.drift_mark_intensity_max, 2.0, "JS INTENSITY_MAX");
    assert_close(t.drift_mark_emit_speed_min, 0.15, "JS |linearSpeed| > 0.15");
    assert_close(t.drift_mark_opacity, 0.5, "JS opacity 0.5");
    assert_close(t.drift_mark_color.x, 17.0 / 255.0, "mark color r");
    assert_close(t.drift_mark_color.y, 17.0 / 255.0, "mark color g");
    assert_close(t.drift_mark_color.z, 17.0 / 255.0, "mark color b");

    assert!(
        drift_marks::should_emit_marks(0.6, 0.2, &t),
        "above both gates"
    );
    assert!(drift_marks::should_emit_marks(0.8, -0.2, &t), "abs speed");
    assert!(
        !drift_marks::should_emit_marks(0.5, 0.2, &t),
        "intensity must exceed 0.5"
    );
    assert!(
        !drift_marks::should_emit_marks(0.8, 0.15, &t),
        "speed must exceed 0.15"
    );

    assert_close(drift_marks::mark_alpha(0.5, &t), 0.0, "alpha at min");
    assert_close(
        drift_marks::mark_alpha(1.25, &t),
        0.5,
        "alpha at mid intensity",
    );
    assert_close(drift_marks::mark_alpha(2.0, &t), 1.0, "alpha at max");
    assert_close(
        drift_marks::mark_alpha(3.0, &t),
        1.0,
        "alpha clamps above max",
    );
    assert_close(
        drift_marks::mark_alpha(0.2, &t),
        0.0,
        "alpha clamps below min",
    );

    assert_close(
        drift_marks::ground_mark_y(0.0, &t),
        0.05,
        "mark height above ground",
    );

    let prev = Vec3::new(0.0, 0.05, 0.0);
    let current = Vec3::new(1.0, 0.05, 0.0);
    let segment = drift_marks::ribbon_segment(prev, current, 1.25, &t).expect("1 m segment");
    let p_left = Vec3::new(0.0, 0.05, -0.08);
    let p_right = Vec3::new(0.0, 0.05, 0.08);
    let c_left = Vec3::new(1.0, 0.05, -0.08);
    let c_right = Vec3::new(1.0, 0.05, 0.08);
    for (i, vertex) in segment.vertices.iter().enumerate() {
        let expected = match i {
            0 => p_left,
            1 => p_right,
            2 => c_right,
            3 => p_left,
            4 => c_right,
            5 => c_left,
            other => panic!("unexpected vertex index {other}"),
        };
        assert_close(vertex.x, expected.x, "ribbon vertex x");
        assert_close(vertex.y, expected.y, "ribbon vertex y");
        assert_close(vertex.z, expected.z, "ribbon vertex z");
        assert_close(segment.alpha[i], 0.5, "ribbon vertex alpha");
    }

    let short = Vec3::new(0.0, 0.05, 0.01);
    assert!(
        drift_marks::ribbon_segment(prev, short, 1.0, &t).is_none(),
        "skip short segment"
    );
    let exact = Vec3::new(0.02, 0.05, 0.0);
    assert!(
        drift_marks::ribbon_segment(prev, exact, 1.0, &t).is_some(),
        "0.02 m kept"
    );
    assert!(
        drift_marks::ribbon_segment(prev, prev, 1.0, &t).is_none(),
        "degenerate skipped"
    );

    assert_eq!(drift_marks::next_ring_index(0, &t), 1);
    assert_eq!(drift_marks::next_ring_index(4095, &t), 0);
}

#[test]
fn attach_markers_marks_glb_nodes_and_is_idempotent() {
    let t = Tuning::default();
    let names = [
        "Container",
        "Model",
        "body",
        "wheel-front-left",
        "wheel-front-right",
        "wheel-back-left",
        "wheel-back-right",
        "underside",
    ];
    let mut visual = visual_for(VehicleVariant::Truck, &names, &t);

    let body = visual.body.as_ref().expect("body node is marked");
    assert_eq!(body.tilt, BodyTilt::default(), "body tilt starts default");
    assert!(!body.motorcycle, "truck body is not motorcycle-gated");

    for name in [
        "wheel-front-left",
        "wheel-front-right",
        "wheel-back-left",
        "wheel-back-right",
    ] {
        let wheel = wheel_node(&visual, name);
        assert_eq!(
            wheel.wheel,
            visuals::wheel_from_name(name, &t).expect("known wheel node"),
            "{name} Wheel mount/radius/flags"
        );
        assert_eq!(
            wheel.spin,
            WheelSpin::default(),
            "{name} spin starts default"
        );
    }
    assert!(visual.wheels.iter().all(|wheel| wheel.node != "underside"));
    assert!(visual.fork.is_none(), "truck has no fork node");
    assert!(
        visual.motorcycle_lean.is_none(),
        "truck has no motorcycle lean"
    );

    // Idempotence: re-attaching keeps existing stored state.
    if let Some(body) = visual.body.as_mut() {
        body.tilt = BodyTilt {
            lean: 0.25,
            pitch: -0.5,
        };
    }
    if let Some(wheel) = visual
        .wheels
        .iter_mut()
        .find(|w| w.node == "wheel-front-left")
    {
        wheel.spin = WheelSpin {
            angle: 1.25,
            yaw: 0.3,
        };
    }
    visual.attach_markers(&names, &t);
    assert_eq!(
        visual.body.as_ref().unwrap().tilt,
        BodyTilt {
            lean: 0.25,
            pitch: -0.5
        },
        "existing BodyTilt is not reset"
    );
    assert_eq!(
        wheel_node(&visual, "wheel-front-left").spin,
        WheelSpin {
            angle: 1.25,
            yaw: 0.3
        },
        "existing WheelSpin is not reset"
    );
}

#[test]
fn body_tilt_and_rest_offset_follow_vehicle_gd_after_one_update() {
    let t = Tuning::default();
    let steer = 0.6_f32;
    let speed = 0.5_f32;
    let acceleration = 0.3_f32;
    let rest_start = Vec3::new(0.0, 0.1, 0.0);
    let mut visual = visual_for(VehicleVariant::Truck, &["body"], &t);
    let mut state = VehicleState {
        speed,
        acceleration,
        body_offset: rest_start,
        ..Default::default()
    };
    let input = VehicleInput {
        steer,
        ..Default::default()
    };

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);

    let lean_target = -steer * t.body_lean_gain * speed;
    let lean = lean_target * (t.body_lean_rate * DT);
    let pitch_target = -(speed - acceleration) / t.body_pitch_divisor;
    let pitch = pitch_target * (t.body_pitch_rate * DT);
    assert_close(lean_target, -0.06, "golden lean target");
    assert_close(lean, -0.005, "golden lean");
    assert_close(pitch_target, -0.2 / 6.0, "golden pitch target");
    assert_close(pitch, -0.2 / 36.0, "golden pitch");

    let body = visual.body.as_ref().expect("body node has BodyTilt");
    assert_close(body.tilt.lean, lean, "BodyTilt lean");
    assert_close(body.tilt.pitch, pitch, "BodyTilt pitch");

    let expected_rotation = Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean);
    assert_quat_close(
        body.transform.rotation,
        expected_rotation,
        "body = Rx(pitch) * Rz(lean)",
    );
    assert_vec_close(
        body.transform.rotation * Vec3::Y,
        expected_rotation * Vec3::Y,
        "body rotation applied to Y",
    );

    let expected_offset = Vec3::new(
        0.0,
        rest_start.y + (t.body_rest_offset.y - rest_start.y) * (t.body_rest_rate * DT),
        0.0,
    );
    assert_close(expected_offset.y, 0.1 + 0.1 / 12.0, "golden rest offset y");
    assert_vec_close(
        body.transform.translation,
        expected_offset,
        "body translation = body_offset",
    );
    assert_vec_close(
        state.body_offset,
        expected_offset,
        "state.body_offset receives the rest lerp",
    );
}

#[test]
fn wheel_spin_and_front_yaw_follow_vehicle_gd_after_one_update() {
    let t = Tuning::default();
    let acceleration = 0.25_f32;
    let steer = 0.9_f32;
    let names = [
        "wheel-front-left",
        "wheel-front-right",
        "wheel-back-left",
        "wheel-back-right",
    ];
    let mut visual = visual_for(VehicleVariant::Truck, &names, &t);
    let mut state = VehicleState {
        acceleration,
        ..Default::default()
    };
    let input = VehicleInput {
        steer,
        ..Default::default()
    };

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);

    let expected_angle = acceleration * t.wheel_spin_scale;
    assert_close(expected_angle, 0.25, "golden wheel spin");
    let yaw_target = -steer / t.wheel_yaw_divisor;
    let expected_front_yaw = yaw_target * (t.wheel_yaw_rate * DT);
    assert_close(yaw_target, -0.6, "golden front yaw target");
    assert_close(expected_front_yaw, -0.1, "golden front yaw");
    let expected_front_rotation =
        Quat::from_rotation_y(expected_front_yaw) * Quat::from_rotation_x(expected_angle);
    let expected_back_rotation = Quat::from_rotation_x(expected_angle);

    for name in names {
        let wheel = wheel_node(&visual, name);
        assert_close(
            wheel.spin.angle,
            expected_angle,
            "all wheels spin by acceleration",
        );
        if wheel.wheel.front {
            assert_close(
                wheel.spin.yaw,
                expected_front_yaw,
                "front yaw lerps toward -input.x / 1.5",
            );
            assert_quat_close(
                wheel.transform.rotation,
                expected_front_rotation,
                "front rotation = Ry(yaw) * Rx(angle)",
            );
            assert_vec_close(
                wheel.transform.rotation * Vec3::X,
                expected_front_rotation * Vec3::X,
                "front rotation composition applied to X",
            );
        } else {
            assert_close(wheel.spin.yaw, 0.0, "back wheel yaw stays 0");
            assert_quat_close(
                wheel.transform.rotation,
                expected_back_rotation,
                "back rotation = Rx(angle)",
            );
        }
    }

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);
    let expected_angle2 = 2.0 * acceleration;
    let expected_front_yaw2 =
        expected_front_yaw + (yaw_target - expected_front_yaw) * (t.wheel_yaw_rate * DT);
    let front_left = wheel_node(&visual, "wheel-front-left");
    let back_left = wheel_node(&visual, "wheel-back-left");
    assert_close(
        front_left.spin.angle,
        expected_angle2,
        "spin accumulates acceleration",
    );
    assert_close(
        front_left.spin.yaw,
        expected_front_yaw2,
        "front yaw keeps lerping",
    );
    assert_close(
        back_left.spin.angle,
        expected_angle2,
        "back spin accumulates",
    );
    assert_close(back_left.spin.yaw, 0.0, "back yaw stays 0");
}

#[test]
fn place_and_sync_use_per_style_offsets_and_preserve_the_root_scale() {
    let t = Tuning::default();
    let body_translation = Vec3::new(3.5, 0.5, 5.0);
    let heading = 0.4_f32;
    let state = VehicleState {
        heading,
        ..Default::default()
    };
    let body_transform = starter_kit_racing::math::Transform::from_translation(body_translation);

    // Arcade: Godot sphere offset 0.65.
    let arcade = model_transform_for(body_transform, &state, ControllerStyle::Arcade, &t);
    let arcade_visual = visual_for(VehicleVariant::Truck, &[], &t);
    let arcade_root = arcade_visual.root_transform(arcade);
    assert_vec_close(
        arcade.translation,
        body_translation - Vec3::Y * t.model_offset_y,
        "arcade model offset",
    );
    assert_close(arcade.translation.y, 0.5 - 0.65, "arcade golden offset y");
    assert_quat_close(
        arcade.rotation,
        model_basis(heading, state.up),
        "model basis rotation",
    );
    let parity = model_transform(body_transform, &state, &t);
    assert_vec_close(
        arcade.translation,
        parity.translation,
        "arcade placement parity",
    );
    assert_quat_close(arcade.rotation, parity.rotation, "arcade rotation parity");
    assert_vec_close(
        arcade_root.translation,
        arcade.translation,
        "sync copies translation to root",
    );
    assert_quat_close(
        arcade_root.rotation,
        arcade.rotation,
        "sync copies rotation to root",
    );
    assert_vec_close(
        arcade_root.scale,
        Vec3::splat(VEHICLE_ROOT_SCALE),
        "sync keeps root scale 0.5",
    );

    // Default helper uses the arcade offset.
    let default_visual = model_transform(body_transform, &state, &t);
    assert_vec_close(
        default_visual.translation,
        body_translation - Vec3::Y * t.model_offset_y,
        "model_transform uses the arcade offset 0.65",
    );

    // Suspension: measured chassis-centre offset seats the GLB root on the ground plane.
    let suspension_body = starter_kit_racing::math::Transform::from_xyz(0.0, 0.4004, 0.0);
    let suspension = model_transform_for(suspension_body, &state, ControllerStyle::Suspension, &t);
    assert_close(
        suspension.translation.y,
        0.4004 - t.suspension_model_offset_y,
        "suspension offset",
    );
    assert_close(
        t.suspension_model_offset_y,
        0.3954,
        "suspension offset golden",
    );
    assert_vec_close(
        suspension.translation,
        Vec3::new(0.0, 0.005, 0.0),
        "suspension root on ground",
    );
    let suspension_root = arcade_visual.root_transform(suspension);
    assert_vec_close(
        suspension_root.translation,
        suspension.translation,
        "suspension sync translation",
    );
    assert_vec_close(
        suspension_root.scale,
        Vec3::splat(VEHICLE_ROOT_SCALE),
        "suspension root scale 0.5",
    );
}

#[test]
fn spawn_vehicle_model_spawns_the_truck_root_with_0_5_scale() {
    let variant = VehicleVariant::Truck;
    assert_eq!(
        root_scale_for(variant.model_name()),
        VEHICLE_ROOT_SCALE,
        "truck root scale 0.5"
    );
    let visual = VehicleVisual::new(variant);
    assert!(!visual.single_trail, "truck has no SingleTrail");
    assert!(
        visual.motorcycle_lean.is_none(),
        "truck has no MotorcycleLean"
    );
    assert!(
        visual.body.is_none(),
        "node markers attach only from GLB node names"
    );
    let root = visual.root_transform(starter_kit_racing::math::Transform::IDENTITY);
    assert_vec_close(
        root.scale,
        Vec3::splat(VEHICLE_ROOT_SCALE),
        "root scale 0.5",
    );
}

#[test]
fn spawn_vehicle_model_supports_truck_and_motorcycle_variants() {
    assert_eq!(
        VehicleVariant::default(),
        VehicleVariant::Truck,
        "truck is the default variant"
    );
    assert_eq!(
        VehicleVariant::Truck.model_name(),
        "vehicle-truck-yellow",
        "truck model name"
    );
    assert_eq!(
        VehicleVariant::Motorcycle.model_name(),
        "vehicle-motorcycle",
        "motorcycle model name"
    );
    assert_eq!(
        root_scale_for(VehicleVariant::Motorcycle.model_name()),
        VEHICLE_ROOT_SCALE,
        "motorcycle root scale 0.5"
    );

    let truck = VehicleVisual::new(VehicleVariant::Truck);
    assert!(!truck.single_trail, "truck spawn has no SingleTrail");
    assert!(
        truck.motorcycle_lean.is_none(),
        "truck spawn has no MotorcycleLean"
    );

    let motorcycle = VehicleVisual::new(VehicleVariant::Motorcycle);
    assert!(motorcycle.single_trail, "motorcycle root has SingleTrail");
    let lean = motorcycle
        .motorcycle_lean
        .expect("motorcycle root stores MotorcycleLean");
    assert_close(lean.angle, 0.0, "MotorcycleLean starts at 0");
}

#[test]
fn attach_markers_marks_motorcycle_nodes_and_is_idempotent() {
    let t = Tuning::default();
    let names = ["motorcycle", "body", "fork", "wheel-front", "wheel-back"];
    let mut motorcycle = visual_for(VehicleVariant::Motorcycle, &names, &t);
    let truck = visual_for(VehicleVariant::Truck, &["body"], &t);

    let body = motorcycle.body.as_ref().expect("motorcycle body node");
    assert_eq!(
        body.tilt,
        BodyTilt::default(),
        "motorcycle body gets BodyTilt::default()"
    );
    assert!(
        body.motorcycle,
        "body under SingleTrail root gets MotorcycleBody"
    );
    assert_eq!(
        motorcycle.fork.as_ref().expect("fork node").fork,
        Fork { yaw: 0.0 },
        "fork gets Fork::default()"
    );
    assert_eq!(
        wheel_node(&motorcycle, "wheel-front").wheel,
        Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        },
        "wheel-front maps to front left wheel at wheel_mount_front"
    );
    assert_eq!(
        wheel_node(&motorcycle, "wheel-back").wheel,
        Wheel {
            front: false,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_back,
        },
        "wheel-back maps to back left wheel at wheel_mount_back"
    );
    assert_eq!(
        motorcycle.motorcycle_lean,
        Some(MotorcycleLean::default()),
        "SingleTrail root gets default MotorcycleLean"
    );

    let truck_body = truck.body.as_ref().expect("truck body node");
    assert_eq!(
        truck_body.tilt,
        BodyTilt::default(),
        "truck body still gets BodyTilt"
    );
    assert!(
        !truck_body.motorcycle,
        "truck body is not gated as motorcycle"
    );
    assert!(truck.fork.is_none(), "truck body does not get Fork");

    // Idempotence: re-attaching keeps existing stored state.
    if let Some(body) = motorcycle.body.as_mut() {
        body.tilt = BodyTilt {
            lean: 0.25,
            pitch: -0.5,
        };
    }
    if let Some(fork) = motorcycle.fork.as_mut() {
        fork.fork = Fork { yaw: 0.4 };
    }
    if let Some(wheel) = motorcycle
        .wheels
        .iter_mut()
        .find(|w| w.node == "wheel-front")
    {
        wheel.spin = WheelSpin {
            angle: 1.25,
            yaw: 0.3,
        };
    }
    motorcycle.motorcycle_lean = Some(MotorcycleLean { angle: 0.7 });
    motorcycle.attach_markers(&names, &t);
    assert_eq!(
        motorcycle.body.as_ref().unwrap().tilt,
        BodyTilt {
            lean: 0.25,
            pitch: -0.5
        },
        "existing BodyTilt is not reset"
    );
    assert!(
        motorcycle.body.as_ref().unwrap().motorcycle,
        "existing MotorcycleBody kept"
    );
    assert_eq!(
        motorcycle.fork.as_ref().unwrap().fork,
        Fork { yaw: 0.4 },
        "existing Fork.yaw is not reset"
    );
    assert_eq!(
        wheel_node(&motorcycle, "wheel-front").spin,
        WheelSpin {
            angle: 1.25,
            yaw: 0.3
        },
        "existing WheelSpin is not reset"
    );
    assert_eq!(
        motorcycle.motorcycle_lean,
        Some(MotorcycleLean { angle: 0.7 }),
        "existing MotorcycleLean is not reset"
    );
    assert!(
        motorcycle
            .wheels
            .iter()
            .any(|wheel| wheel.node == "wheel-front"),
        "existing Wheel is kept"
    );
}

#[test]
fn motorcycle_lean_steps_toward_steer_times_speed_and_preserves_the_model_basis() {
    let t = Tuning::default();
    let steer = 1.0_f32;
    let speed = 0.5_f32;
    let mut state = VehicleState {
        speed,
        heading: 0.3,
        ..Default::default()
    };
    let input = VehicleInput {
        steer,
        ..Default::default()
    };
    let mut visual = visual_for(VehicleVariant::Motorcycle, &["body"], &t);
    let base = model_basis(state.heading, state.up);
    let model = model_transform_for(
        starter_kit_racing::math::Transform::from_xyz(0.0, 0.5, 0.0),
        &state,
        ControllerStyle::Arcade,
        &t,
    );

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);

    let target = steer * speed * t.motorcycle_lean_gain;
    assert_close(target, 0.5, "golden motorcycle lean target input.x * speed");
    let lean = target * (t.motorcycle_lean_rate * DT);
    assert_close(lean, 0.5 * 3.0 / 60.0, "golden lean step delta * 3");
    let stored = visual.motorcycle_lean.expect("root has MotorcycleLean");
    assert_close(stored.angle, lean, "stored lean angle");

    let visual_rotation = model_transform_for(
        starter_kit_racing::math::Transform::from_xyz(0.0, 0.5, 0.0),
        &state,
        ControllerStyle::Arcade,
        &t,
    )
    .rotation;
    assert_quat_close(visual_rotation, base, "model basis is the base rotation");
    let root = visual.root_transform(model);
    let expected_rotation = base * Quat::from_rotation_z(lean);
    assert_quat_close(
        root.rotation,
        expected_rotation,
        "root rotation = base * Rz(lean)",
    );
    assert_vec_close(
        root.rotation * Vec3::Y,
        expected_rotation * Vec3::Y,
        "root rotation applied to Y",
    );
    assert_vec_close(
        root.translation,
        model.translation,
        "sync translation preserved",
    );
    assert_vec_close(
        root.scale,
        Vec3::splat(VEHICLE_ROOT_SCALE),
        "root scale preserved",
    );

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);
    let lean2 = lean + (target - lean) * (t.motorcycle_lean_rate * DT);
    assert_close(
        visual.motorcycle_lean.unwrap().angle,
        lean2,
        "stored lean after second update",
    );
    let root2 = visual.root_transform(model);
    assert_quat_close(
        root2.rotation,
        base * Quat::from_rotation_z(lean2),
        "second frame rotation = base * Rz(lean2), not accumulated",
    );
}

#[test]
fn motorcycle_body_applies_pitch_only_while_lean_state_follows_the_body_rule() {
    let t = Tuning::default();
    let steer = 0.5_f32;
    let speed = 0.5_f32;
    let acceleration = 0.3_f32;
    let start_offset = Vec3::new(0.0, 0.4, 0.0);
    let input = VehicleInput {
        steer,
        ..Default::default()
    };
    let initial = VehicleState {
        speed,
        acceleration,
        body_offset: start_offset,
        ..Default::default()
    };
    let mut moto_state = initial;
    let mut truck_state = initial;
    let mut motorcycle = visual_for(VehicleVariant::Motorcycle, &["body"], &t);
    let mut truck = visual_for(VehicleVariant::Truck, &["body"], &t);

    visuals::update_visual(&mut motorcycle, &mut moto_state, &input, DT, &t);
    visuals::update_visual(&mut truck, &mut truck_state, &input, DT, &t);

    let lean_target = -steer * t.body_lean_gain * speed;
    assert_close(lean_target, -0.05, "golden body lean target");
    let lean = lean_target * (t.body_lean_rate * DT);
    assert_close(lean, -0.05 * 5.0 / 60.0, "golden body lean step");
    let pitch_target = -(speed - acceleration) / t.body_pitch_divisor;
    let pitch = pitch_target * (t.body_pitch_rate * DT);
    let expected_offset =
        start_offset.lerp(t.body_rest_offset, (t.body_rest_rate * DT).clamp(0.0, 1.0));

    let moto_body = motorcycle
        .body
        .as_ref()
        .expect("motorcycle body has BodyTilt");
    assert_close(
        moto_body.tilt.lean,
        lean,
        "motorcycle BodyTilt.lean follows the shared rule",
    );
    assert_close(moto_body.tilt.pitch, pitch, "motorcycle BodyTilt.pitch");
    assert_quat_close(
        moto_body.transform.rotation,
        Quat::from_rotation_x(pitch),
        "motorcycle body = Rx(pitch) only, no z roll",
    );
    assert_vec_close(
        moto_body.transform.translation,
        expected_offset,
        "motorcycle body rest offset",
    );

    let truck_body = truck.body.as_ref().expect("truck body has BodyTilt");
    assert_close(
        truck_body.tilt.lean,
        lean,
        "truck BodyTilt.lean follows the rule",
    );
    assert_close(truck_body.tilt.pitch, pitch, "truck BodyTilt.pitch");
    assert_quat_close(
        truck_body.transform.rotation,
        Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean),
        "truck body = Rx(pitch) * Rz(lean)",
    );
    assert_vec_close(
        truck_body.transform.translation,
        expected_offset,
        "truck body rest offset",
    );
}

#[test]
fn fork_yaw_steps_toward_minus_steer_over_divisor_and_rotates_y() {
    let t = Tuning::default();
    let steer = 1.0_f32;
    let input = VehicleInput {
        steer,
        ..Default::default()
    };
    let mut visual = visual_for(VehicleVariant::Motorcycle, &["fork"], &t);
    let mut state = VehicleState::default();

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);

    let target = -steer / t.motorcycle_fork_yaw_divisor;
    assert_close(target, -1.0 / 1.5, "golden fork yaw target");
    let yaw = target * (t.motorcycle_fork_yaw_rate * DT);
    assert_close(
        yaw,
        -(1.0 / 1.5) * (5.0 / 60.0),
        "golden fork yaw after one update",
    );
    let fork = visual.fork.as_ref().expect("fork has Fork");
    assert_close(fork.fork.yaw, yaw, "Fork.yaw");
    assert_quat_close(
        fork.transform.rotation,
        Quat::from_rotation_y(yaw),
        "fork rotation = Ry(yaw)",
    );
}

#[test]
fn motorcycle_wheels_use_the_motorcycle_names_for_front_yaw_and_spin() {
    let t = Tuning::default();
    let acceleration = 0.25_f32;
    let steer = 1.0_f32;
    let input = VehicleInput {
        steer,
        ..Default::default()
    };
    let mut state = VehicleState {
        acceleration,
        ..Default::default()
    };
    let mut visual = visual_for(
        VehicleVariant::Motorcycle,
        &["wheel-front", "wheel-back"],
        &t,
    );
    let front_wheel = visuals::wheel_from_name("wheel-front", &t).expect("motorcycle front");
    let back_wheel = visuals::wheel_from_name("wheel-back", &t).expect("motorcycle back");
    assert_eq!(
        front_wheel,
        Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        },
        "wheel-front maps to front left wheel at wheel_mount_front"
    );
    assert_eq!(
        back_wheel,
        Wheel {
            front: false,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_back,
        },
        "wheel-back maps to back left wheel at wheel_mount_back"
    );

    visuals::update_visual(&mut visual, &mut state, &input, DT, &t);

    let expected_angle = acceleration * t.wheel_spin_scale;
    assert_close(expected_angle, 0.25, "golden wheel spin");
    let front_yaw_target = -steer / t.wheel_yaw_divisor;
    let expected_front_yaw = front_yaw_target * (t.wheel_yaw_rate * DT);
    assert_close(
        expected_front_yaw,
        -(1.0 / 1.5) * (10.0 / 60.0),
        "golden front yaw",
    );

    let front = wheel_node(&visual, "wheel-front");
    assert_close(
        front.spin.angle,
        expected_angle,
        "front wheel spins by acceleration",
    );
    assert_close(
        front.spin.yaw,
        expected_front_yaw,
        "front wheel yaws at delta*10",
    );
    assert_quat_close(
        front.transform.rotation,
        Quat::from_rotation_y(expected_front_yaw) * Quat::from_rotation_x(expected_angle),
        "front rotation = Ry(yaw) * Rx(angle)",
    );

    let back = wheel_node(&visual, "wheel-back");
    assert_close(
        back.spin.angle,
        expected_angle,
        "back wheel spins by acceleration",
    );
    assert_close(back.spin.yaw, 0.0, "back wheel yaw stays 0");
    assert_quat_close(
        back.transform.rotation,
        Quat::from_rotation_x(expected_angle),
        "back rotation = Rx(angle)",
    );
}

// --- pooled smoke (Particles.js parity) -----------------------------------------------------------

fn material_alpha(slot: &smoke::SmokeSlot) -> f32 {
    slot.material_color.w
}

fn alive_slots(pool: &SmokePool) -> Vec<usize> {
    pool.slots
        .iter()
        .enumerate()
        .filter(|(_, slot)| slot.particle.life > 0.0)
        .map(|(index, _)| index)
        .collect()
}

#[test]
fn spawn_smoke_pool_creates_dead_invisible_slots() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        smoke_seed: 7,
        ..Default::default()
    };
    let pool = smoke::spawn_smoke_pool(&tuning);

    assert_eq!(pool.slots.len(), 8, "pool size comes from Tuning");
    assert_eq!(pool.next, 0, "ring starts at slot 0");
    assert_eq!(pool.rng, FxRng::new(7), "seed");
    for slot in &pool.slots {
        assert_eq!(
            slot.particle,
            SmokeParticle::default(),
            "spawned slots start dead"
        );
        assert_eq!(
            slot.transform.scale,
            Vec3::ZERO,
            "dead slots are scaled to zero"
        );
        assert_close(material_alpha(slot), 0.0, "spawned slot is transparent");
        assert_close(slot.material_color.x, tuning.smoke_color.x, "smoke color r");
        assert_close(slot.material_color.y, tuning.smoke_color.y, "smoke color g");
        assert_close(slot.material_color.z, tuning.smoke_color.z, "smoke color b");
    }
}

#[test]
fn emission_above_threshold_emits_from_both_rear_wheels() {
    let tuning = Tuning {
        smoke_pool_size: 16,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let rear = rear_wheels(&tuning);
    let state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };

    assert!(
        visuals::should_emit_smoke(0.7, &tuning),
        "0.7 is above the drift threshold"
    );
    smoke::update(&mut pool, &state, 0.0, &rear, DT, &tuning);

    let expected_emitted = tuning.smoke_particles_per_emit * 2;
    assert_eq!(expected_emitted, 6, "golden 3 per rear wheel x 2 wheels");
    assert_eq!(
        pool.next,
        expected_emitted % tuning.smoke_pool_size,
        "ring buffer advances by the emitted count"
    );

    let alive = alive_slots(&pool);
    assert_eq!(
        alive.len(),
        expected_emitted,
        "exactly six slots became alive"
    );

    let horizontal_bound =
        tuning.smoke_emit_jitter / 2.0 + (tuning.smoke_velocity_xz_spread / 2.0) * DT + TOL;
    let y_min = tuning.smoke_road_y_offset - TOL;
    let y_max = tuning.smoke_road_y_offset
        + tuning.smoke_emit_jitter
        + (tuning.smoke_velocity_y_min + tuning.smoke_velocity_y_range) * DT
        + TOL;
    let mut per_wheel = [0usize; 2];
    for index in alive {
        let slot = &pool.slots[index];
        let p = slot.particle;
        assert_close(
            p.life,
            tuning.smoke_max_life - DT,
            "new particle integrates once in its emit frame",
        );
        assert!(
            (y_min..=y_max).contains(&slot.transform.translation.y),
            "emission y in [0.05, 0.05 + jitter] (+ one velocity step): {}",
            slot.transform.translation.y
        );
        let (wheel_index, horizontal) =
            nearest_rear_wheel_distance(slot.transform.translation, [rear[0], rear[1]]);
        assert!(
            horizontal <= horizontal_bound,
            "horizontal jitter within emit_jitter / 2: {horizontal} > {horizontal_bound}"
        );
        per_wheel[wheel_index] += 1;
        assert_close(
            material_alpha(slot),
            smoke::smoke_opacity(smoke::smoke_t(p.life, &tuning), &tuning),
            "slot alpha follows the opacity curve",
        );
        assert_vec_close(
            slot.transform.scale,
            Vec3::splat(smoke::smoke_size(
                p.initial_size,
                smoke::smoke_t(p.life, &tuning),
                &tuning,
            )),
            "sprite scale follows the size curve",
        );
    }
    assert_eq!(
        per_wheel, [tuning.smoke_particles_per_emit; 2],
        "each rear wheel emits smoke_particles_per_emit"
    );
}

#[test]
fn emission_reads_bodytilt_from_a_separate_body_node() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let mut visual = visual_for(VehicleVariant::Truck, &["body"], &tuning);
    visual.body.as_mut().unwrap().tilt = BodyTilt {
        lean: 0.5,
        pitch: 0.0,
    };
    let state = VehicleState {
        speed: 0.1,
        acceleration: 0.0,
        ..Default::default()
    };
    let lean = visual.body_lean();
    assert_close(lean, 0.5, "lean comes from the GLB body node");
    let intensity = visuals::drift_intensity(&state, lean, &tuning);
    assert_close(intensity, 1.1, "intensity |0.1 - 0.0| + |0.5| * 2");
    smoke::update(&mut pool, &state, lean, &rear_wheels(&tuning), DT, &tuning);

    let alive = alive_slots(&pool);
    assert_eq!(
        alive.len(),
        tuning.smoke_particles_per_emit * 2,
        "smoke still reads the BodyTilt lean from the GLB body node"
    );
}

#[test]
fn no_emission_at_or_below_the_drift_threshold() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let rear = rear_wheels(&tuning);
    let threshold_state = VehicleState {
        speed: 0.5,
        acceleration: 0.25,
        ..Default::default()
    };

    assert!(
        !visuals::should_emit_smoke(0.25, &tuning),
        "threshold state does not emit"
    );
    smoke::update(&mut pool, &threshold_state, 0.0, &rear, DT, &tuning);
    assert_eq!(pool.next, 0, "threshold state emits no slot");
    assert!(
        alive_slots(&pool).is_empty(),
        "threshold state leaves every slot dead"
    );

    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    smoke::update(&mut pool, &drift_state, 0.0, &rear, DT, &tuning);
    let next_after_emit = pool.next;
    assert_eq!(next_after_emit, 6, "six slots emitted above threshold");
    let before: Vec<(usize, f32)> = alive_slots(&pool)
        .into_iter()
        .map(|index| (index, pool.slots[index].particle.life))
        .collect();

    smoke::update(&mut pool, &threshold_state, 0.0, &rear, DT, &tuning);
    assert_eq!(
        pool.next, next_after_emit,
        "no new slot emitted at the threshold"
    );
    let after = alive_slots(&pool);
    assert_eq!(after.len(), before.len(), "alive count only decays");
    for (index, old_life) in before {
        assert_close(
            pool.slots[index].particle.life,
            old_life - DT,
            "existing particle life keeps decaying",
        );
    }
}

#[test]
fn particle_lifetime_opacity_and_size_follow_the_js_curves() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let rear = rear_wheels(&tuning);
    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    let stopped = VehicleState::default();

    smoke::update(&mut pool, &drift_state, 0.0, &rear, DT, &tuning);
    let alive = alive_slots(&pool);
    assert_eq!(alive.len(), 6, "emitted six slots");
    let recorded: Vec<_> = alive
        .iter()
        .map(|&index| {
            let slot = &pool.slots[index];
            (
                index,
                slot.particle.initial_size,
                slot.particle.velocity,
                slot.transform.translation,
            )
        })
        .collect();

    smoke::update(&mut pool, &stopped, 0.0, &rear, DT, &tuning);

    let expected_life = tuning.smoke_max_life - 2.0 * DT;
    let t = smoke::smoke_t(expected_life, &tuning);
    assert_close(t, 2.0 * DT / tuning.smoke_max_life, "golden normalized age");
    let damping = smoke::smoke_damping(DT, &tuning);
    for (index, initial_size, velocity_after_emit, position_after_emit) in recorded {
        let slot = &pool.slots[index];
        let p = slot.particle;
        assert_close(p.life, expected_life, "life after a second update");
        let expected_velocity = velocity_after_emit * damping;
        assert_vec_close(p.velocity, expected_velocity, "velocity damping");
        let expected_position = position_after_emit + expected_velocity * DT;
        assert_vec_close(
            slot.transform.translation,
            expected_position,
            "position integrates damped velocity",
        );
        assert_vec_close(
            slot.transform.scale,
            Vec3::splat(smoke::smoke_size(initial_size, t, &tuning)),
            "size follows initial_size * (0.5 + t * 2.5)",
        );
        let expected_alpha = smoke::smoke_opacity(t, &tuning);
        assert_close(
            material_alpha(slot),
            expected_alpha,
            "opacity follows (1 - t) * 0.25",
        );
        assert_close(slot.material_color.x, tuning.smoke_color.x, "smoke color r");
        assert_close(slot.material_color.y, tuning.smoke_color.y, "smoke color g");
        assert_close(slot.material_color.z, tuning.smoke_color.z, "smoke color b");
    }

    let extra = (tuning.smoke_max_life / DT).ceil() as usize + 2;
    for _ in 0..extra {
        smoke::update(&mut pool, &stopped, 0.0, &rear, DT, &tuning);
    }
    for index in alive {
        let slot = &pool.slots[index];
        assert_close(slot.particle.life, 0.0, "slot is dead after max life");
        assert_eq!(
            slot.particle.velocity,
            Vec3::ZERO,
            "dead slot has no velocity"
        );
        assert_eq!(
            slot.transform.scale,
            Vec3::ZERO,
            "dead slot is scaled to zero"
        );
        assert_close(material_alpha(slot), 0.0, "dead slot alpha is zero");
    }
}

#[test]
fn ring_buffer_wraps_and_recycles_slots() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let rear = rear_wheels(&tuning);
    let state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };

    smoke::update(&mut pool, &state, 0.0, &rear, DT, &tuning);
    assert_eq!(pool.next, 6, "first frame fills slots 0..6");
    smoke::update(&mut pool, &state, 0.0, &rear, DT, &tuning);
    assert_eq!(pool.next, 4, "(6 + 6) % 8 = 4: ring buffer wrapped");
    assert_eq!(
        alive_slots(&pool).len(),
        8,
        "every slot is alive after wrap"
    );

    let horizontal_bound =
        tuning.smoke_emit_jitter / 2.0 + (tuning.smoke_velocity_xz_spread / 2.0) * DT + TOL;
    for (index, slot) in pool.slots.iter().enumerate() {
        if index == 4 || index == 5 {
            assert_close(
                slot.particle.life,
                tuning.smoke_max_life - 2.0 * DT,
                "slots 4 and 5 keep aging",
            );
        } else {
            assert_close(
                slot.particle.life,
                tuning.smoke_max_life - DT,
                "recycled slots get a fresh life",
            );
        }
    }
    for slot in &pool.slots[..4] {
        let (_wheel, horizontal) =
            nearest_rear_wheel_distance(slot.transform.translation, [rear[0], rear[1]]);
        assert!(
            horizontal <= horizontal_bound,
            "recycled slot has a fresh wheel position: {horizontal} > {horizontal_bound}"
        );
    }
    for slot in &pool.slots[4..6] {
        let (_wheel, horizontal) =
            nearest_rear_wheel_distance(slot.transform.translation, [rear[0], rear[1]]);
        assert!(
            horizontal
                <= horizontal_bound + (tuning.smoke_velocity_xz_spread / 2.0) * 2.0 * DT + TOL,
            "aged slot stays near the emitting wheel"
        );
    }
}

fn run_seeded(seed: u32) -> Vec<(Vec3, Vec3, f32)> {
    let tuning = Tuning {
        smoke_pool_size: 16,
        smoke_seed: seed,
        ..Default::default()
    };
    let mut pool = smoke::spawn_smoke_pool(&tuning);
    let rear = rear_wheels(&tuning);
    let state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    for _ in 0..3 {
        smoke::update(&mut pool, &state, 0.0, &rear, DT, &tuning);
    }
    pool.slots
        .iter()
        .map(|slot| {
            (
                slot.particle.velocity,
                slot.transform.translation,
                slot.particle.initial_size,
            )
        })
        .collect()
}

#[test]
fn seeded_jitter_is_deterministic_and_seed_dependent() {
    let first = run_seeded(1);
    let second = run_seeded(1);
    let other = run_seeded(2);
    assert_eq!(first.len(), 16, "all 16 slots observed");
    assert!(
        first
            .iter()
            .zip(&second)
            .any(|(a, _b)| a.0 != Vec3::ZERO || a.1 != Vec3::ZERO),
        "the scenario actually emitted particles"
    );
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.0, b.0, "same seed: identical velocity");
        assert_eq!(a.1, b.1, "same seed: identical position");
        assert_eq!(a.2, b.2, "same seed: identical initial size");
    }
    let differs = first.iter().zip(&other).any(|(a, b)| {
        (a.0 - b.0).length() > TOL || (a.1 - b.1).length() > TOL || (a.2 - b.2).abs() > TOL
    });
    assert!(
        differs,
        "a different seed produces a different particle sequence"
    );
}

// --- drift-marks ribbon (DriftMarks.js parity) ----------------------------------------------------

#[test]
fn drift_marks_gate_requires_intensity_and_speed() {
    let tuning = Tuning::default();
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    let left = tuning.wheel_mount_back;
    let right = Vec3::new(-left.x, left.y, left.z);
    let stationary = VehicleState::default();

    let initial = [
        wheel_pos("wheel-back-left", left),
        wheel_pos("wheel-back-right", right),
    ];
    drift_marks::update(&mut marks, &stationary, 0.0, &initial, &tuning);
    assert_eq!(marks.trails.len(), 2, "one trail per rear wheel");
    assert!(marks.trails.contains_key("wheel-back-left"));
    assert!(marks.trails.contains_key("wheel-back-right"));
    assert_eq!(
        marks.segment_count(),
        0,
        "stationary default state writes none"
    );
    assert_eq!(marks.ring_index, 0);

    let moved = [
        wheel_pos("wheel-back-left", left + Vec3::new(0.0, 0.0, 0.1)),
        wheel_pos("wheel-back-right", right),
    ];
    drift_marks::update(&mut marks, &stationary, 0.0, &moved, &tuning);
    assert_eq!(
        marks.segment_count(),
        0,
        "moving without drifting writes no segment"
    );

    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    assert!(drift_marks::should_emit_marks(0.7, 0.9, &tuning));
    let emitting_start = moved;
    drift_marks::update(&mut marks, &drift_state, 0.0, &emitting_start, &tuning);
    assert_eq!(
        marks.segment_count(),
        0,
        "first emitting frame records the point only"
    );
    assert_eq!(marks.ring_index, 0);

    let moved_left = [
        wheel_pos("wheel-back-left", left + Vec3::new(0.0, 0.0, 0.2)),
        emitting_start[1].clone(),
    ];
    drift_marks::update(&mut marks, &drift_state, 0.0, &moved_left, &tuning);
    assert_eq!(
        marks.segment_count(),
        1,
        "second emitting frame writes a segment"
    );
    assert_eq!(marks.ring_index, 1);

    let moved_right = [
        moved_left[0].clone(),
        wheel_pos("wheel-back-right", right + Vec3::new(0.0, 0.0, 0.1)),
    ];
    drift_marks::update(&mut marks, &drift_state, 0.0, &moved_right, &tuning);
    assert_eq!(marks.segment_count(), 2, "the other rear wheel also trails");
    assert_eq!(marks.ring_index, 2);

    // Speed gate: intensity |0.15 - (-0.4)| = 0.55 > 0.5, but |speed| == 0.15 (strict >) fails.
    assert!(!drift_marks::should_emit_marks(0.55, 0.15, &tuning));
    let slow_state = VehicleState {
        speed: 0.15,
        acceleration: -0.4,
        ..Default::default()
    };
    let moved_slow = [
        wheel_pos("wheel-back-left", left + Vec3::new(0.0, 0.0, 0.3)),
        moved_right[1].clone(),
    ];
    drift_marks::update(&mut marks, &slow_state, 0.0, &moved_slow, &tuning);
    assert_eq!(marks.ring_index, 2, "speed gate blocks emission");
    assert_eq!(marks.segment_count(), 2);

    // Intensity gate: speed 0.6, acceleration 0.25 -> intensity 0.35 <= 0.5 -> no emit.
    let low_intensity_state = VehicleState {
        speed: 0.6,
        acceleration: 0.25,
        ..Default::default()
    };
    let moved_low = [
        wheel_pos("wheel-back-left", left + Vec3::new(0.0, 0.0, 0.4)),
        moved_slow[1].clone(),
    ];
    drift_marks::update(&mut marks, &low_intensity_state, 0.0, &moved_low, &tuning);
    assert_eq!(marks.ring_index, 2, "intensity gate blocks emission");
    assert_eq!(marks.segment_count(), 2);
}

#[test]
fn drift_marks_accumulate_geometry_alpha_and_assets() {
    let tuning = Tuning {
        drift_mark_max_segments: 8,
        ..Default::default()
    };
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    assert_eq!(marks.segments.len(), tuning.drift_mark_max_segments);
    let start = tuning.wheel_mount_back;
    let stationary = VehicleState::default();
    let wheel = [wheel_pos("wheel-back", start)];
    drift_marks::update(&mut marks, &stationary, 0.0, &wheel, &tuning);
    assert_eq!(marks.trails.len(), 1, "single rear wheel: one trail");

    let start_ground = ground_point(start, &tuning);
    let intensity = 0.7_f32;
    let alpha = drift_marks::mark_alpha(intensity, &tuning);
    assert_close(
        alpha,
        (intensity - tuning.drift_mark_threshold)
            / (tuning.drift_mark_intensity_max - tuning.drift_mark_threshold),
        "alpha golden (intensity - 0.5) / 1.5",
    );

    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    drift_marks::update(&mut marks, &drift_state, 0.0, &wheel, &tuning);
    let moved = start + Vec3::new(0.0, 0.0, 0.1);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", moved)],
        &tuning,
    );
    let end_ground = ground_point(moved, &tuning);
    let side = Vec3::new(1.0, 0.0, 0.0) * tuning.drift_mark_width;
    let expected_vertices = [
        start_ground + side,
        start_ground - side,
        end_ground - side,
        start_ground + side,
        end_ground - side,
        end_ground + side,
    ];
    assert_eq!(marks.segment_count(), 1);
    assert_eq!(marks.ring_index, 1);
    let segment: MarkSegment = marks.segments[0].expect("slot 0 holds the segment");
    for (vertex, expected) in segment.vertices.iter().zip(expected_vertices) {
        assert_vec_close(*vertex, expected, "ribbon vertex");
        assert_close(
            vertex.y,
            tuning.drift_mark_y_offset,
            "ground mark height + 0.05",
        );
    }
    for a in segment.alpha {
        assert_close(a, alpha, "per-vertex alpha");
    }
    assert_close(
        (segment.vertices[0] - segment.vertices[1]).length(),
        2.0 * tuning.drift_mark_width,
        "side vector spans 2 * WIDTH between left and right edges",
    );

    let mesh = marks.mesh_data();
    assert_eq!(mesh.positions.len(), 6, "one segment = six vertices");
    assert_eq!(mesh.indices.len(), 6, "one segment = two triangles");
    assert_eq!(mesh.colors.len(), 6, "one color per vertex");
    for position in &mesh.positions {
        assert_close(position[1], tuning.drift_mark_y_offset, "mesh position y");
    }
    for color in &mesh.colors {
        assert_eq!(color[0], 1.0, "JS pre-fills vertex color RGB with 1");
        assert_eq!(color[1], 1.0);
        assert_eq!(color[2], 1.0);
        assert_close(color[3], alpha, "vertex alpha carries per-segment alpha");
    }

    assert_close(tuning.drift_mark_color.x, 17.0 / 255.0, "0x111111 red");
    assert_close(tuning.drift_mark_color.y, 17.0 / 255.0, "0x111111 green");
    assert_close(tuning.drift_mark_color.z, 17.0 / 255.0, "0x111111 blue");
    assert_close(tuning.drift_mark_opacity, 0.5, "opacity 0.5");

    let moved_again = moved + Vec3::new(0.0, 0.0, 0.1);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", moved_again)],
        &tuning,
    );
    assert_eq!(marks.segment_count(), 2);
    assert_eq!(marks.ring_index, 2);
    assert_eq!(
        marks.mesh_data().positions.len(),
        12,
        "two segments = twelve vertices"
    );
}

#[test]
fn drift_marks_skip_short_segments_and_keep_previous_point() {
    let tuning = Tuning::default();
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    let start = tuning.wheel_mount_back;
    let stationary = VehicleState::default();
    drift_marks::update(
        &mut marks,
        &stationary,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );
    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );

    let short1 = start + Vec3::new(0.0, 0.0, 0.01);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", short1)],
        &tuning,
    );
    assert_eq!(
        marks.segment_count(),
        0,
        "0.01 < 0.02: short segment skipped"
    );
    assert_eq!(marks.ring_index, 0);
    let trail = marks.trails.get("wheel-back").expect("trail");
    assert!(trail.active, "trail stays active across a skipped segment");
    assert_vec_close(
        trail.prev,
        ground_point(short1, &tuning),
        "prev still updates when skipped",
    );

    let short2 = short1 + Vec3::new(0.0, 0.0, 0.01);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", short2)],
        &tuning,
    );
    assert_eq!(
        marks.segment_count(),
        0,
        "another 0.01 step stays below minimum from updated prev"
    );

    let long = short2 + Vec3::new(0.0, 0.0, 0.03);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", long)],
        &tuning,
    );
    assert_eq!(marks.segment_count(), 1, "0.03 >= 0.02: segment written");
    assert_eq!(marks.ring_index, 1);
    let expected = drift_marks::ribbon_segment(
        ground_point(short2, &tuning),
        ground_point(long, &tuning),
        0.7,
        &tuning,
    )
    .expect("segment above the minimum length");
    let segment = marks.segments[0].expect("slot 0");
    for (actual, want) in segment.vertices.iter().zip(expected.vertices) {
        assert_vec_close(
            *actual,
            want,
            "segment starts at the updated prev point, not the skipped one",
        );
    }
}

#[test]
fn drift_marks_ring_buffer_wraps_and_overwrites_oldest() {
    let tuning = Tuning {
        drift_mark_max_segments: 4,
        ..Default::default()
    };
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    let start = tuning.wheel_mount_back;
    let stationary = VehicleState::default();
    drift_marks::update(
        &mut marks,
        &stationary,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );
    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );
    for step in 1..=6 {
        let target = start + Vec3::new(0.0, 0.0, 0.1 * step as f32);
        drift_marks::update(
            &mut marks,
            &drift_state,
            0.0,
            &[wheel_pos("wheel-back", target)],
            &tuning,
        );
        assert_eq!(
            marks.ring_index,
            step % tuning.drift_mark_max_segments,
            "ring index wraps"
        );
        assert_eq!(
            marks.segment_count(),
            step.min(tuning.drift_mark_max_segments),
            "count saturates"
        );
    }
    assert_eq!(marks.segment_count(), 4);
    assert_eq!(marks.ring_index, 2, "6 % 4 = 2");
    assert_eq!(
        drift_marks::next_ring_index(3, &tuning),
        0,
        "wrap at last slot"
    );
    let base_z = start.z;
    let slot0 = marks.segments[0].expect("slot 0 overwritten");
    assert_close(
        slot0.vertices[0].z,
        base_z + 0.4,
        "oldest segment overwritten by fifth",
    );
    assert_close(slot0.vertices[2].z, base_z + 0.5, "fifth segment end");
    let slot1 = marks.segments[1].expect("slot 1 overwritten");
    assert_close(slot1.vertices[0].z, base_z + 0.5, "sixth segment start");
    assert_close(slot1.vertices[2].z, base_z + 0.6, "sixth segment end");
    let slot2 = marks.segments[2].expect("slot 2 kept");
    assert_close(
        slot2.vertices[0].z,
        base_z + 0.2,
        "slot 2 still holds the third segment",
    );
    assert_eq!(
        marks.mesh_data().positions.len(),
        24,
        "only the four ring slots are meshed"
    );
}

#[test]
fn drift_marks_stroke_reset_does_not_connect_across_the_gap() {
    let tuning = Tuning::default();
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    let start = tuning.wheel_mount_back;
    let stationary = VehicleState::default();
    drift_marks::update(
        &mut marks,
        &stationary,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );
    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    let stopped = VehicleState {
        speed: 0.1,
        acceleration: 0.0,
        ..Default::default()
    };
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", start)],
        &tuning,
    );
    let first_end = start + Vec3::new(0.0, 0.0, 0.1);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", first_end)],
        &tuning,
    );
    assert_eq!(marks.segment_count(), 1);

    let far = start + Vec3::new(0.0, 0.0, 5.0);
    drift_marks::update(
        &mut marks,
        &stopped,
        0.0,
        &[wheel_pos("wheel-back", far)],
        &tuning,
    );
    assert_eq!(marks.segment_count(), 1, "no emission while below the gate");
    assert!(
        !marks.trails.get("wheel-back").unwrap().active,
        "trail deactivates when emission stops"
    );

    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", far)],
        &tuning,
    );
    assert_eq!(
        marks.segment_count(),
        1,
        "first emitting frame records new stroke origin only"
    );
    let next = far + Vec3::new(0.0, 0.0, 0.1);
    drift_marks::update(
        &mut marks,
        &drift_state,
        0.0,
        &[wheel_pos("wheel-back", next)],
        &tuning,
    );
    assert_eq!(
        marks.segment_count(),
        2,
        "new stroke writes its own segment"
    );
    assert_eq!(marks.ring_index, 2);
    let segment = marks.segments[1].expect("second slot");
    let expected_start = ground_point(far, &tuning);
    assert_vec_close(
        segment.vertices[0],
        expected_start + Vec3::new(tuning.drift_mark_width, 0.0, 0.0),
        "new stroke starts at the far position",
    );
    for vertex in segment.vertices {
        assert!(
            vertex.z >= far.z - TOL,
            "no connector spans the gap: {vertex:?}"
        );
    }
}

#[test]
fn drift_marks_track_one_trail_per_rear_wheel() {
    let tuning = Tuning::default();

    // Single rear wheel (motorcycle-like): one trail, one segment per movement.
    let motorcycle = visual_for(
        VehicleVariant::Motorcycle,
        &["wheel-front", "wheel-back"],
        &tuning,
    );
    let single_rear =
        motorcycle.rear_wheel_positions(&starter_kit_racing::math::Transform::IDENTITY);
    assert_eq!(single_rear.len(), 1, "one rear wheel -> one trail");
    assert_eq!(single_rear[0].0, "wheel-back", "front wheel is ignored");
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    let stationary = VehicleState::default();
    drift_marks::update(&mut marks, &stationary, 0.0, &single_rear, &tuning);
    assert_eq!(marks.trails.len(), 1, "one rear wheel -> one trail");
    let single_start = single_rear[0].1;
    let drift_state = VehicleState {
        speed: 0.9,
        acceleration: 0.2,
        ..Default::default()
    };
    drift_marks::update(&mut marks, &drift_state, 0.0, &single_rear, &tuning);
    let moved = vec![wheel_pos(
        "wheel-back",
        single_start + Vec3::new(0.0, 0.0, 0.1),
    )];
    drift_marks::update(&mut marks, &drift_state, 0.0, &moved, &tuning);
    assert_eq!(marks.segment_count(), 1);

    // Truck-like: two rear wheels plus two front wheels -> two trails, front wheels ignored.
    let truck = visual_for(
        VehicleVariant::Truck,
        &[
            "wheel-front-left",
            "wheel-front-right",
            "wheel-back-left",
            "wheel-back-right",
        ],
        &tuning,
    );
    let rear = truck.rear_wheel_positions(&starter_kit_racing::math::Transform::IDENTITY);
    assert_eq!(rear.len(), 2, "two rear wheels -> two trails");
    assert!(rear.iter().all(|(name, _)| name.starts_with("wheel-back")));
    let mut marks = drift_marks::spawn_drift_marks(&tuning);
    drift_marks::update(&mut marks, &stationary, 0.0, &rear, &tuning);
    assert_eq!(marks.trails.len(), 2, "two rear wheels -> two trails");
    assert!(marks.trails.contains_key("wheel-back-left"));
    assert!(marks.trails.contains_key("wheel-back-right"));
    let left_start = rear[0].1;
    let right_start = rear[1].1;
    drift_marks::update(&mut marks, &drift_state, 0.0, &rear, &tuning);
    let left_moved = vec![
        wheel_pos("wheel-back-left", left_start + Vec3::new(0.0, 0.0, 0.1)),
        wheel_pos("wheel-back-right", right_start),
    ];
    drift_marks::update(&mut marks, &drift_state, 0.0, &left_moved, &tuning);
    let both_moved = vec![
        left_moved[0].clone(),
        wheel_pos("wheel-back-right", right_start + Vec3::new(0.0, 0.0, 0.1)),
    ];
    drift_marks::update(&mut marks, &drift_state, 0.0, &both_moved, &tuning);
    assert_eq!(
        marks.segment_count(),
        2,
        "each rear wheel accumulated its own segment"
    );
    assert_eq!(marks.ring_index, 2);
    let segments: Vec<MarkSegment> = marks.segments.iter().flatten().copied().collect();
    let mut xs: Vec<f32> = segments.iter().map(|s| s.vertices[0].x).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        xs[0] < 0.0 && xs[1] > 0.0,
        "segments come from both rear wheels: {xs:?}"
    );
}
