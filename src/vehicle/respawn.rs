//! Fall-below-track respawn: JS reference parity (`origin/kit-Racing-js/js/Vehicle.js:192-209`).
//!
//! Uses only the `physics::*` contract services and plain state, so it works for either
//! controller style and the linked backend.

use crate::config::Tuning;
use crate::game::Game;
use crate::math::Vec3;
use crate::track::VEHICLE_SPAWN;
use crate::vehicle::VehicleState;

/// World position a fallen vehicle is returned to (JS `[3.5, 0.5, 5]`, the Godot spawn point).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RespawnPoint(pub Vec3);

impl Default for RespawnPoint {
    fn default() -> Self {
        Self(VEHICLE_SPAWN)
    }
}

/// Whether a body position is below the track: JS `this.spherePos.y < -10` (strict).
pub fn below_track(position: Vec3, tuning: &Tuning) -> bool {
    position.y < tuning.respawn_below_y
}

/// Plain fixed-step update: returns a fallen vehicle to the respawn point with zeroed
/// velocities and a reset `VehicleState` (JS: set position, zero linear and angular velocity,
/// `linearSpeed = angularSpeed = acceleration = 0`, rotate the container back to identity).
///
/// Runs after the driving controllers of the same fixed step so their writes are reset too.
pub fn update(game: &mut Game) {
    let tuning = game.tuning;
    let point = game.respawn_point;
    let body = game.body;

    let position = game.physics.body_transform(body).translation;
    if !below_track(position, &tuning) {
        return;
    }

    game.physics.set_body_position(body, point.0);
    game.physics.write_linear_velocity(body, Vec3::ZERO);
    game.physics.write_angular_velocity(body, Vec3::ZERO);
    game.vehicle_state = VehicleState::default();
}
