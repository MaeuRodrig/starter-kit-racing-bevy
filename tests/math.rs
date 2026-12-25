//! Pure math unit tests (plan §6): steering/speed/accel curves, engine-free, golden numbers to 1e-4.
//!
//! Expected values are computed by hand from `origin/kit-Racing-godot/scripts/vehicle.gd`.

use std::f32::consts::{FRAC_PI_2, PI};

// `bevy::math::Vec3` is glam's plain vector type: no app, no window, no engine.
use bevy::math::Vec3;
use bevy::prelude::Transform;

use starter_kit_racing::audio::{
    GearModel, db_to_linear, engine_pitch_step, engine_pitch_target, engine_throttle_factor,
    engine_volume_db_step, engine_volume_db_target, gear_model_load, impact_volume_db, is_audible,
    remap, skid_pitch_step, skid_pitch_target, skid_volume_db_step, skid_volume_db_target,
    step_gear_model, synth_gain_step, synth_gain_target, synth_load, synth_rpm,
};
use starter_kit_racing::config::Tuning;
use starter_kit_racing::input::apply_deadzone;
use starter_kit_racing::vehicle::arcade;
use starter_kit_racing::vehicle::model_basis;

const TOL: f32 = 1e-4;
const DT: f32 = 1.0 / 60.0;

fn close(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < TOL
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        close(actual, expected),
        "{what}: expected {expected}, got {actual}"
    );
}

/// Relative tolerance for force-scale goldens: f32 has ~1.2e-7 relative precision, so a force of
/// 3 600 N cannot hold the absolute 1e-4 gate (its ulp is ~2.4e-4).
const REL_TOL: f32 = 1e-6;

fn assert_close_rel(actual: f32, expected: f32, what: &str) {
    let scale = expected.abs().max(1.0);
    assert!(
        (actual - expected).abs() <= REL_TOL * scale,
        "{what}: expected {expected}, got {actual}"
    );
}

#[test]
fn tuning_holds_the_godot_parity_numbers() {
    let t = Tuning::default();
    assert_close(t.gravity, 9.81, "gravity");
    assert_close(t.max_plan_speed, 1.0, "max plan speed");
    assert_close(t.steering_grip_min, 0.2, "steering grip min");
    assert_close(t.steering_grip_max, 1.0, "steering grip max");
    assert_close(t.steering_gain, 4.0, "steering gain");
    assert_close(t.steering_smoothing, 4.0, "steering smoothing");
    assert_close(t.acceleration_rate, 6.0, "acceleration rate");
    assert_close(t.brake_rate, 8.0, "brake rate");
    assert_close(t.reverse_rate, 2.0, "reverse rate");
    assert_close(t.reverse_divisor, 2.0, "reverse divisor");
    assert_close(t.drive_torque, 100.0, "drive torque");
    assert_close(t.sphere_radius, 0.5, "sphere radius");
    assert_close(t.body_mass, 1000.0, "mass");
    assert_close(t.body_friction, 5.0, "friction");
    assert_close(t.body_gravity_scale, 1.5, "gravity scale");
    assert_close(t.body_linear_damping, 0.1, "linear damping");
    assert_close(t.body_angular_damping, 4.0, "angular damping");
    assert_eq!(t.ground_ray_origin, Vec3::new(0.0, 0.5, 0.0));
    assert_close(t.ground_ray_length, 1.2, "ground ray length");
    assert_close(t.alignment_gate, 0.5, "alignment gate");
    assert_close(t.alignment_weight, 0.2, "alignment weight");
    assert_eq!(
        t.landing_body_offset,
        Vec3::new(0.0, 0.1, 0.0),
        "landing body offset"
    );
    assert_close(t.model_offset_y, 0.65, "model offset y");
    assert_close(t.respawn_below_y, -10.0, "respawn threshold");
    assert_close(t.fixed_hz as f32, 60.0, "fixed rate");
}

#[test]
fn drive_direction_follows_vehicle_gd() {
    // speed sign wins
    assert_eq!(arcade::drive_direction(1.0, 1.0), 1.0);
    assert_eq!(arcade::drive_direction(-0.5, 1.0), -1.0);
    // at rest: throttle sign past 0.1
    assert_eq!(arcade::drive_direction(0.0, -0.5), -1.0);
    assert_eq!(arcade::drive_direction(0.0, 1.0), 1.0);
    // at rest and throttle inside the 0.1 deadband: +1
    assert_eq!(arcade::drive_direction(0.0, 0.05), 1.0);
    assert_eq!(arcade::drive_direction(0.0, -0.1), 1.0);
}

#[test]
fn godot_sign_matches_godot_at_zero() {
    // Godot `sign(0.0) == 0.0`; Rust `f32::signum()` returns 1.0 for +0.0.
    assert_eq!(arcade::godot_sign(0.0), 0.0);
    assert_eq!(arcade::godot_sign(-0.0), 0.0);
    assert_eq!(arcade::godot_sign(2.5), 1.0);
    assert_eq!(arcade::godot_sign(-2.5), -1.0);
}

#[test]
fn steering_grip_is_speed_scaled_and_clamped() {
    let t = Tuning::default();
    assert_close(arcade::steering_grip(0.0, &t), 0.2, "standstill grip floor");
    assert_close(arcade::steering_grip(0.5, &t), 0.5, "half speed");
    assert_close(
        arcade::steering_grip(3.0, &t),
        1.0,
        "above full speed clamps",
    );
    // negative speed uses |speed|
    assert_close(arcade::steering_grip(-0.7, &t), 0.7, "reverse speed grip");
}

#[test]
fn steering_target_matches_vehicle_gd() {
    let t = Tuning::default();
    // -input.x * clamp(|speed|, .2, 1) * 4 * direction
    assert_close(
        arcade::steering_target(1.0, 1.0, 1.0, &t),
        -4.0,
        "full speed right steer",
    );
    assert_close(
        arcade::steering_target(1.0, 0.0, 1.0, &t),
        -0.8,
        "standstill grip floor",
    );
    assert_close(
        arcade::steering_target(1.0, 0.5, 1.0, &t),
        -2.0,
        "half speed",
    );
    assert_close(
        arcade::steering_target(1.0, 0.0, 0.05, &t),
        -0.8,
        "throttle deadband keeps +1",
    );
    // reversing flips the steering direction
    assert_close(
        arcade::steering_target(1.0, -0.5, 1.0, &t),
        2.0,
        "reversing right steer",
    );
    // left steer is the positive mirror
    assert_close(
        arcade::steering_target(-0.5, 1.0, 1.0, &t),
        2.0,
        "left steer",
    );
}

#[test]
fn steering_smoothing_lerps_toward_target_at_delta_times_4() {
    let t = Tuning::default();
    // lerp(0, -4, delta*4) = -4 * (4/60)
    assert_close(
        arcade::steer_step(0.0, -4.0, DT, &t),
        -0.2666667,
        "first step",
    );
    // second step from -4/15 toward -4
    assert_close(
        arcade::steer_step(-0.2666667, -4.0, DT, &t),
        -0.5155556,
        "second step",
    );
}

