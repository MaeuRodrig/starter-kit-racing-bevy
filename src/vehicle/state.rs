//! Vehicle state as pure data: no physics type, no engine handle.

use bevy::prelude::*;

/// Driving input for the current fixed step (Godot `input.x` steer, `input.z` throttle).
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq)]
pub struct VehicleInput {
    /// Forward (+) / brake-reverse (-) plan input, range -1..=1.
    pub throttle: f32,
    /// Right (+) / left (-) steering input, range -1..=1.
    pub steer: f32,
}

/// Observable vehicle state shared by both controller styles (plan §3.3, §4.2).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct VehicleState {
    /// Godot `linear_speed`: plan-speed state, converges to the throttle target.
    pub speed: f32,
    /// Godot `acceleration`: smoothed speed readout for visuals and audio.
    pub acceleration: f32,
    /// Godot `angular_speed`: smoothed yaw rate of the vehicle model, rad/s.
    pub steer: f32,
    /// Whether the ground ray currently hits the ground.
    pub grounded: bool,
    /// Yaw of the vehicle model, radians (Godot `vehicle_model.rotate_y`); the drive axis
    /// (`vehicle_model.basis.x`) is derived from it.
    pub heading: f32,
    /// World-space up vector of the vehicle model: the ground normal the model is aligned to
    /// (Godot `vehicle_model.global_basis.y`, rotated 20 % toward the hit normal per step
    /// while `normal·up > 0.5`). Starts at world up.
    pub up: Vec3,
    /// Local offset of the body child node (Godot `vehicle_body.position`): spawn value is the
    /// GLB `body` node translation (0, 0.4, 0); the landing edge resets it to (0, 0.1, 0)
    /// (`Tuning::landing_body_offset`).
    pub body_offset: Vec3,
}

impl Default for VehicleState {
    fn default() -> Self {
        Self {
            speed: 0.0,
            acceleration: 0.0,
            steer: 0.0,
            grounded: false,
            heading: 0.0,
            up: Vec3::Y,
            body_offset: Vec3::new(0.0, 0.4, 0.0),
        }
    }
}
