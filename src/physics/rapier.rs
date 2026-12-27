//! Physics backend implementation (feature `rapier`) — the only file allowed to name the engine
//! crate.
//!
//! Every public item here implements the contract documented in [`super`] (the engine-facing
//! physics vocabulary) over standalone rapier3d 0.36.1. All conversion between rapier's math
//! types (its own glam re-export) and `macroquad::math` types lives in this file.

use std::collections::BTreeMap;
use std::sync::Mutex;

use rapier3d::prelude::{
    ActiveEvents, ColliderBuilder, ColliderHandle, ColliderSet, CollisionEvent, ContactPair,
    EventHandler, Group, InteractionGroups, InteractionTestMode, PhysicsWorld as RapierWorld,
    QueryFilter, Ray, Real, RigidBodyBuilder, RigidBodyHandle, RigidBodySet, Rotation, SoftBodySet,
    SoftBodyTearEvent, Vector,
};

use super::{BodyConfig, BodyHandle, BodyShape, GroundHit, ImpactEvent, VelocitySnapshot};
use crate::math::{Quat, Transform, Vec3};

/// The backend's own bookkeeping for one spawned body: its engine handles.
#[derive(Debug, Clone, Copy)]
struct BodyEntry {
    body: RigidBodyHandle,
    collider: ColliderHandle,
}

/// Collects collision-start events during one step without spawning threads.
struct EventCollector {
    started: Mutex<Vec<(ColliderHandle, ColliderHandle)>>,
}

impl Default for EventCollector {
    fn default() -> Self {
        Self {
            started: Mutex::new(Vec::new()),
        }
    }
}

impl EventCollector {
    fn into_started(self) -> Vec<(ColliderHandle, ColliderHandle)> {
        match self.started.into_inner() {
            Ok(started) => started,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

impl EventHandler for EventCollector {
    fn handle_collision_event(
        &self,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        event: CollisionEvent,
        _contact_pair: Option<&ContactPair>,
    ) {
        if let CollisionEvent::Started(first, second, _) = event {
            let mut started = match self.started.lock() {
                Ok(started) => started,
                Err(poisoned) => poisoned.into_inner(),
            };
            started.push((first, second));
        }
    }

    fn handle_contact_force_event(
        &self,
        _dt: Real,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        _contact_pair: &ContactPair,
        _total_force_magnitude: Real,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _soft_bodies: &SoftBodySet, _event: &SoftBodyTearEvent) {}
}

/// Converts a game-space vector to rapier's vector type.
fn to_vector(v: Vec3) -> Vector {
    Vector::new(v.x, v.y, v.z)
}

/// Converts a rapier vector to a game-space vector.
fn from_vector(v: Vector) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Converts a game-space rotation to rapier's rotation type.
fn to_rotation(rotation: Quat) -> Rotation {
    Rotation::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w)
}

/// Converts a rapier rotation to a game-space rotation.
fn from_rotation(rotation: &Rotation) -> Quat {
    Quat::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w)
}

/// The rapier3d implementation of the plain-data physics contract ([`super`]).
pub struct PhysicsWorld {
    world: RapierWorld,
    /// All spawned bodies in deterministic handle order.
    bodies: BTreeMap<BodyHandle, BodyEntry>,
    next_id: u32,
    /// Impact events collected by the last steps, drained by [`PhysicsWorld::take_impacts`].
    impacts: Vec<ImpactEvent>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self {
            world: RapierWorld::new(),
            bodies: BTreeMap::new(),
            next_id: 0,
            impacts: Vec::new(),
        }
    }
}

impl PhysicsWorld {
    /// Creates an empty physics world.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the world gravity vector used by the integrator.
    pub fn set_gravity(&mut self, gravity: Vec3) {
        self.world.gravity = to_vector(gravity);
    }