#[test]
fn speed_step_matches_vehicle_gd_accel_brake_and_reverse() {
    let t = Tuning::default();
    // forward: lerp(0, 1, 6/60)
    assert_close(
        arcade::speed_step(0.0, 1.0, DT, &t),
        0.1,
        "forward acceleration",
    );
    // braking while moving forward: lerp(1, 0, 8/60)
    assert_close(
        arcade::speed_step(1.0, -1.0, DT, &t),
        0.8666667,
        "brake toward zero",
    );
    // reversing from rest: lerp(0, -0.5, 2/60)
    assert_close(
        arcade::speed_step(0.0, -1.0, DT, &t),
        -0.0166667,
        "reverse from rest",
    );
    // coasting to zero on release: lerp(0.5, 0, 6/60)
    assert_close(arcade::speed_step(0.5, 0.0, DT, &t), 0.45, "coast down");
    // at exactly 0.01 the brake branch is not taken (speed > 0.01 is strict)
    assert_close(
        arcade::speed_step(0.01, -1.0, DT, &t),
        -0.007,
        "threshold boundary",
    );
}

#[test]
fn acceleration_readout_smooths_speed_plus_angular_term() {
    let t = Tuning::default();
    // readout = speed + |omega * speed| / 100 = 1 + 1.6666667/100 = 1.0166667
    // lerp(0, readout, delta * 1)
    assert_close(
        arcade::acceleration_step(0.0, 1.0, 1.6666667, DT, &t),
        0.0169444,
        "first acceleration readout",
    );
}

#[test]
fn drive_axis_is_model_right_axis_and_torque_scales_with_speed() {
    let t = Tuning::default();
    assert_eq!(arcade::drive_axis(0.0), Vec3::X);
    let turned = arcade::drive_axis(FRAC_PI_2);
    assert_close(turned.x, 0.0, "turned x");
    assert_close(turned.z, -1.0, "turned z");
    let flipped = arcade::drive_axis(PI);
    assert_close(flipped.x, -1.0, "flipped x");

    // axis * speed * 100 * delta at heading 0
    let increment = arcade::drive_angular_increment(1.0, DT, &t);
    assert_close(increment.x, 1.6666667, "torque x");
    assert_close(increment.y, 0.0, "torque y");
    assert_close(increment.z, 0.0, "torque z");
    assert_eq!(arcade::drive_angular_increment(0.0, DT, &t), Vec3::ZERO);
}

#[test]
fn deadzone_zeroes_small_deflections_only() {
    assert_eq!(apply_deadzone(0.4, 0.5), 0.0);
    assert_eq!(apply_deadzone(-0.4, 0.5), 0.0);
    assert_eq!(apply_deadzone(0.5, 0.5), 0.5);
    assert_eq!(apply_deadzone(-0.75, 0.5), -0.75);
    assert_eq!(apply_deadzone(1.0, 0.5), 1.0);
}

// --- M2 T1: sampled-input parity tables (S2) ---------------------------------------------------
// Golden numbers come from an independent replay of the Godot `vehicle.gd` formulas
// (`lerp(from, to, weight)` unclamped, `sign(0) == 0`, `clamp(|speed|, .2, 1)`).

#[test]
fn sampled_speed_curve_matches_vehicle_gd() {
    let t = Tuning::default();
    // (speed, throttle, expected speed after one 1/60 step)
    let cases = [
        (0.3, 0.7, 0.34),         // forward: lerp(0.3, 0.7, 6/60)
        (0.5, -1.0, 0.4333333),   // brake toward zero: lerp(0.5, 0, 8/60)
        (-0.3, -1.0, -0.3066667), // already reversing: lerp(-0.3, -0.5, 2/60)
        (0.5, 0.0, 0.45),         // coasting: lerp(0.5, 0, 6/60)
        (1.0, 1.0, 1.0),          // at target: fixed point
        (0.0, -0.5, -0.0083333),  // reverse from rest: lerp(0, -0.25, 2/60)
        (-0.5, -0.5, -0.4916667), // reverse toward half throttle
        (0.01, -1.0, -0.007),     // brake branch is strict `speed > 0.01`
    ];
    for (speed, throttle, expected) in cases {
        assert_close(
            arcade::speed_step(speed, throttle, DT, &t),
            expected,
            &format!("speed_step({speed}, {throttle})"),
        );
    }
}

#[test]
fn sampled_steering_curve_matches_vehicle_gd() {
    let t = Tuning::default();
    // (steer input, speed, throttle, expected yaw-rate target)
    let cases = [
        (0.6, 0.0, 1.0, -0.48),  // grip floor 0.2
        (0.6, 0.2, 1.0, -0.48),  // at the floor
        (0.6, 0.35, 1.0, -0.84), // grip = |speed|
        (0.6, 0.75, 1.0, -1.8),
        (0.6, 1.0, 1.0, -2.4),   // grip ceiling
        (0.6, 1.5, 1.0, -2.4),   // clamped at 1.0
        (0.6, -0.35, 1.0, 0.84), // reversing flips the direction sign
        (-0.25, 0.6, -1.0, 0.6), // throttle sign drives direction at rest speed only
    ];
    for (steer, speed, throttle, expected) in cases {
        assert_close(
            arcade::steering_target(steer, speed, throttle, &t),
            expected,
            &format!("steering_target({steer}, {speed}, {throttle})"),
        );
    }
}

#[test]
fn sampled_smoothing_rates_match_vehicle_gd() {
    let t = Tuning::default();
    // steering: lerp(steer, target, delta * 4)
    assert_close(
        arcade::steer_step(0.5, -2.0, DT, &t),
        0.3333333,
        "steer_step at 1/60",
    );
    assert_close(
        arcade::steer_step(0.5, -2.0, 1.0 / 30.0, &t),
        0.1666667,
        "steer_step at 1/30",
    );
    // acceleration readout: lerp(acc, speed + |omega*speed|/100, delta * 1)
    assert_close(
        arcade::acceleration_step(0.2, 0.8, 2.0, DT, &t),
        0.2102667,
        "acceleration_step (0.2, 0.8, 2.0)",
    );
    assert_close(
        arcade::acceleration_step(0.5, 1.0, 1.5, DT, &t),
        0.5085833,
        "acceleration_step (0.5, 1.0, 1.5)",
    );
}

#[test]
fn multistep_curves_match_the_closed_form_lerp() {
    let t = Tuning::default();
    // 60 steps forward at full throttle: 1 - (1 - 6/60)^60
    let mut speed = 0.0;
    for _ in 0..60 {
        speed = arcade::speed_step(speed, 1.0, DT, &t);
    }
    assert_close(speed, 0.998203, "speed after 60 steps");

    // 60 steps steering toward the full-speed target -4 rad/s: -4 * (1 - (1 - 4/60)^60)
    let mut steer = 0.0;
    for _ in 0..60 {
        steer = arcade::steer_step(steer, -4.0, DT, &t);
    }
    assert_close(steer, -3.9362813, "steer after 60 steps");
}

// --- M2 T2: normal alignment (S3) --------------------------------------------------------------

