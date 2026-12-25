//! Controller seam: driving styles share the `physics::*` services and `VehicleState`.
//!
//! Both styles are our own code on top of the linked backend, so the choice is a runtime
//! resource (plan §3.0, §3.2). The style also picks the body shape: the arcade sphere or the
//! measured suspension chassis cuboid (`BodyShape` in `BodyConfig`, plan §7).

use bevy::prelude::*;

use crate::config::Tuning;
use crate::physics::{self, BodyConfig, BodyShape, VEHICLE_LAYER, VehicleVisualTransform};
use crate::vehicle::{GroundRay, Vehicle, VehicleBody, VehicleState};

pub mod arcade;
pub mod suspension;

/// Which driving style is active. Both styles are our own code on top of the linked backend,
/// so the choice is a runtime resource (plan §3.0, §3.2).
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControllerStyle {
    /// Godot/JS sphere-drive parity (default).
    #[default]
    Arcade,
    /// Realistic raycast suspension controller (plan §4.2).
    Suspension,
}

/// Marker on the vehicle body entity recording which controller style owns it.
///
/// The style switch compares this marker with the `ControllerStyle` resource: only a real
/// change rebuilds the body, and an untouched style leaves the entity alone.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActiveController(pub ControllerStyle);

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

/// Spawns the vehicle body for `style` at `position` with the shared contract components.
///
/// Shared by the app scene and the style switch, so both styles always carry the same
/// `VehicleBody` / `VehicleState` / `GroundRay` / `VehicleVisualTransform` vocabulary (plan §3.3).
pub fn spawn_vehicle_body(world: &mut World, style: ControllerStyle, position: Vec3) -> Entity {
    let tuning = *world.resource::<Tuning>();
    let body = physics::spawn_body(world, body_config(style, &tuning));
    physics::set_body_position(world, body, position);
    world.entity_mut(body).insert((
        Vehicle,
        VehicleBody,
        GroundRay {
            origin: tuning.ground_ray_origin,
            dir: Dir3::NEG_Y,
            max: tuning.ground_ray_length,
        },
        VehicleState::default(),
        VehicleVisualTransform::default(),
        ActiveController(style),
    ));
    body
}

/// What a runtime style switch carries across the two fixed steps it takes to rebuild the body.
///
/// A backend may remove a despawned body's collider only at the end of the frame (the rapier backend
/// removes it in `Update`, after the fixed step), so spawning the replacement next to the retiring
/// body would make the two colliders overlap and shove the new chassis for one step. The switch
/// therefore despawns on one fixed step and spawns the replacement on the next, after the old
/// collider is gone. The placeholder mesh handles travel with it.
#[derive(Resource)]
struct PendingVehicleBody {
    position: Vec3,
    rotation: Quat,
    mesh: Option<Mesh3d>,
    material: Option<MeshMaterial3d<StandardMaterial>>,
}

/// Fixed-step system: rebuilds the vehicle body when the `ControllerStyle` resource changes.
///
/// The two styles need different body shapes (sphere vs chassis cuboid), so a runtime switch
/// despawns the body and spawns the new one at the same place and orientation, carrying the
/// placeholder mesh handles along. It runs in two phases across consecutive fixed steps (despawn,
/// then spawn), see [`PendingVehicleBody`]. Headless tests have no mesh components and skip them.
/// Runs before the controllers in `PhysicsStepSet::PreStep` so the new body is driven the same
/// step it appears. Does nothing while the style matches the body's `ActiveController` marker.
pub fn apply_style_switch(world: &mut World) {
    let style = *world.resource::<ControllerStyle>();

    // Second phase: the old body is gone from the engine's world; build the replacement.
    if let Some(pending) = world.remove_resource::<PendingVehicleBody>() {
        let rebuilt = spawn_vehicle_body(world, style, pending.position);
        physics::set_body_rotation(world, rebuilt, pending.rotation);
        if let Some(mesh) = pending.mesh {
            world.entity_mut(rebuilt).insert(mesh);
        }
        if let Some(material) = pending.material {
            world.entity_mut(rebuilt).insert(material);
        }
        return;
    }

    let Some(body) = world
        .query_filtered::<Entity, With<VehicleBody>>()
        .iter(world)
        .next()
    else {
        return;
    };
    if world.get::<ActiveController>(body) == Some(&ActiveController(style)) {
        return;
    }

    // First phase: retire the current body and remember what the replacement needs.
    let (position, rotation) = world
        .get::<Transform>(body)
        .map(|t| (t.translation, t.rotation))
        .unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    let mesh = world.get::<Mesh3d>(body).cloned();
    let material = world.get::<MeshMaterial3d<StandardMaterial>>(body).cloned();
    let _ = world.despawn(body);
    world.insert_resource(PendingVehicleBody {
        position,
        rotation,
        mesh,
        material,
    });
}
