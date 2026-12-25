//! Vehicle variant deltas behind marker components (plan §3.0 OCP, §3.1).
//!
//! The truck and the motorcycle share the presentation systems in [`super::visuals`]; the
//! variant differences are carried by marker components and gated systems, never by an
//! `if variant == ...` check inside a shared system. The only variant decision is at spawn
//! time in [`spawn_vehicle_model`], which inserts the matching markers on the GLB root.

use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

use crate::config::Tuning;
use crate::scene_assets::{AssetHandles, VEHICLE_ROOT_SCALE};
use crate::vehicle::visuals::{
    fork_yaw_step, fork_yaw_target, motorcycle_lean_step, motorcycle_lean_target,
};
use crate::vehicle::{VehicleBody, VehicleInput, VehicleModel, VehicleState};

/// Motorcycle model roots carrying [`SingleTrail`], [`VehicleModel`] and the stored lean state.
type MotorcycleModels<'w, 's> = Query<
    'w,
    's,
    (&'static mut MotorcycleLean, &'static mut Transform),
    (With<SingleTrail>, With<VehicleModel>),
>;

/// Vehicle variant selected when the model is spawned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VehicleVariant {
    /// Default truck (`vehicle-truck-yellow.glb`).
    #[default]
    Truck,
    /// Motorcycle (`vehicle-motorcycle.glb`): fork steering, model lean, one smoke trail.
    Motorcycle,
}

impl VehicleVariant {
    /// GLB model stem used as the [`AssetHandles::models`] key (plan §3.3, S8).
    pub fn model_name(self) -> &'static str {
        match self {
            Self::Truck => "vehicle-truck-yellow",
            Self::Motorcycle => "vehicle-motorcycle",
        }
    }
}

/// Fork node marker carrying the fork steering yaw state (`fork.rotation.y` in
/// `vehicle-motorcycle.gd:35`).
///
/// The marker is attached to the GLB `fork` node; the state lives on the marker so the gated
/// [`fork_yaw`] system stays the single writer of the fork rotation.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct Fork {
    pub yaw: f32,
}

/// Motorcycle model-root marker: gates the motorcycle lean ([`motorcycle_lean`]) and reserves
/// the single smoke trail (`vehicle-motorcycle.gd`, plan §4.1).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SingleTrail;

/// Motorcycle body-node marker: the body child tilts pitch-only (`vehicle-motorcycle.gd:30`)
/// instead of the truck `Rx(pitch) * Rz(lean)` roll.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MotorcycleBody;

/// Stored motorcycle model lean angle (`motorcycle.rotation.z`), eased toward
/// `input.x * linear_speed` at `delta * 3` (`vehicle-motorcycle.gd:26`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct MotorcycleLean {
    pub angle: f32,
}

/// Spawns the variant's GLB scene root ([`VehicleModel`]) at scale `VEHICLE_ROOT_SCALE`, or
/// returns `None` when `handles` has no handle for the variant's model. The motorcycle root
/// additionally receives [`SingleTrail`] and [`MotorcycleLean::default()`]; the shared systems
/// then propagate the variant behaviour to the GLB children by marker components.
pub fn spawn_vehicle_model(
    world: &mut World,
    handles: &AssetHandles,
    variant: VehicleVariant,
) -> Option<Entity> {
    let scene = handles.model(variant.model_name())?;
    let mut root = world.spawn((
        WorldAssetRoot(scene.clone()),
        Transform::from_scale(Vec3::splat(VEHICLE_ROOT_SCALE)),
        VehicleModel,
    ));
    if variant == VehicleVariant::Motorcycle {
        root.insert((SingleTrail, MotorcycleLean::default()));
    }
    Some(root.id())
}

/// Motorcycle lean: eases the model root's lean angle with
/// [`motorcycle_lean_step`](crate::vehicle::visuals::motorcycle_lean_step) and applies it on top
/// of the base model basis as `base * Rz(lean)`.
///
/// Runs after [`sync_vehicle_model`](crate::vehicle::visuals::sync_vehicle_model), which rewrites
/// the root rotation from the body pose every frame, so the lean never accumulates across frames.
/// Marker-gated to [`SingleTrail`] roots carrying a [`MotorcycleLean`] state.
pub fn motorcycle_lean(
    time: Res<Time>,
    tuning: Res<Tuning>,
    input: Res<VehicleInput>,
    bodies: Query<&VehicleState, With<VehicleBody>>,
    mut models: MotorcycleModels<'_, '_>,
) {
    let Ok(state) = bodies.single() else {
        return;
    };
    let delta = time.delta_secs();
    let target = motorcycle_lean_target(input.steer, state.speed, &tuning);
    for (mut lean, mut transform) in &mut models {
        lean.angle = motorcycle_lean_step(lean.angle, target, delta, &tuning);
        transform.rotation *= Quat::from_rotation_z(lean.angle);
    }
}

/// Fork yaw: eases each [`Fork`] node's steering yaw toward `-input.x / 1.5` with
/// [`fork_yaw_step`](crate::vehicle::visuals::fork_yaw_step) and sets
/// `rotation = Ry(fork.yaw)` (`vehicle-motorcycle.gd:35`).
pub fn fork_yaw(
    time: Res<Time>,
    tuning: Res<Tuning>,
    input: Res<VehicleInput>,
    mut forks: Query<(&mut Fork, &mut Transform)>,
) {
    let delta = time.delta_secs();
    let target = fork_yaw_target(input.steer, &tuning);
    for (mut fork, mut transform) in &mut forks {
        fork.yaw = fork_yaw_step(fork.yaw, target, delta, &tuning);
        transform.rotation = Quat::from_rotation_y(fork.yaw);
    }
}
