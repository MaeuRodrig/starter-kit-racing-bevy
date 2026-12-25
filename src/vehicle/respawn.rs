//! Fall-below-track respawn: JS reference parity (`origin/kit-Racing-js/js/Vehicle.js:192-209`).
//!
//! Uses only the `physics::*` contract services and plain state, so it works for either
//! controller style and the linked backend.

use bevy::prelude::*;

use crate::config::Tuning;
use crate::physics;
use crate::vehicle::{VehicleBody, VehicleState};

/// World position a fallen vehicle is returned to (JS `[3.5, 0.5, 5]`, the Godot spawn point).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct RespawnPoint(pub Vec3);

impl Default for RespawnPoint {
    fn default() -> Self {
        Self(crate::track::VEHICLE_SPAWN)
    }
}

/// Whether a body position is below the track: JS `this.spherePos.y < -10` (strict).
pub fn below_track(position: Vec3, tuning: &Tuning) -> bool {
    position.y < tuning.respawn_below_y
}

/// Exclusive fixed-step system: returns a fallen vehicle to the respawn point with zeroed
/// velocities and a reset `VehicleState` (JS: set position, zero linear and angular velocity,
/// `linearSpeed = angularSpeed = acceleration = 0`, rotate the container back to identity).
///
/// Runs after the driving controllers of the same fixed step so their writes are reset too.
pub fn respawn_step(world: &mut World) {
    let tuning = *world.resource::<Tuning>();
    let point = *world.resource::<RespawnPoint>();

    let fallen = world
        .query_filtered::<(Entity, &Transform), With<VehicleBody>>()
        .iter(world)
        .find(|(_, transform)| below_track(transform.translation, &tuning))
        .map(|(entity, _)| entity);

    let Some(body) = fallen else {
        return;
    };

    physics::set_body_position(world, body, point.0);
    physics::write_linear_velocity(world, body, Vec3::ZERO);
    physics::write_angular_velocity(world, body, Vec3::ZERO);
    if let Some(mut state) = world.get_mut::<VehicleState>(body) {
        *state = VehicleState::default();
    }
}