#[test]
fn alignment_gate_is_strict_half_and_ignores_steep_normals() {
    let t = Tuning::default();
    let up = Vec3::Y;

    // normal·up = 0.4 → outside the 0.5 gate, the up vector is untouched.
    let shallow = Vec3::new(0.9165151, 0.4, 0.0);
    let kept = arcade::align_up_step(up, shallow, &t);
    assert_close(kept.x, 0.0, "steep normal x");
    assert_close(kept.y, 1.0, "steep normal y");
    assert_close(kept.z, 0.0, "steep normal z");

    // normal·up = 0.5 exactly: the Godot gate is a strict `> 0.5`, so it is still ignored.
    let at_gate = Vec3::new(0.8660254, 0.5, 0.0);
    let kept = arcade::align_up_step(up, at_gate, &t);
    assert_close(kept.x, 0.0, "gate boundary x");
    assert_close(kept.y, 1.0, "gate boundary y");
    assert_close(kept.z, 0.0, "gate boundary z");

    // A flat-up normal inside the gate is a fixed point.
    let flat = arcade::align_up_step(up, Vec3::Y, &t);
    assert_close(flat.y, 1.0, "flat normal y");
}

#[test]
fn align_up_step_slerps_twenty_percent_toward_the_normal() {
    let t = Tuning::default();
    // up = Y, normal = (0.6, 0.8, 0): angle acos(0.8) = 0.6435011, axis = Y × normal = -Z,
    // weight 0.2 → rotation 0.1287 rad about -Z → (0.1283452, 0.9917296, 0).
    let normal = Vec3::new(0.6, 0.8, 0.0);
    let first = arcade::align_up_step(Vec3::Y, normal, &t);
    assert_close(first.x, 0.1283452, "first step x");
    assert_close(first.y, 0.9917296, "first step y");
    assert_close(first.z, 0.0, "first step z");
    assert_close(first.length(), 1.0, "first step is a unit vector");

    // Second step from there → (0.2295939, 0.9732865, 0).
    let second = arcade::align_up_step(first, normal, &t);
    assert_close(second.x, 0.2295939, "second step x");
    assert_close(second.y, 0.9732865, "second step y");
    assert_close(second.length(), 1.0, "second step is a unit vector");
}

#[test]
fn model_basis_aligns_y_to_up_and_is_orthonormal() {
    // heading 0, up = +Y → identity columns (X, Y, Z).
    let q = model_basis(0.0, Vec3::Y);
    assert_close((q * Vec3::X).x, 1.0, "identity x");
    assert_close((q * Vec3::Y).y, 1.0, "identity y");
    assert_close((q * Vec3::Z).z, 1.0, "identity z");

    // heading π/2, up = +Y → rotate_y(π/2): X → -Z, Z → +X.
    let q = model_basis(FRAC_PI_2, Vec3::Y);
    let turned_x = q * Vec3::X;
    let turned_z = q * Vec3::Z;
    assert_close(turned_x.z, -1.0, "yaw keeps -Z for the right axis");
    assert_close(turned_x.x, 0.0, "yaw keeps x zero");
    assert_close(turned_z.x, 1.0, "yaw turns forward to +X");
    assert_close(turned_z.z, 0.0, "yaw keeps z zero");

    // heading 0, up = (0.6, 0.8, 0): x = -(Z × up) = (0.8, -0.6, 0), y = up, z = x × y = Z.
    let q = model_basis(0.0, Vec3::new(0.6, 0.8, 0.0));
    let cols = [q * Vec3::X, q * Vec3::Y, q * Vec3::Z];
    for (actual, expected, what) in [
        (cols[0], Vec3::new(0.8, -0.6, 0.0), "tilted x"),
        (cols[1], Vec3::new(0.6, 0.8, 0.0), "tilted y"),
        (cols[2], Vec3::new(0.0, 0.0, 1.0), "tilted z"),
    ] {
        assert_close(actual.x, expected.x, what);
        assert_close(actual.y, expected.y, what);
        assert_close(actual.z, expected.z, what);
    }

    // General case: heading 0.7, up = (0.3, 0.9, 0.2) normalized → columns from the Godot
    // `align_with_y` + `orthonormalized()` replay.
    let q = model_basis(0.7, Vec3::new(0.3, 0.9, 0.2));
    let cols = [q * Vec3::X, q * Vec3::Y, q * Vec3::Z];
    for (actual, expected, what) in [
        (
            cols[0],
            Vec3::new(0.760108, -0.111096, -0.640230),
            "general x",
        ),
        (
            cols[1],
            Vec3::new(0.309426, 0.928279, 0.206284),
            "general y",
        ),
        (
            cols[2],
            Vec3::new(0.571395, -0.354902, 0.739968),
            "general z",
        ),
    ] {
        assert_close(actual.x, expected.x, what);
        assert_close(actual.y, expected.y, what);
        assert_close(actual.z, expected.z, what);
    }
    // Orthonormal: unit columns, pairwise orthogonal, right-handed (z = x × y).
    for column in cols {
        assert_close(column.length(), 1.0, "unit column");
    }
    assert_close(cols[0].dot(cols[1]), 0.0, "x⊥y");
    assert_close(cols[0].dot(cols[2]), 0.0, "x⊥z");
    assert_close(cols[1].dot(cols[2]), 0.0, "y⊥z");
    let cross = cols[0].cross(cols[1]);
    assert_close(cross.x, cols[2].x, "z = x × y (x)");
    assert_close(cross.y, cols[2].y, "z = x × y (y)");
    assert_close(cross.z, cols[2].z, "z = x × y (z)");
}

// --- M2 T3: landing position nudge (S4) --------------------------------------------------------

#[test]
fn landing_body_offset_resets_only_on_the_landing_edge() {
    let t = Tuning::default();
    let nudge = Vec3::new(0.0, 0.1, 0.0);
    let drifted = Vec3::new(0.0, 0.9, 0.0);

    // Landing edge (airborne → grounded): Godot rewrites `vehicle_body.position = (0, 0.1, 0)`.
    assert_eq!(
        arcade::landing_body_offset(true, false, drifted, &t),
        nudge,
        "landing edge resets the body offset to (0, 0.1, 0)"
    );
    // Grounded already: no reset.
    assert_eq!(
        arcade::landing_body_offset(true, true, drifted, &t),
        drifted,
        "still grounded keeps the offset"
    );
    // Airborne: no reset (neither falling nor taking off).
    assert_eq!(
        arcade::landing_body_offset(false, false, drifted, &t),
        drifted,
        "airborne keeps the offset"
    );
    assert_eq!(
        arcade::landing_body_offset(false, true, drifted, &t),
        drifted,
        "leaving the ground keeps the offset"
    );
}

#[test]
fn vehicle_state_defaults_match_the_godot_scene() {
    let state = starter_kit_racing::vehicle::VehicleState::default();
    assert_eq!(state.up, Vec3::Y, "the model starts aligned to world up");
    // The GLB `body` node local translation is (0, 0.4, 0) in model space
    // (`vehicle-truck-yellow.glb`), which is Godot `vehicle_body.position` at spawn.
    assert_eq!(
        state.body_offset,
        Vec3::new(0.0, 0.4, 0.0),
        "body offset spawn value"
    );
    assert_close(state.speed, 0.0, "spawn speed");
    assert_close(state.steer, 0.0, "spawn steer");
    assert!(!state.grounded, "spawn grounded flag");
}

