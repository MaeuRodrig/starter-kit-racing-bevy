//! Engine-facing physics contract.
//!
//! This module names no engine crate and exposes no engine type: game code depends on the
//! plain-data vocabulary below and on the service functions re-exported from the one backend
//! selected at compile time by a Cargo feature (`docs/bevy-port-plan.md` §3.0 DIP, §3.2).
//!
//! # Contract services (identical observable behaviour for every backend — LSP)
//!
//! Every backend implements these functions with the same observable behaviour and re-exports
//! them through this module; game code never sees which engine is linked.
//!
//! - [`spawn_body`] — spawns a dynamic body described by [`BodyConfig`] at the world origin and
//!   returns its entity. The body starts at rest.
//! - [`spawn_static_cuboid`] — spawns an immovable box collider with the given half extents.
//! - [`set_body_position`] — moves a body to a world position (start placement, respawn).
//! - [`set_body_rotation`] — sets a body's world orientation (rotated walls, respawn orientation).
//! - [`probe_ray`] — casts a ray from `origin` along `dir` for at most `max` metres, ignoring the
//!   `exclude` entity, and returns the first [`GroundHit`]. Scene queries observe bodies and
//!   colliders spawned through the contract once the backend has synchronized them: both backends
//!   guarantee this after one fixed step, so callers probing freshly spawned geometry outside a
//!   fixed step must step the app first (a backend may make them visible earlier, never later).
//! - [`read_velocity`] — reads the body's linear and angular velocity as plain data.
//! - [`write_angular_velocity`] — overwrites the body's angular velocity.
//! - [`write_linear_velocity`] — overwrites the body's linear velocity (respawn, scripted runs).
//! - [`apply_force`] / [`apply_force_at_point`] — applies a force for the current fixed step
//!   (cleared by the backend after the step); the at-point form also applies the resulting torque.
//! - [`take_impacts`] — drains [`ImpactQueue`] (filled by the backend from engine contact events)
//!   and returns the impact events in the order they started.
//! - [`mirror_transforms`] — copies a body's world [`Transform`] into the
//!   [`VehicleVisualTransform`] of the visual target entity.
//! - [`set_gravity`] — sets the world gravity vector used by the backend integrator.
//!
//! Ordering: the backend registers `PhysicsBackendPlugin`, which runs the simulation in Bevy's
//! fixed timestep. Systems in [`PhysicsStepSet::PreStep`] (added to `FixedUpdate`, where the
//! driving controllers live) run before the simulation step of the same fixed frame.

use bevy::prelude::*;

// Exactly one backend is linked per build: the guards below are the compile-time half of the
// engine seam.
#[cfg(not(any(feature = "avian", feature = "rapier")))]
compile_error!(
    "no physics backend selected: enable exactly one backend feature — the default `avian` or `rapier`"
);

#[cfg(all(feature = "avian", feature = "rapier"))]
compile_error!(
    "two physics backends selected: enable exactly one backend feature — the default `avian` or `rapier`, never both"
);

#[cfg(feature = "avian")]
mod avian;
#[cfg(feature = "avian")]
pub use avian::*;

#[cfg(feature = "rapier")]
mod rapier;
#[cfg(feature = "rapier")]
pub use rapier::*;

/// Collision layer bit value carrying vehicles (Godot `collision_layer = 8`).
pub const VEHICLE_LAYER: u32 = 8;

/// Shape of a dynamic body. The backend is shape-agnostic: the controller picks the shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BodyShape {
    /// Sphere (arcade controller parity body).
    Sphere { radius: f32 },
    /// Box given by half extents (suspension controller chassis).
    Cuboid { half_extents: Vec3 },
}

/// Plain-data description of a dynamic body, with no engine type or handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodyConfig {
    pub shape: BodyShape,
    pub mass: f32,
    pub friction: f32,
    pub restitution: f32,
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    /// Request continuous collision detection for this body.
    pub ccd: bool,
    /// Collision layer bit value the body belongs to (see [`VEHICLE_LAYER`]).
    pub layer: u32,
}

/// Result of a [`probe_ray`] cast, in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// One started contact involving at least one dynamic body.
///
/// `body` is the faster-moving side of the pair (ties resolve to the first reported body),
/// `relative_speed` is the magnitude of the relative linear velocity projected on the line of
/// centres, measured from the velocities sampled immediately **before** the step in which the
/// contact started (the solver has already changed the velocities by the time the contact is
/// reported), and `point` is the midpoint between the two body translations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImpactEvent {
    pub body: Entity,
    pub relative_speed: f32,
    pub point: Vec3,
}

/// Backend-filled queue of [`ImpactEvent`]s, drained by [`take_impacts`].
#[derive(Resource, Debug, Default)]
pub struct ImpactQueue(pub Vec<ImpactEvent>);

/// Drains the impact queue and returns the events in the order their contacts started.
pub fn take_impacts(queue: &mut ImpactQueue) -> Vec<ImpactEvent> {
    std::mem::take(&mut queue.0)
}

/// Linear and angular velocity of a body, as plain data.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VelocitySnapshot {
    pub linear: Vec3,
    pub angular: Vec3,
}

/// Transform written by [`mirror_transforms`] and read by presentation systems.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct VehicleVisualTransform(pub Transform);

impl Default for VehicleVisualTransform {
    fn default() -> Self {
        Self(Transform::IDENTITY)
    }
}

/// Fixed-step ordering hook: systems in `PhysicsStepSet::PreStep` run before the physics step.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PhysicsStepSet {
    /// Runs after input is sampled and before the backend simulates the step.
    PreStep,
}
