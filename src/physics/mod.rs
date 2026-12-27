//! Engine-facing physics contract (v2, plain data).
//!
//! This module names no engine crate and exposes no engine type: game code depends on the
//! plain-data vocabulary below and on the [`PhysicsWorld`] service re-exported from the one
//! backend selected at compile time by the `rapier` Cargo feature
//! (`docs/macroquad-port-plan.md` §2.4, §3.2, §4 R1).
//!
//! # Contract services (`rapier` backend)
//!
//! - [`PhysicsWorld::new`] / [`Default`] — creates an empty world (rapier default gravity
//!   `(0, -9.81, 0)`).
//! - [`PhysicsWorld::set_gravity`] — sets the world gravity vector used by the integrator.
//! - [`PhysicsWorld::step`] — advances the simulation by one fixed step of `dt` seconds.
//! - [`PhysicsWorld::spawn_body`] — spawns a dynamic body described by [`BodyConfig`] at the
//!   world origin at rest and returns its [`BodyHandle`].
//! - [`PhysicsWorld::spawn_static_cuboid`] — spawns an immovable box collider with the given
//!   half extents at the origin and returns its [`BodyHandle`].
//! - [`PhysicsWorld::remove_body`] — retires a body and removes it (and its collider) from the
//!   world. Its handle is never reused; queued [`ImpactEvent`]s naming it are dropped, and later
//!   operations on the retired or an unknown handle are no-ops (`body_transform` reads
//!   [`Transform::IDENTITY`], `read_velocity` reads [`VelocitySnapshot::default`]). Removing an
//!   already-retired or unknown handle is a no-op.
//! - [`PhysicsWorld::set_body_position`] — moves a body to a world position, preserving velocity.
//! - [`PhysicsWorld::set_body_rotation`] — sets a body's world orientation, preserving velocity.
//! - [`PhysicsWorld::read_velocity`] — reads the body's linear and angular velocity as plain data.
//! - [`PhysicsWorld::write_angular_velocity`] — overwrites the body's angular velocity.
//! - [`PhysicsWorld::write_linear_velocity`] — overwrites the body's linear velocity.
//! - [`PhysicsWorld::apply_force`] / [`PhysicsWorld::apply_force_at_point`] — applies a force
//!   (and, for the at-point form, its torque) for the current fixed step only; the backend
//!   clears it at the end of the step.
//! - [`PhysicsWorld::probe_ray`] — casts a ray from `origin` along the normalized `dir` for at
//!   most `max_distance` metres, ignoring the `exclude` body and its collider, and returns the
//!   first [`GroundHit`]. `Dir3` is replaced by a normalized [`Vec3`] across the port. Scene
//!   queries observe bodies and colliders spawned through the contract after one fixed step (a
//!   backend may make them visible earlier, never later), so callers probing freshly spawned
//!   geometry outside a fixed step must step first; a body removed by
//!   [`PhysicsWorld::remove_body`] leaves queries immediately.
//! - [`PhysicsWorld::take_impacts`] — drains the queued [`ImpactEvent`]s, in the order their
//!   contacts started, and returns them.
//! - [`PhysicsWorld::body_transform`] — reads a body's world transform (translation and rotation
//!   with unit scale) for presentation.
//!
//! # Fixed-tick ordering
//!
//! The world is stepped **once per fixed tick, after controllers have written velocities/forces
//! and before [`PhysicsWorld::take_impacts`] is drained**: controllers run first, then
//! `physics.step(FIXED_DT)`, then `take_impacts()`. The old scheduling hooks and wrapper types
//! are removed with the move to explicit owned structs and this plain `PhysicsWorld` service.

use crate::math::Vec3;

// Exactly one backend is linked per build: this is the compile-time half of the engine seam.
#[cfg(not(feature = "rapier"))]
compile_error!("no physics backend selected: enable the default `rapier` backend feature");

#[cfg(feature = "rapier")]
mod rapier;
#[cfg(feature = "rapier")]
pub use rapier::PhysicsWorld;

/// Collision layer bit value carrying vehicles (Godot `collision_layer = 8`).
pub const VEHICLE_LAYER: u32 = 8;

/// Opaque, ordered handle identifying a body spawned through the contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyHandle(pub u32);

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

/// Result of a [`PhysicsWorld::probe_ray`] cast, in world space.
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
    pub body: BodyHandle,
    pub relative_speed: f32,
    pub point: Vec3,
}

/// Linear and angular velocity of a body, as plain data.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VelocitySnapshot {
    pub linear: Vec3,
    pub angular: Vec3,
}