// --- M2 T4: model offset (S5) ------------------------------------------------------------------

#[test]
fn model_transform_subtracts_the_godot_model_offset_and_uses_the_aligned_basis() {
    use starter_kit_racing::vehicle::VehicleState;
    use starter_kit_racing::vehicle::visuals::model_transform;

    let t = Tuning::default();
    assert_close(
        t.model_offset_y,
        0.65,
        "model offset y (Godot -Vector3(0, 0.65, 0))",
    );

    // Flat ground, heading 0: the model sits 0.65 m below the body centre, x/z untouched.
    let body = Transform::from_xyz(1.0, 0.5, 2.0);
    let state = VehicleState::default();
    let model = model_transform(body, &state, &t);
    assert_close(model.translation.x, 1.0, "model x follows the body");
    assert_close(model.translation.y, -0.15, "model y = body y - 0.65");
    assert_close(model.translation.z, 2.0, "model z follows the body");
    assert_close(model.scale.x, 1.0, "model scale x");
    assert_close(
        (model.rotation * Vec3::Y).y,
        1.0,
        "flat model keeps up = +Y",
    );

    // Heading pi/2 and a tilted up vector: rotation is the Godot align_with_y basis.
    let state = VehicleState {
        heading: FRAC_PI_2,
        up: Vec3::new(0.6, 0.8, 0.0),
        ..VehicleState::default()
    };
    let model = model_transform(body, &state, &t);
    let expected = model_basis(FRAC_PI_2, Vec3::new(0.6, 0.8, 0.0));
    for (actual, want, what) in [
        (model.rotation * Vec3::X, expected * Vec3::X, "aligned x"),
        (model.rotation * Vec3::Y, expected * Vec3::Y, "aligned y"),
        (model.rotation * Vec3::Z, expected * Vec3::Z, "aligned z"),
    ] {
        assert_close(actual.x, want.x, what);
        assert_close(actual.y, want.y, what);
        assert_close(actual.z, want.z, what);
    }
    assert_close(
        model.translation.y,
        -0.15,
        "offset still applies when tilted",
    );
}

// --- M2 T5: respawn on y < -10 (S6) ------------------------------------------------------------

#[test]
fn respawn_threshold_is_strict_below_minus_ten() {
    use starter_kit_racing::vehicle::respawn::below_track;

    let t = Tuning::default();
    assert_close(t.respawn_below_y, -10.0, "respawn threshold");
    assert!(
        below_track(Vec3::new(0.0, -10.5, 0.0), &t),
        "-10.5 is below the track"
    );
    assert!(
        !below_track(Vec3::new(0.0, -10.0, 0.0), &t),
        "-10.0 is not strict"
    );
    assert!(
        !below_track(Vec3::new(0.0, -9.99, 0.0), &t),
        "-9.99 is on the track"
    );
    assert!(
        !below_track(Vec3::new(100.0, 5.0, -100.0), &t),
        "a high body is not below"
    );
}

#[test]
fn respawn_point_defaults_to_the_js_spawn_position() {
    use starter_kit_racing::vehicle::respawn::RespawnPoint;
    // JS Vehicle.js:196/202 respawns at [3.5, 0.5, 5], which is also the track spawn point.
    assert_eq!(RespawnPoint::default().0, Vec3::new(3.5, 0.5, 5.0));
    assert_eq!(
        RespawnPoint::default().0,
        starter_kit_racing::track::VEHICLE_SPAWN
    );
}

// --- M2 T6 follow-up: drive torque use the aligned basis (S2, S3) -------------------------------

#[test]
fn drive_torque_uses_the_aligned_model_basis_axis() {
    let t = Tuning::default();
    // Flat ground: the aligned basis right axis equals the yaw-only drive axis.
    for heading in [0.0, 0.4, FRAC_PI_2, -1.2, PI] {
        let flat = arcade::drive_torque_axis(heading, Vec3::Y);
        let yaw_only = arcade::drive_axis(heading);
        assert_close(flat.x, yaw_only.x, "flat aligned axis x");
        assert_close(flat.y, yaw_only.y, "flat aligned axis y");
        assert_close(flat.z, yaw_only.z, "flat aligned axis z");
    }
    // Tilted ground: Godot uses vehicle_model.basis.x, i.e. the aligned basis, not the yaw axis.
    // heading 0, up (0.6, 0.8, 0) → basis.x = (0.8, -0.6, 0).
    let tilted = arcade::drive_torque_axis(0.0, Vec3::new(0.6, 0.8, 0.0));
    assert_close(tilted.x, 0.8, "tilted axis x");
    assert_close(tilted.y, -0.6, "tilted axis y");
    assert_close(tilted.z, 0.0, "tilted axis z");
    let increment = arcade::drive_angular_increment(1.0, DT, &t);
    assert_close(
        increment.x,
        1.6666667,
        "flat increment still scales with speed * 100 * delta",
    );
    assert_ne!(
        tilted,
        arcade::drive_axis(0.0),
        "a tilted basis differs from the yaw-only axis"
    );
}

// --- M5 T1: suspension controller formulas (S2, S6, S8) ----------------------------------------

#[test]
fn suspension_tuning_holds_the_plan_4_2_numbers() {
    let t = Tuning::default();
    assert_eq!(t.chassis_half_extents, Vec3::new(0.375, 0.2875, 0.70));
    assert_close(t.chassis_center_y, 0.4875, "chassis centre height");
    assert_close(t.wheel_radius, 0.15, "measured wheel radius");
    assert_eq!(t.wheel_mount_front, Vec3::new(0.275, 0.15, 0.4285));
    assert_eq!(t.wheel_mount_back, Vec3::new(0.275, 0.15, -0.3285));
    assert_close(t.chassis_angular_damping, 2.0, "chassis angular damping");
    assert_close(t.chassis_friction, 0.0, "chassis collider friction");
    assert_close(t.suspension_travel, 0.15, "suspension travel");
    assert_close(t.suspension_stiffness, 40_000.0, "spring stiffness");
    assert_close(t.suspension_damper, 2_500.0, "damper rate");
    assert_close(t.engine_force, 2_000.0, "max engine force");
    assert_close(t.brake_force, 3_000.0, "brake force");
    assert_close(t.max_steer_angle, 0.45, "max steering angle");
    assert_close(t.lateral_grip, 1.0, "lateral grip coefficient");
    assert_close(t.plan_speed_reference, 25.0, "plan speed reference");
    assert_close(t.reverse_speed_threshold, 0.5, "reverse speed threshold");
}

