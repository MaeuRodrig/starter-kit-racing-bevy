//! Arcade controller: Godot `scripts/vehicle.gd` sphere-drive parity.
//!
//! Drives the body only through the `physics::*` contract and reports through `VehicleState`.
//! The pure functions below hold every formula so they are testable without an engine
//! (`tests/math.rs`).

use crate::config::Tuning;
use crate::game::Game;
use crate::math::{Quat, Vec3};
use crate::vehicle::{VehicleState, model_basis};

pub use super::align_up_step;

/// Godot `lerp(from, to, weight)`: `from + (to - from) * weight`, weight unclamped like Godot.
pub fn lerp(from: f32, to: f32, weight: f32) -> f32 {
    from + (to - from) * weight
}

/// Godot `sign(value)`: -1, 0 or +1, with `sign(0) == 0`.
///
/// Rust's `f32::signum` is not the same function: it returns 1.0 for `+0.0`, which would turn
/// "no speed yet" into "moving forward".
pub fn godot_sign(value: f32) -> f32 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Direction sign used by `vehicle.gd`: moving direction, else throttle sign past 0.1, else +1.
pub fn drive_direction(speed: f32, throttle: f32) -> f32 {
    let sign = godot_sign(speed);
    if sign != 0.0 {
        sign
    } else if throttle.abs() > 0.1 {
        godot_sign(throttle)
    } else {
        1.0
    }
}

/// Steering grip: `clamp(|speed|, 0.2, 1.0)`, so steering scales with speed.
pub fn steering_grip(speed: f32, tuning: &Tuning) -> f32 {
    speed
        .abs()
        .clamp(tuning.steering_grip_min, tuning.steering_grip_max)
}

/// Steering target yaw rate: `-input.x * grip * 4 * direction`.
pub fn steering_target(steer_input: f32, speed: f32, throttle: f32, tuning: &Tuning) -> f32 {
    -steer_input
        * steering_grip(speed, tuning)
        * tuning.steering_gain
        * drive_direction(speed, throttle)
}

/// Smooths the yaw rate toward its target: `lerp(steer, target, delta * 4)`.
pub fn steer_step(steer: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp(steer, target, delta * tuning.steering_smoothing)
}

/// Speed state after one step: brake to zero, reverse toward half throttle, else accelerate.
pub fn speed_step(speed: f32, throttle: f32, delta: f32, tuning: &Tuning) -> f32 {
    if throttle < 0.0 && speed > 0.01 {
        lerp(speed, 0.0, delta * tuning.brake_rate)
    } else if throttle < 0.0 {
        lerp(
            speed,
            throttle / tuning.reverse_divisor,
            delta * tuning.reverse_rate,
        )
    } else {
        lerp(speed, throttle, delta * tuning.acceleration_rate)
    }
}

/// Smoothed acceleration readout: `lerp(acc, speed + |ω·speed| / 100, delta * 1)`.
pub fn acceleration_step(
    acceleration: f32,
    speed: f32,
    angular_speed_length: f32,
    delta: f32,
    tuning: &Tuning,
) -> f32 {
    let readout = speed + (angular_speed_length * speed).abs() / tuning.readout_divisor;
    lerp(acceleration, readout, delta * tuning.acceleration_smoothing)
}

/// Right-hand drive axis of the vehicle model: `rotation_y(heading) * basis.x`.
pub fn drive_axis(heading: f32) -> Vec3 {
    Quat::from_rotation_y(heading) * Vec3::X
}

/// Drive torque axis: the aligned model basis's right axis (`vehicle_model.basis.x`), which on
/// flat ground equals [`drive_axis`].
pub fn drive_torque_axis(heading: f32, up: Vec3) -> Vec3 {
    model_basis(heading, up) * Vec3::X
}

/// Angular velocity added per step: `basis.x * (speed * 100) * delta`.
pub fn drive_angular_increment(speed: f32, delta: f32, tuning: &Tuning) -> Vec3 {
    drive_axis(0.0) * (speed * tuning.drive_torque) * delta
}

/// Body child offset after a step: Godot's landing edge (`!colliding` -> `is_colliding()`) rewrites
/// `vehicle_body.position = Vector3(0, 0.1, 0)` ("Bounce"); every other frame keeps the offset.
pub fn landing_body_offset(
    grounded: bool,
    was_grounded: bool,
    current: Vec3,
    tuning: &Tuning,
) -> Vec3 {
    if grounded && !was_grounded {
        tuning.landing_body_offset
    } else {
        current
    }
}

/// Plain fixed-step update: one arcade step for the vehicle body in `game`.
pub fn drive(game: &mut Game) {
    let tuning = game.tuning;
    let delta = game.fixed_dt();
    let input = game.input;
    let body = game.body;
    let state = game.vehicle_state;
    let ground_ray = game.ground_ray;
    let position = game.physics.body_transform(body).translation;

    // Godot `handle_input`: input is only read while the ground ray is colliding.
    let hit = game.physics.probe_ray(
        position + ground_ray.origin,
        ground_ray.dir,
        ground_ray.max,
        body,
    );
    let grounded = hit.is_some();
    // The landing edge is the Godot `!colliding` -> `is_colliding()` transition: that frame
    // clears the throttle (`input.z = 0`) and resets the body child offset.
    let just_landed = grounded && !state.grounded;
    let (throttle, steer_input) = if grounded {
        (input.throttle, input.steer)
    } else {
        (0.0, 0.0)
    };
    let throttle = if just_landed { 0.0 } else { throttle };
    // Ground alignment: only a probe hit carries a surface normal, and the gate is strict.
    let up = match hit {
        Some(hit) => align_up_step(state.up, hit.normal, &tuning),
        None => state.up,
    };
    let body_offset = landing_body_offset(grounded, state.grounded, state.body_offset, &tuning);

    let steering_target = steering_target(steer_input, state.speed, throttle, &tuning);
    let steer = steer_step(state.steer, steering_target, delta, &tuning);
    let heading = state.heading + steer * delta;

    let speed = speed_step(state.speed, throttle, delta, &tuning);

    let velocity = game.physics.read_velocity(body);
    let acceleration = acceleration_step(
        state.acceleration,
        speed,
        velocity.angular.length(),
        delta,
        &tuning,
    );

    // `sphere.angular_velocity += vehicle_model.basis.x * (linear_speed * 100) * delta`
    let increment = drive_torque_axis(heading, up) * (speed * tuning.drive_torque) * delta;
    game.physics
        .write_angular_velocity(body, velocity.angular + increment);

    game.vehicle_state = VehicleState {
        speed,
        acceleration,
        steer,
        grounded,
        heading,
        up,
        body_offset,
    };
}