    /// Advances the simulation by one fixed step of `dt` seconds and records impact events.
    ///
    /// Forces and torques applied through the contract last this step only: they are reset on
    /// every tracked body once the simulation has run.
    pub fn step(&mut self, dt: f32) {
        self.world.integration_parameters.dt = dt;

        let pre_step = self.sample_pre_step();
        let collector = EventCollector::default();
        self.world.step_with_events(&(), &collector);

        let mut new_impacts = Vec::new();
        for (first, second) in collector.into_started() {
            let (Some(body_a), Some(body_b)) = (
                self.body_for_collider(first),
                self.body_for_collider(second),
            ) else {
                continue;
            };
            let (position_a, velocity_a) = pre_step
                .get(&body_a)
                .copied()
                .unwrap_or((Vector::ZERO, Vector::ZERO));
            let (position_b, velocity_b) = pre_step
                .get(&body_b)
                .copied()
                .unwrap_or((Vector::ZERO, Vector::ZERO));

            let axis = (position_a - position_b).normalize_or_zero();
            let relative_speed = (velocity_a - velocity_b).dot(axis).abs();
            let body = if velocity_b.length_squared() > velocity_a.length_squared() {
                body_b
            } else {
                body_a
            };

            new_impacts.push(ImpactEvent {
                body,
                relative_speed,
                point: from_vector(position_a.lerp(position_b, 0.5)),
            });
        }
        self.impacts.extend(new_impacts);

        self.reset_applied_forces();
    }

    /// Spawns a dynamic body described by `config` at the origin at rest.
    pub fn spawn_body(&mut self, config: BodyConfig) -> BodyHandle {
        let collider = match config.shape {
            BodyShape::Sphere { radius } => ColliderBuilder::ball(radius),
            BodyShape::Cuboid { half_extents } => {
                ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
            }
        }
        .mass(config.mass)
        .friction(config.friction)
        .restitution(config.restitution)
        .collision_groups(InteractionGroups::new(
            Group::from_bits_retain(config.layer),
            Group::ALL,
            InteractionTestMode::And,
        ))
        .active_events(ActiveEvents::COLLISION_EVENTS);

        let body = RigidBodyBuilder::dynamic()
            .gravity_scale(config.gravity_scale)
            .linear_damping(config.linear_damping)
            .angular_damping(config.angular_damping)
            .ccd_enabled(config.ccd);

        let (body_handle, collider_handle) = self.world.insert(body, collider);
        self.track_body(body_handle, collider_handle)
    }

    /// Spawns a fixed cuboid collider with the given half extents at the origin.
    pub fn spawn_static_cuboid(
        &mut self,
        half_extents: Vec3,
        friction: f32,
        restitution: f32,
    ) -> BodyHandle {
        let collider = ColliderBuilder::cuboid(half_extents.x, half_extents.y, half_extents.z)
            .friction(friction)
            .restitution(restitution)
            .collision_groups(InteractionGroups::new(
                Group::ALL,
                Group::ALL,
                InteractionTestMode::And,
            ))
            .active_events(ActiveEvents::COLLISION_EVENTS);

        let (body_handle, collider_handle) = self.world.insert(RigidBodyBuilder::fixed(), collider);
        self.track_body(body_handle, collider_handle)
    }

    /// Retires `body`: removes it and its collider from the world and drops queued impacts
    /// naming it. The handle is never reused; later operations on it are no-ops.
    pub fn remove_body(&mut self, body: BodyHandle) {
        let Some(entry) = self.bodies.remove(&body) else {
            return;
        };
        self.world.remove_body(entry.body);
        self.impacts.retain(|event| event.body != body);
    }