#[test]
fn spring_damper_force_matches_the_formula() {
    use starter_kit_racing::vehicle::suspension::spring_damper_force;

    let t = Tuning::default();
    // Static: stiffness * compression (40 000 N/m).
    assert_close_rel(spring_damper_force(0.0, 0.0, &t), 0.0, "no compression");
    assert_close_rel(
        spring_damper_force(0.09, 0.0, &t),
        3_600.0,
        "0.09 m compression",
    );
    assert_close_rel(
        spring_damper_force(0.092, 0.0, &t),
        3_680.0,
        "static sag compression",
    );
    // Damper: +2 500 N·s/m times the compression velocity (positive while compressing).
    assert_close_rel(
        spring_damper_force(0.09, 0.1, &t),
        3_600.0 + 250.0,
        "compressing adds damper force",
    );
    assert_close_rel(
        spring_damper_force(0.09, -0.1, &t),
        3_600.0 - 250.0,
        "rebounding subtracts damper force",
    );
    // A stretched damper never pulls the chassis down: the force is clamped at zero.
    assert_close_rel(
        spring_damper_force(0.09, -2.0, &t),
        0.0,
        "extended past zero clamps the force",
    );
    // Weight budget (§4.2): 4 wheels at the static sag compression carry the 1000 kg body at
    // gravity scale 1.5 (g = 9.81 * 1.5 = 14.715 m/s² → 14 715 N).
    let weight = t.body_mass * t.gravity * t.body_gravity_scale;
    let sag = weight / (4.0 * t.suspension_stiffness);
    assert_close(sag, 0.09197, "static sag");
    assert_close_rel(
        4.0 * spring_damper_force(sag, 0.0, &t),
        weight,
        "four wheels carry the weight",
    );
}

#[test]
fn suspension_compression_spans_the_travel_from_the_measured_rest_pose() {
    use starter_kit_racing::vehicle::suspension::{compression, ray_length};

    let t = Tuning::default();
    assert_close(ray_length(&t), 0.30, "ray length = travel + wheel radius");
    // Zero compression at the measured rest pose: the wheel touches the ground when the chassis
    // centre sits at chassis_center_y (0.4875) above the ground.
    assert_close(
        compression(0.30, &t),
        0.0,
        "full droop at the measured rest pose",
    );
    // Static sag 0.092 m below the rest pose (hit distance 0.30 - 0.092).
    assert_close(compression(0.208, &t), 0.092, "static sag compression");
    // Bump stop at max travel.
    assert_close(compression(0.15, &t), 0.15, "bump stop");
    assert_close(compression(0.05, &t), 0.15, "clamped at max travel");
    // No hit beyond the full droop distance.
    assert_close(compression(0.31, &t), 0.0, "no hit past full droop");
}

#[test]
fn suspension_wheel_rays_use_the_measured_mounts() {
    use starter_kit_racing::vehicle::suspension::wheel_rays;

    let t = Tuning::default();
    let rays = wheel_rays(&t);
    // Anchors relative to the chassis centre: measured mount minus chassis_center_y.
    let anchor_y = 0.15 - 0.4875;
    for ray in rays.iter() {
        assert_close(
            ray.anchor.y,
            -0.3375,
            "anchor drop below the chassis centre",
        );
        assert_close(ray.origin.y, -0.1875, "ray origin = anchor + wheel radius");
        assert_close(ray.length, 0.30, "ray length");
        assert_close(ray.anchor.y, anchor_y, "anchor matches the measured mount");
    }
    // Front-left, front-right, back-left, back-right: only x is mirrored.
    assert_eq!(
        rays[0].anchor,
        Vec3::new(0.275, -0.3375, 0.4285),
        "front-left anchor"
    );
    assert_eq!(
        rays[1].anchor,
        Vec3::new(-0.275, -0.3375, 0.4285),
        "front-right anchor"
    );
    assert_eq!(
        rays[2].anchor,
        Vec3::new(0.275, -0.3375, -0.3285),
        "back-left anchor"
    );
    assert_eq!(
        rays[3].anchor,
        Vec3::new(-0.275, -0.3375, -0.3285),
        "back-right anchor"
    );
    assert!(rays[0].front && rays[1].front, "front pair is steerable");
    assert!(
        !rays[2].front && !rays[3].front,
        "back pair is not steerable"
    );
    assert!(
        rays[0].left && rays[2].left,
        "left side keeps the positive x mount"
    );
    assert!(!rays[1].left && !rays[3].left, "right side mirrors x");
    // The measured rest pose puts the wheel centres exactly one radius above the ground.
    assert_close(
        t.chassis_center_y + rays[0].anchor.y,
        t.wheel_radius,
        "rest wheel centre height = wheel radius",
    );
}

#[test]
fn suspension_steer_angle_scales_with_plan_speed() {
    use starter_kit_racing::vehicle::suspension::{plan_speed, steer_angle};

    let t = Tuning::default();
    // Mirror of the arcade steering grip factor clamp(|speed|, 0.2, 1) times max angle 0.45.
    assert_close(steer_angle(1.0, 0.0, &t), -0.09, "standstill grip 0.2");
    assert_close(steer_angle(1.0, 0.5, &t), -0.225, "half plan speed");
    assert_close(steer_angle(1.0, 1.0, &t), -0.45, "full plan speed");
    assert_close(
        steer_angle(-0.5, 0.5, &t),
        0.1125,
        "left input flips the angle",
    );
    // Plan speed mapping: clamp(|v| / Vmax) with Vmax 25 m/s.
    assert_close(plan_speed(Vec3::new(0.0, 0.0, 0.0), &t), 0.0, "at rest");
    assert_close(plan_speed(Vec3::new(12.5, 0.0, 0.0), &t), 0.5, "12.5 m/s");
    assert_close(plan_speed(Vec3::new(0.0, 0.0, -25.0), &t), 1.0, "25 m/s");
    assert_close(
        plan_speed(Vec3::new(40.0, 0.0, 0.0), &t),
        1.0,
        "clamped at 1",
    );
}

#[test]
fn suspension_lateral_grip_is_limited_by_the_friction_circle() {
    use starter_kit_racing::vehicle::suspension::lateral_grip_force;

    let t = Tuning::default();
    let wheel_mass = t.body_mass / 4.0;
    let normal = 3_600.0;
    // Below the limit: the impulse that kills the lateral slip of one wheel mass in one step.
    assert_close_rel(
        lateral_grip_force(0.1, normal, wheel_mass, DT, &t),
        -1_500.0,
        "grip force kills a small lateral slip",
    );
    // Above the friction circle: limited to coefficient 1.0 × normal load.
    assert_close_rel(
        lateral_grip_force(1.0, normal, wheel_mass, DT, &t),
        -normal,
        "grip force is capped at the normal load",
    );
    assert_close_rel(
        lateral_grip_force(-1.0, normal, wheel_mass, DT, &t),
        normal,
        "grip force opposes the other way too",
    );
    assert_close_rel(
        lateral_grip_force(0.5, 0.0, wheel_mass, DT, &t),
        0.0,
        "no normal load means no grip",
    );
}

