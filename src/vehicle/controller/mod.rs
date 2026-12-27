//! Controller seam: driving styles share the `physics::*` services and `VehicleState`.
//!
//! Both styles are our own code on top of the linked backend, so the choice is a runtime value
//! (plan §3.2). The style also picks the body shape: the arcade sphere or the measured suspension
//! chassis cuboid (`BodyShape` in `BodyConfig`, plan §7).

use crate::config::Tuning;
use crate::game::Game;
use crate::math::{Quat, Vec3};
use crate::physics::{BodyConfig, BodyHandle, BodyShape, PhysicsWorld, VEHICLE_LAYER};
use crate::vehicle::{GroundRay, VehicleState};

pub mod arcade;
pub mod suspension;

/// Which driving style is active. Both styles are our own code on top of the linked backend,
/// so the choice is a runtime value (plan §3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControllerStyle {
    /// Godot/JS sphere-drive parity (default).
    #[default]
    Arcade,
    /// Realistic raycast suspension controller (plan §4.2).
    Suspension,
}

/// Runs the driving controller selected by `game.controller_style` for one fixed tick
/// (plan §3.3: the ordered fixed tick calls this after input sampling and before physics step).
pub fn drive(game: &mut Game) {
    match game.controller_style {
        ControllerStyle::Arcade => arcade::drive(game),
        ControllerStyle::Suspension => suspension::drive(game),
    }
}

/// Surface-normal alignment of the model's up vector.
///
/// Godot `vehicle.gd`: `if normal.dot(vehicle_model.global_basis.y) > 0.5:` then
/// `vehicle_model.global_transform = ...interpolate_with(align_with_y(...), 0.2).orthonormalized()`.
/// The 0.2-weighted quaternion slerp of the model basis reduces, for the up axis, to rotating
/// `up` toward `ground_normal` by `alignment_weight` of the angle between them. Outside the
/// strict gate the up vector is returned unchanged.
pub fn align_up_step(up: Vec3, ground_normal: Vec3, tuning: &Tuning) -> Vec3 {
    let dot = ground_normal.dot(up);
    if dot <= tuning.alignment_gate {
        return up;
    }
    let angle = dot.clamp(-1.0, 1.0).acos();
    let axis = up.cross(ground_normal);
    if axis.length_squared() < 1e-12 {
        // Parallel already: nothing to slerp, keep the hit normal.
        return ground_normal.normalize_or_zero();
    }
    let rotation = Quat::from_axis_angle(axis.normalize(), angle * tuning.alignment_weight);
    (rotation * up).normalize()
}

/// Body description for a controller style (plan §3.4, §4.2, §7).
///
/// Both styles share the Godot mass, gravity scale, damping and collision layer; the style picks
/// the shape and the collider damping/friction: the arcade sphere keeps the Godot sphere values
/// (friction 5, angular damping 4.0), the suspension chassis is the measured cuboid with its own
/// angular damping 2.0 and no collider grip (traction comes from the suspension model).
pub fn body_config(style: ControllerStyle, tuning: &Tuning) -> BodyConfig {
    let (shape, friction, angular_damping) = match style {
        ControllerStyle::Arcade => (
            BodyShape::Sphere {
                radius: tuning.sphere_radius,
            },
            tuning.body_friction,
            tuning.body_angular_damping,
        ),
        ControllerStyle::Suspension => (
            BodyShape::Cuboid {
                half_extents: tuning.chassis_half_extents,
            },
            tuning.chassis_friction,
            tuning.chassis_angular_damping,
        ),
    };
    BodyConfig {
        shape,
        mass: tuning.body_mass,
        friction,
        restitution: tuning.body_restitution,
        gravity_scale: tuning.body_gravity_scale,
        linear_damping: tuning.body_linear_damping,
        angular_damping,
        ccd: tuning.body_ccd,
        layer: VEHICLE_LAYER,
    }
}

/// Ground probe description from `tuning`: Godot probes `(0, 0.5, 0)` downward for 1.2 m.
pub fn ground_ray_for(tuning: &Tuning) -> GroundRay {
    GroundRay {
        origin: tuning.ground_ray_origin,
        dir: Vec3::NEG_Y,
        max: tuning.ground_ray_length,
    }
}

/// Creates the vehicle body for `style` at `position` through the physics contract.
///
/// Shared by [`Game::new`] and [`spawn_vehicle_body`]; the body is spawned with the per-style
/// [`body_config`] and moved to `position`.
pub(crate) fn spawn_body(
    physics: &mut PhysicsWorld,
    tuning: &Tuning,
    style: ControllerStyle,
    position: Vec3,
) -> BodyHandle {
    let body = physics.spawn_body(body_config(style, tuning));
    physics.set_body_position(body, position);
    body
}

/// Spawns the vehicle body for `style` at `position` and attaches the shared R2 contract state to
/// `game` (body handle, controller style, ground ray and default `VehicleState`).
pub fn spawn_vehicle_body(game: &mut Game, style: ControllerStyle, position: Vec3) -> BodyHandle {
    let body = spawn_body(&mut game.physics, &game.tuning, style, position);
    game.body = body;
    game.controller_style = style;
    game.vehicle_state = VehicleState::default();
    game.ground_ray = ground_ray_for(&game.tuning);
    body
}

/// Runtime controller-style switch: rebuilds the vehicle body in place without a restart.
///
/// A style change needs a different body shape (sphere vs chassis cuboid). This reads the
/// current body pose, retires the old body through the physics contract (so its collider leaves
/// the world), spawns the replacement body for `style` at the same position and orientation, and
/// attaches the fresh contract state to `game`. Does nothing while the style matches.
pub fn switch_controller_style(game: &mut Game, style: ControllerStyle) {
    if style == game.controller_style {
        return;
    }
    let current = game.physics.body_transform(game.body);
    game.physics.remove_body(game.body);
    let body = spawn_body(&mut game.physics, &game.tuning, style, current.translation);
    game.physics.set_body_rotation(body, current.rotation);
    game.body = body;
    game.controller_style = style;
    game.vehicle_state = VehicleState::default();
    game.ground_ray = ground_ray_for(&game.tuning);
}