    /// Moves `body` to the world `position`; its velocity is preserved.
    pub fn set_body_position(&mut self, body: BodyHandle, position: Vec3) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.set_translation(to_vector(position), true);
        }
    }

    /// Sets `body`'s world orientation; its velocity is preserved.
    pub fn set_body_rotation(&mut self, body: BodyHandle, rotation: Quat) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.set_rotation(to_rotation(rotation), true);
        }
    }

    /// Reads the body's linear and angular velocity.
    pub fn read_velocity(&self, body: BodyHandle) -> VelocitySnapshot {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return VelocitySnapshot::default();
        };
        let Some(rigid_body) = self.world.bodies.get(entry.body) else {
            return VelocitySnapshot::default();
        };
        VelocitySnapshot {
            linear: from_vector(rigid_body.linvel()),
            angular: from_vector(rigid_body.angvel()),
        }
    }

    /// Overwrites the body's angular velocity.
    pub fn write_angular_velocity(&mut self, body: BodyHandle, angular_velocity: Vec3) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.set_angvel(to_vector(angular_velocity), true);
        }
    }

    /// Overwrites the body's linear velocity.
    pub fn write_linear_velocity(&mut self, body: BodyHandle, linear_velocity: Vec3) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.set_linvel(to_vector(linear_velocity), true);
        }
    }

    /// Applies `force` to `body` for the current fixed step only.
    pub fn apply_force(&mut self, body: BodyHandle, force: Vec3) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.add_force(to_vector(force), true);
        }
    }

    /// Applies `force` at world-space `point` on `body` for the current fixed step only.
    pub fn apply_force_at_point(&mut self, body: BodyHandle, force: Vec3, point: Vec3) {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return;
        };
        if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
            rigid_body.add_force_at_point(to_vector(force), to_vector(point), true);
        }
    }

    /// Casts a ray from `origin` along the normalized `dir` for at most `max_distance` metres,
    /// ignoring `exclude` and its collider.
    pub fn probe_ray(
        &self,
        origin: Vec3,
        dir: Vec3,
        max_distance: f32,
        exclude: BodyHandle,
    ) -> Option<GroundHit> {
        let mut filter = QueryFilter::new();
        if let Some(entry) = self.bodies.get(&exclude).copied() {
            filter = filter
                .exclude_rigid_body(entry.body)
                .exclude_collider(entry.collider);
        }
        let ray = Ray::new(to_vector(origin), to_vector(dir));
        let (_, hit) = self
            .world
            .cast_ray_and_get_normal(&ray, max_distance, true, filter)?;
        let distance = hit.time_of_impact;
        Some(GroundHit {
            point: origin + dir * distance,
            normal: from_vector(hit.normal),
            distance,
        })
    }

    /// Drains the queued impact events in the order their contacts started.
    pub fn take_impacts(&mut self) -> Vec<ImpactEvent> {
        std::mem::take(&mut self.impacts)
    }

    /// Reads the body's world transform (translation and rotation, unit scale).
    pub fn body_transform(&self, body: BodyHandle) -> Transform {
        let Some(entry) = self.bodies.get(&body).copied() else {
            return Transform::IDENTITY;
        };
        let Some(rigid_body) = self.world.bodies.get(entry.body) else {
            return Transform::IDENTITY;
        };
        Transform {
            translation: from_vector(rigid_body.translation()),
            rotation: from_rotation(rigid_body.rotation()),
            scale: Vec3::ONE,
        }
    }

    /// Registers a newly spawned body/collider pair under the next handle.
    fn track_body(&mut self, body: RigidBodyHandle, collider: ColliderHandle) -> BodyHandle {
        let handle = BodyHandle(self.next_id);
        self.next_id += 1;
        self.bodies.insert(handle, BodyEntry { body, collider });
        handle
    }

    /// Maps a collider handle back to its contract body handle (linear scan, small counts).
    fn body_for_collider(&self, collider: ColliderHandle) -> Option<BodyHandle> {
        self.bodies
            .iter()
            .find(|(_, entry)| entry.collider == collider)
            .map(|(handle, _)| *handle)
    }

    /// Samples every tracked body's translation and pre-step linear velocity, in handle order.
    fn sample_pre_step(&self) -> BTreeMap<BodyHandle, (Vector, Vector)> {
        let mut sample = BTreeMap::new();
        for (handle, entry) in &self.bodies {
            let Some(rigid_body) = self.world.bodies.get(entry.body) else {
                continue;
            };
            let linear_velocity = if rigid_body.is_fixed() {
                Vector::ZERO
            } else {
                rigid_body.linvel()
            };
            sample.insert(*handle, (rigid_body.translation(), linear_velocity));
        }
        sample
    }

    /// Clears contract forces (and the torques applied by [`Self::apply_force_at_point`]) after
    /// the step, so a force lasts exactly one fixed step.
    fn reset_applied_forces(&mut self) {
        for entry in self.bodies.values() {
            if let Some(rigid_body) = self.world.bodies.get_mut(entry.body) {
                rigid_body.reset_forces(false);
                rigid_body.reset_torques(false);
            }
        }
    }
}