#[test]
fn suspension_drive_and_brake_policy_reverses_only_at_low_speed() {
    use starter_kit_racing::vehicle::suspension::{brake_force, engine_force};

    let t = Tuning::default();
    let wheel_mass = t.body_mass / 4.0;
    // Engine force: 2 000 N per driven wheel, rear wheels only.
    assert_close_rel(
        engine_force(1.0, 0.0, true, &t),
        2_000.0,
        "front throttle on a drive wheel",
    );
    assert_close_rel(
        engine_force(1.0, 0.0, false, &t),
        0.0,
        "front wheels never drive",
    );
    assert_close_rel(
        engine_force(0.5, 5.0, true, &t),
        1_000.0,
        "partial throttle scales",
    );
    // Negative throttle brakes while rolling forward; it reverses only at low speed.
    assert_close_rel(
        engine_force(-1.0, 5.0, true, &t),
        0.0,
        "braking produces no engine force",
    );
    assert_close_rel(
        engine_force(-1.0, 0.2, true, &t),
        -2_000.0,
        "reverse at low speed",
    );
    // Brake force: 3 000 N per wheel opposing the wheel's forward motion, never overshooting it.
    assert_close_rel(
        brake_force(-1.0, 5.0, 4.0, wheel_mass, DT, &t),
        -3_000.0,
        "full brake force while rolling forward",
    );
    assert_close_rel(
        brake_force(-1.0, 5.0, -0.1, wheel_mass, DT, &t),
        1_500.0,
        "brake force opposes a wheel rolling backward",
    );
    assert_close_rel(
        brake_force(-1.0, 5.0, -1.0, wheel_mass, DT, &t),
        3_000.0,
        "brake force is capped at the brake rate",
    );
    assert_close_rel(
        brake_force(-0.5, 0.2, 0.1, wheel_mass, DT, &t),
        0.0,
        "below the reverse threshold the brake disengages",
    );
    assert_close_rel(
        brake_force(1.0, 5.0, 4.0, wheel_mass, DT, &t),
        0.0,
        "positive throttle never brakes",
    );
}

// --- M6 T1: visual and effects tuning + engine-free formulas (S3, S5, S6) ---------------------------

#[test]
fn drift_intensity_and_the_smoke_threshold_follow_vehicle_gd() {
    use starter_kit_racing::vehicle::VehicleState;
    use starter_kit_racing::vehicle::visuals::{drift_intensity, should_emit_smoke};

    let t = Tuning::default();
    assert_close(t.drift_threshold, 0.25, "Godot drift threshold");
    assert_close(t.drift_lean_weight, 2.0, "Godot lean weight");

    // Godot: abs(linear_speed - acceleration) + abs(lean) * 2.0 = |0.6-0.3| + 0.1*2 = 0.5.
    let state = VehicleState {
        speed: 0.6,
        acceleration: 0.3,
        ..VehicleState::default()
    };
    let intensity = drift_intensity(&state, 0.1, &t);
    assert_close(intensity, 0.5, "drift intensity");
    assert!(should_emit_smoke(intensity, &t), "0.5 is above 0.25");

    // Lean is absolute: negative lean weighs the same.
    let level = VehicleState {
        speed: 0.4,
        acceleration: 0.4,
        ..VehicleState::default()
    };
    assert_close(drift_intensity(&level, -0.2, &t), 0.4, "abs lean");

    // Strict threshold: exactly 0.25 does not emit; 0.251 does.
    let boundary = VehicleState {
        speed: 0.5,
        acceleration: 0.25,
        ..VehicleState::default()
    };
    let at_threshold = drift_intensity(&boundary, 0.0, &t);
    assert_close(at_threshold, 0.25, "exact threshold intensity");
    assert!(!should_emit_smoke(at_threshold, &t), "strictly above 0.25");
    assert!(
        should_emit_smoke(at_threshold + 0.001, &t),
        "above 0.25 emits"
    );
}

#[test]
fn body_lean_pitch_and_rest_follow_vehicle_gd() {
    use starter_kit_racing::vehicle::visuals::{
        body_lean_step, body_lean_target, body_pitch_step, body_pitch_target, body_rest_step,
    };

    let t = Tuning::default();
    assert_close(t.body_lean_gain, 0.2, "Godot 1/5");
    assert_close(t.body_lean_rate, 5.0, "Godot lean rate delta*5");
    assert_close(t.body_pitch_divisor, 6.0, "Godot pitch divisor 6");
    assert_close(t.body_pitch_rate, 10.0, "Godot pitch rate delta*10");

    // Godot: -input.x / 5 * linear_speed = -1 * 0.2 * 0.5 = -0.1.
    let lean_target = body_lean_target(1.0, 0.5, &t);
    assert_close(lean_target, -0.1, "lean target");
    // lerp_angle(0, -0.1, delta*5) with delta=1/60 -> -0.1 * (1/12).
    assert_close(
        body_lean_step(0.0, lean_target, DT, &t),
        -0.1 / 12.0,
        "lean step",
    );

    // Godot: -(speed - acceleration) / 6 = -(0.6 - 0.3) / 6 = -0.05.
    let pitch_target = body_pitch_target(0.6, 0.3, &t);
    assert_close(pitch_target, -0.05, "pitch target");
    // lerp_angle(0, -0.05, delta*10) with delta=1/60 -> -0.05 * (1/6).
    assert_close(
        body_pitch_step(0.0, pitch_target, DT, &t),
        -0.05 / 6.0,
        "pitch step",
    );

    // Godot: vehicle_body.position lerps to (0, 0.2, 0) at delta*5.
    assert_eq!(t.body_rest_offset, Vec3::new(0.0, 0.2, 0.0));
    let rest = body_rest_step(Vec3::new(0.0, 0.4, 0.0), DT, &t);
    assert_close(rest.y, 0.4 - 0.2 / 12.0, "body rest lerp");
}

#[test]
fn wheel_spin_and_front_yaw_follow_vehicle_gd() {
    use starter_kit_racing::vehicle::visuals::{wheel_spin_step, wheel_yaw_step, wheel_yaw_target};

    let t = Tuning::default();
    assert_close(t.wheel_yaw_divisor, 1.5, "Godot -input.x/1.5");
    assert_close(t.wheel_yaw_rate, 10.0, "Godot yaw rate delta*10");

    // Godot: all wheels rotation.x += acceleration (a readout, no delta scaling).
    assert_close(wheel_spin_step(1.0, 0.5, &t), 1.5, "wheel spin accumulates");
    assert_close(wheel_spin_step(0.0, 0.25, &t), 0.25, "wheel spin from rest");

    // Godot: front yaw target -input.x / 1.5 = -0.66667, step delta*10 = 1/6.
    let target = wheel_yaw_target(1.0, &t);
    assert_close(target, -1.0 / 1.5, "front yaw target");
    assert_close(
        wheel_yaw_step(0.0, target, DT, &t),
        (-1.0 / 1.5) / 6.0,
        "front yaw step",
    );
}

