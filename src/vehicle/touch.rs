//! Touch world-direction to relative vehicle control (`js/Vehicle.js` touch auto-gas, M8).

use bevy::prelude::*;

use crate::input::TouchStick;
use crate::vehicle::{VehicleInput, VehicleState};

/// Converts a touch world direction into relative control for `forward` (JS `Vehicle.js`
/// cross-product steering and touch auto-gas).
///
/// The horizontal part of `forward` is normalised (falling back to +Z when zero); steering uses
/// the JS cross product clamped to [-1, 1]; throttle is +1 in the forward hemisphere and -1
/// behind it so brake/reverse is reachable from touch.
pub fn touch_control(forward: Vec3, world_dir: Vec2) -> VehicleInput {
    let horizontal = Vec3::new(forward.x, 0.0, forward.z);
    let forward = if horizontal.length_squared() == 0.0 {
        Vec3::Z
    } else {
        horizontal.normalize()
    };
    let desired = Vec3::new(world_dir.x, 0.0, world_dir.y);
    let cross = forward.x * desired.z - forward.z * desired.x;
    let steer = (-cross * 2.0).clamp(-1.0, 1.0);
    let throttle = if forward.dot(desired) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    VehicleInput { throttle, steer }
}

/// Bevy system: while the touch stick has a world direction outside its deadzone and a vehicle
/// state exists, overwrite `VehicleInput` with touch relative control and auto-gas.
///
/// `heading` 0 forward matches the vehicle model basis (`(sin heading, 0, cos heading)`); the JS
/// container slerp is outside this controller seam.
pub fn apply_touch_auto_gas(
    stick: Res<TouchStick>,
    states: Query<&VehicleState>,
    mut input: ResMut<VehicleInput>,
) {
    let Some(world_dir) = stick.world_direction() else {
        return;
    };
    let Some(state) = states.iter().next() else {
        return;
    };
    let forward = Vec3::new(state.heading.sin(), 0.0, state.heading.cos());
    *input = touch_control(forward, world_dir);
}