#[test]
fn per_style_model_offset_keeps_arcade_parity_and_seats_the_suspension_chassis() {
    use starter_kit_racing::vehicle::ControllerStyle;
    use starter_kit_racing::vehicle::visuals::model_offset_y_for;

    let t = Tuning::default();
    assert_close(
        model_offset_y_for(ControllerStyle::Arcade, &t),
        0.65,
        "arcade Godot offset",
    );
    // Suspension: the M5 measured equilibrium body-centre height above ground (0.395385 in
    // odd/tasks/m5-suspension-controller.md L5), so the GLB root sits on the ground plane.
    assert_close(t.suspension_model_offset_y, 0.3954, "suspension offset");
    assert_close(
        model_offset_y_for(ControllerStyle::Suspension, &t),
        t.suspension_model_offset_y,
        "suspension picks its own offset",
    );
}

#[test]
fn motorcycle_lean_and_fork_yaw_follow_vehicle_motorcycle_gd() {
    use starter_kit_racing::vehicle::visuals::{
        fork_yaw_step, fork_yaw_target, motorcycle_lean_step, motorcycle_lean_target,
    };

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

    // Godot motorcycle: motorcycle.rotation.z -> input.x * linear_speed at delta*3.
    let lean_target = motorcycle_lean_target(1.0, 0.5, &t);
    assert_close(lean_target, 0.5, "motorcycle lean target");
    assert_close(
        motorcycle_lean_step(0.0, lean_target, DT, &t),
        0.5 * 3.0 / 60.0,
        "motorcycle lean step",
    );

    // Godot motorcycle: fork.rotation.y -> -input.x / 1.5 at delta*5.
    let fork_target = fork_yaw_target(1.0, &t);
    assert_close(fork_target, -1.0 / 1.5, "fork yaw target");
    assert_close(
        fork_yaw_step(0.0, fork_target, DT, &t),
        (-1.0 / 1.5) * (5.0 / 60.0),
        "fork yaw step",
    );
}

#[test]
fn smoke_particles_follow_the_js_pool_curves_and_deterministic_jitter() {
    use starter_kit_racing::effects::FxRng;
    use starter_kit_racing::effects::smoke::{
        smoke_damping, smoke_emit_sample, smoke_opacity, smoke_size, smoke_t,
    };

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
    // JS material 0x5E5F6B = (94, 95, 107) / 255.
    assert_close(t.smoke_color.x, 94.0 / 255.0, "smoke color r");
    assert_close(t.smoke_color.y, 95.0 / 255.0, "smoke color g");
    assert_close(t.smoke_color.z, 107.0 / 255.0, "smoke color b");

    // JS: t = 1 - life * INV_MAX_LIFE; opacity = (1 - t) * 0.25; size = initial * (0.5 + t*2.5).
    assert_close(smoke_t(1.25, &t), 0.5, "elapsed t at half life");
    assert_close(smoke_opacity(0.25, &t), 0.1875, "opacity at t=0.25");
    assert_close(smoke_opacity(1.0, &t), 0.0, "opacity at end of life");
    assert_close(smoke_size(0.8, 0.5, &t), 1.4, "size at t=0.5");
    assert_close(smoke_damping(DT, &t), 1.0 - DT, "velocity damping per step");

    // Deterministic seeded jitter (L1): same seed, same sequence; every draw inside its JS range.
    let mut a = FxRng::new(7);
    let mut b = FxRng::new(7);
    for _ in 0..8 {
        let first = smoke_emit_sample(&mut a, &t);
        let second = smoke_emit_sample(&mut b, &t);
        assert_eq!(first, second, "same seed produces the same sample");
        assert!(
            first.position_jitter.x.abs() <= t.smoke_emit_jitter * 0.5,
            "x jitter "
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
    // Different seeds diverge.
    let mut c = FxRng::new(8);
    let mut a = FxRng::new(7);
    assert_ne!(smoke_emit_sample(&mut a, &t), smoke_emit_sample(&mut c, &t));
}

#[test]
fn drift_marks_gate_alpha_and_ribbon_geometry_follow_driftmarks_js() {
    use starter_kit_racing::effects::drift_marks::{
        ground_mark_y, mark_alpha, next_ring_index, ribbon_segment, should_emit_marks,
    };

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
    // JS material 0x111111 = (17, 17, 17) / 255.
    assert_close(t.drift_mark_color.x, 17.0 / 255.0, "mark color r");
    assert_close(t.drift_mark_color.y, 17.0 / 255.0, "mark color g");
    assert_close(t.drift_mark_color.z, 17.0 / 255.0, "mark color b");

    // JS: emit = driftIntensity > 0.5 && |linearSpeed| > 0.15 (both strict).
    assert!(should_emit_marks(0.6, 0.2, &t), "above both gates");
    assert!(should_emit_marks(0.8, -0.2, &t), "abs speed");
    assert!(
        !should_emit_marks(0.5, 0.2, &t),
        "intensity must exceed 0.5"
    );
    assert!(!should_emit_marks(0.8, 0.15, &t), "speed must exceed 0.15");

    // alpha = clamp((intensity - 0.5) / (2.0 - 0.5), 0, 1).
    assert_close(mark_alpha(0.5, &t), 0.0, "alpha at min");
    assert_close(mark_alpha(1.25, &t), 0.5, "alpha at mid intensity");
    assert_close(mark_alpha(2.0, &t), 1.0, "alpha at max");
    assert_close(mark_alpha(3.0, &t), 1.0, "alpha clamps above max");
    assert_close(mark_alpha(0.2, &t), 0.0, "alpha clamps below min");

    // groundY = ground + 0.05.
    assert_close(ground_mark_y(0.0, &t), 0.05, "mark height above ground");

    // Ribbon segment: side vector (dir.z, 0, -dir.x) * WIDTH over a 1 m straight segment.
    let prev = Vec3::new(0.0, 0.05, 0.0);
    let current = Vec3::new(1.0, 0.05, 0.0);
    let segment = ribbon_segment(prev, current, 1.25, &t).expect("1 m segment is long enough");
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

    // JS skips segments shorter than MIN_SEGMENT_LENGTH (strict): 0.01 m skipped, 0.02 m kept.
    let short = Vec3::new(0.0, 0.05, 0.01);
    assert!(
        ribbon_segment(prev, short, 1.0, &t).is_none(),
        "skip short segment"
    );
    let exact = Vec3::new(0.02, 0.05, 0.0);
    assert!(
        ribbon_segment(prev, exact, 1.0, &t).is_some(),
        "0.02 m is not shorter than 0.02"
    );
    assert!(
        ribbon_segment(prev, prev, 1.0, &t).is_none(),
        "degenerate segment skipped"
    );

    // Ring buffer wraps at MAX_SEGMENTS.
    assert_eq!(next_ring_index(0, &t), 1);
    assert_eq!(next_ring_index(4095, &t), 0);
}

#[test]
fn audio_tuning_holds_the_godot_and_js_audio_numbers() {
    let t = Tuning::default();
    // Godot vehicle.gd:149-160 engine remaps.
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
    // Godot vehicle.gd:163-176 skid remaps.
    assert_close(t.skid_volume_db_min, -10.0, "skid volume db min");
    assert_close(t.skid_volume_db_max, 0.0, "skid volume db max");
    assert_close(t.skid_volume_db_off, -80.0, "skid volume db off");
    assert_close(t.skid_volume_rate, 10.0, "skid volume rate");
    assert_close(t.skid_intensity_max, 2.0, "skid intensity max");
    assert_close(t.skid_pitch_min, 1.0, "skid pitch min");
    assert_close(t.skid_pitch_max, 3.0, "skid pitch max");
    assert_close(t.skid_pitch_rate, 0.1, "skid pitch rate");
    // Godot vehicle.gd:187-196 impact remap.
    assert_close(t.impact_max_velocity, 6.0, "impact max velocity");
    assert_close(t.impact_volume_db_min, -20.0, "impact volume db min");
    assert_close(t.impact_volume_db_max, 0.0, "impact volume db max");
    // JS Audio.js 3-gear model constants.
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
    // JS ImpactSound.js constants.
    assert_close(t.impact_duration, 0.6, "impact duration");
    assert_close(t.impact_hard_velocity, 2.5, "impact hard velocity");
    assert_close(t.impact_hardness_soft, 0.4, "impact hardness soft");
    assert_close(t.impact_hardness_hard, 1.0, "impact hardness hard");
    assert_eq!(t.impact_variations, 3, "impact variations");
    assert_close(t.impact_normalize_peak, 0.9, "impact normalize peak");
    // Audible gate.
    assert_close(t.audio_max_distance, 60.0, "audio max distance");
}

#[test]
fn audio_engine_remaps_follow_vehicle_gd() {
    let t = Tuning::default();
    // speed_factor = clamp(|speed|, 0, 1); throttle_factor = clamp(|throttle|, 0, 1).
    assert_close(engine_throttle_factor(0.4), 0.4, "throttle factor");
    assert_close(
        engine_throttle_factor(-0.6),
        0.6,
        "throttle factor uses abs",
    );
    assert_close(engine_throttle_factor(2.0), 1.0, "throttle factor clamps");

    // remap(speed + throttle * 0.5, 0, 1.5, -15, -5).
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
    // Volume step: lerp(volume_db, target, delta * 5).
    assert_close(
        engine_volume_db_step(-15.0, -5.0, DT, &t),
        -14.166_667,
        "engine volume step",
    );

    // pitch target: remap(speed_factor, 0, 1, 0.5, 3) + 0.2 if throttle_factor > 0.1.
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
    // Pitch step: lerp(pitch, target, delta * 2).
    assert_close(
        engine_pitch_step(0.5, 3.0, DT, &t),
        0.583_333_3,
        "engine pitch step",
    );
}

#[test]
fn audio_skid_and_impact_remaps_follow_vehicle_gd() {
    let t = Tuning::default();
    // Skid gate: drift_intensity > 0.25 (strict; tuning.drift_threshold).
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
    // remap(clamp(intensity, 0.25, 2.0), 0.25, 2.0, -10, 0).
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
    // Skid volume step: lerp(volume_db, target, delta * 10).
    assert_close(
        skid_volume_db_step(-80.0, 0.0, DT, &t),
        -66.666_664,
        "skid volume step",
    );
    // Skid pitch target: clamp(|speed|, 1, 3); step: lerp(pitch, target, 0.1).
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

    // Impact: clamp(remap(relative_speed, 0, 6, -20, 0), -20, 0), one-shot.
    assert_close(impact_volume_db(0.0, &t), -20.0, "impact at rest");
    assert_close(impact_volume_db(3.0, &t), -10.0, "impact mid speed");
    assert_close(impact_volume_db(6.0, &t), 0.0, "impact ceiling");
    assert_close(impact_volume_db(9.0, &t), 0.0, "impact clamps above 6");
    assert_close(impact_volume_db(-1.0, &t), -20.0, "impact clamps below 0");

    // Volume conversion and the off-screen gate.
    assert_close(db_to_linear(0.0), 1.0, "0 dB is unity");
    assert_close(db_to_linear(-20.0), 0.1, "-20 dB");
    assert_close(db_to_linear(-15.0), 0.177_827_9, "-15 dB");
    assert_close(db_to_linear(-5.0), 0.562_341_3, "-5 dB");
    assert_close(remap(0.75, 0.0, 1.5, 0.06, 0.3), 0.18, "generic remap");
    assert!(is_audible(0.0, &t), "at the listener is audible");
    assert!(is_audible(60.0, &t), "at the max distance is audible");
    assert!(!is_audible(60.001, &t), "beyond max distance is off-screen");
    assert!(!is_audible(120.0, &t), "far away is off-screen");
}

#[test]
fn audio_engine_gear_model_follows_the_js_three_gear_curve() {
    let t = Tuning::default();
    assert_close(gear_model_load(0.7), 0.7, "load is forward throttle");
    assert_close(gear_model_load(-0.5), 0.0, "brake or reverse is no load");
    assert_close(gear_model_load(1.5), 1.0, "load clamps");

    // Audio.js constructor state: rpm 0, gear 0, cooldown 0.
    let initial = GearModel::default();
    assert_close(initial.rpm, 0.0, "initial rpm");
    assert_eq!(initial.gear, 0, "initial gear");
    assert_close(initial.shift_cooldown, 0.0, "initial cooldown");

    // Rising rate = rise_rate * (0.3 + load): speed 0.5, throttle 0, gear 0.
    // inGear = clamp((0.5 - 0) / (1/3), 0, 1) = 1; target = 1 * 0.85 + 0 = 0.85.
    // rate = 4 * 0.3 = 1.2; t = min(1, dt * 1.2) = 0.02; rpm = 0 + 0.85 * 0.02.
    let mut model = GearModel::default();
    step_gear_model(&mut model, DT, 0.5, 0.0, &t);
    assert_close(model.rpm, 0.017, "gear model rpm after one rising step");
    assert_eq!(model.gear, 0);

    // Falling rate = fall_rate: speed 0 with rpm 0.5.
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

    // Full throttle at full speed climbs through the gears and saturates at the top gear.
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

    // Decelerating from the top gear downshifts through the gears back to the bottom.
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

    // Upshift only fires with load > 0.1 (0.92 rpm, gear 0, no load): stays in gear.
    let mut model = GearModel {
        rpm: 0.95,
        gear: 0,
        shift_cooldown: 0.0,
    };
    step_gear_model(&mut model, DT, 1.0, 0.0, &t);
    assert_eq!(model.gear, 0, "no upshift without load");

    // Downshift fires when rpm < 0.35 and gear > 0: gear 1 -> 0, rpm reset to 0.78.
    let mut model = GearModel {
        rpm: 0.30,
        gear: 1,
        shift_cooldown: 0.0,
    };
    step_gear_model(&mut model, DT, 0.0, 0.0, &t);
    assert_eq!(model.gear, 0, "downshift at low rpm");
    assert_close(model.rpm, 0.78, "downshift resets rpm to 0.78");
    assert_close(model.shift_cooldown, 0.35, "downshift starts the cooldown");

    // Shift cooldown blocks shifts.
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

    // Synth RPM maps the 0..1 gear-model rpm into the synth range, load is cut while shifting.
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

    // Synth gain target: remap(absSpeed + load * 0.5, 0, 1.5, 0.06, 0.3), time constant 0.08.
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
