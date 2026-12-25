//! Backend implementation 1 of 2 (feature `avian`) — the only file allowed to name the engine crate.
//!
//! Every public item here implements the contract documented in [`super`] (the engine-facing
//! physics vocabulary). Nothing outside this file may import the physics crate.

use avian3d::prelude::{
    AngularDamping, AngularVelocity, Collider, CollisionEventsEnabled, CollisionLayers,
    CollisionStart, Forces, Friction, Gravity, GravityScale, LayerMask, LinearDamping,
    LinearVelocity, Mass, PhysicsPlugins, PhysicsSystems, Position, Restitution, RigidBody,
    Rotation, SpatialQuery, SpatialQueryFilter, SweptCcd, WriteRigidBodyForces,
};
use bevy::prelude::*;
use std::collections::BTreeMap;

use super::{
    BodyConfig, BodyShape, GroundHit, ImpactEvent, ImpactQueue, PhysicsStepSet,
    VehicleVisualTransform, VelocitySnapshot,
};

/// The Avian backend plugin: registers the simulation and the contract's backend systems.
///
/// The simulation runs inside Bevy's fixed timestep, after `FixedUpdate` (where controllers in
/// [`PhysicsStepSet::PreStep`] run), so controllers always act before the step they drive.
pub struct PhysicsBackendPlugin;

impl Plugin for PhysicsBackendPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default());
        app.init_resource::<ImpactQueue>();
        app.configure_sets(FixedUpdate, PhysicsStepSet::PreStep);
        // Contact messages are written during the physics step, after the solver has already
        // changed the velocities. Sample the pre-step state first, then translate the contact
        // messages right after the step.
        app.init_resource::<PreStepSample>();
        app.add_systems(
            FixedPostUpdate,
            (
                sample_pre_step.before(PhysicsSystems::Prepare),
                collect_impacts.after(PhysicsSystems::Last),
            ),
        );
    }
}

/// Arguments for the cached ray-probe system.
#[derive(Debug, Clone, Copy)]
struct RayProbeArgs {
    origin: Vec3,
    dir: Dir3,
    max_distance: f32,
    exclude: Entity,
}

fn probe_ray_system(In(args): In<RayProbeArgs>, spatial: SpatialQuery) -> Option<GroundHit> {
    let filter = SpatialQueryFilter::from_excluded_entities([args.exclude]);
    spatial
        .cast_ray(args.origin, args.dir, args.max_distance, true, &filter)
        .map(|hit| GroundHit {
            point: args.origin + args.dir.as_vec3() * hit.distance,
            normal: hit.normal,
            distance: hit.distance,
        })
}

/// Casts a ray from `origin` along `dir` for at most `max_distance` metres, ignoring `exclude`.
pub fn probe_ray(
    world: &mut World,
    origin: Vec3,
    dir: Dir3,
    max_distance: f32,
    exclude: Entity,
) -> Option<GroundHit> {
    world
        .run_system_cached_with(
            probe_ray_system,
            RayProbeArgs {
                origin,
                dir,
                max_distance,
                exclude,
            },
        )
        .ok()
        .flatten()
}

/// Spawns a dynamic body described by `config` at the world origin and returns its entity.
pub fn spawn_body(world: &mut World, config: BodyConfig) -> Entity {
    let collider = match config.shape {
        BodyShape::Sphere { radius } => Collider::sphere(radius),
        BodyShape::Cuboid { half_extents } => Collider::cuboid(
            half_extents.x * 2.0,
            half_extents.y * 2.0,
            half_extents.z * 2.0,
        ),
    };

    let mut body = world.spawn((
        RigidBody::Dynamic,
        collider,
        Mass(config.mass),
        Friction::new(config.friction),
        Restitution::new(config.restitution),
        GravityScale(config.gravity_scale),
        LinearDamping(config.linear_damping),
        AngularDamping(config.angular_damping),
        CollisionLayers::new(LayerMask(config.layer), LayerMask::ALL),
        CollisionEventsEnabled,
        LinearVelocity::ZERO,
        AngularVelocity::ZERO,
    ));

    if config.ccd {
        // Avian sweeps fast dynamic bodies automatically; the component tunes that sweep, and it
        // is only present when the body requested continuous collision detection.
        body.insert(SweptCcd::new());
    }

    body.id()
}

/// Spawns an immovable box collider centred on the origin with the given half extents.
pub fn spawn_static_cuboid(
    world: &mut World,
    half_extents: Vec3,
    friction: f32,
    restitution: f32,
) -> Entity {
    world
        .spawn((
            RigidBody::Static,
            Collider::cuboid(
                half_extents.x * 2.0,
                half_extents.y * 2.0,
                half_extents.z * 2.0,
            ),
            Friction::new(friction),
            Restitution::new(restitution),
            CollisionLayers::new(LayerMask::DEFAULT, LayerMask::ALL),
            CollisionEventsEnabled,
        ))
        .id()
}

/// Moves `body` to the world `position`; its velocity is left untouched.
pub fn set_body_position(world: &mut World, body: Entity, position: Vec3) {
    let mut entity = world.entity_mut(body);
    entity.insert(Position::new(position));
    if entity.contains::<Transform>() {
        entity
            .get_mut::<Transform>()
            .expect("body has a Transform")
            .translation = position;
    } else {
        entity.insert(Transform::from_translation(position));
    }
}

/// Sets `body`'s world orientation; its velocities are left untouched.
pub fn set_body_rotation(world: &mut World, body: Entity, rotation: Quat) {
    let mut entity = world.entity_mut(body);
    entity.insert(Rotation(rotation));
    if entity.contains::<Transform>() {
        entity
            .get_mut::<Transform>()
            .expect("body has a Transform")
            .rotation = rotation;
    } else {
        entity.insert(Transform::from_rotation(rotation));
    }
}

/// Reads the body's linear and angular velocity.
pub fn read_velocity(world: &World, body: Entity) -> VelocitySnapshot {
    VelocitySnapshot {
        linear: world
            .get::<LinearVelocity>(body)
            .map(|velocity| velocity.0)
            .unwrap_or(Vec3::ZERO),
        angular: world
            .get::<AngularVelocity>(body)
            .map(|velocity| velocity.0)
            .unwrap_or(Vec3::ZERO),
    }
}

/// Overwrites the body's angular velocity.
pub fn write_angular_velocity(world: &mut World, body: Entity, angular_velocity: Vec3) {
    if let Some(mut velocity) = world.get_mut::<AngularVelocity>(body) {
        velocity.0 = angular_velocity;
    }
}

/// Overwrites the body's linear velocity.
pub fn write_linear_velocity(world: &mut World, body: Entity, linear_velocity: Vec3) {
    if let Some(mut velocity) = world.get_mut::<LinearVelocity>(body) {
        velocity.0 = linear_velocity;
    }
}

#[derive(Debug, Clone, Copy)]
struct ForceArgs {
    body: Entity,
    force: Vec3,
    point: Option<Vec3>,
}

fn apply_force_system(In(args): In<ForceArgs>, mut bodies: Query<Forces>) {
    if let Ok(mut forces) = bodies.get_mut(args.body) {
        match args.point {
            Some(point) => forces.apply_force_at_point(args.force, point),
            None => forces.apply_force(args.force),
        }
    }
}

/// Applies `force` to `body` for the current fixed step (cleared by the backend afterwards).
pub fn apply_force(world: &mut World, body: Entity, force: Vec3) {
    let _ = world.run_system_cached_with(
        apply_force_system,
        ForceArgs {
            body,
            force,
            point: None,
        },
    );
}

/// Applies `force` at world-space `point` on `body` for the current fixed step.
pub fn apply_force_at_point(world: &mut World, body: Entity, force: Vec3, point: Vec3) {
    let _ = world.run_system_cached_with(
        apply_force_system,
        ForceArgs {
            body,
            force,
            point: Some(point),
        },
    );
}

/// Copies `body`'s world transform into the [`VehicleVisualTransform`] of `visual_target`.
pub fn mirror_transforms(world: &mut World, body: Entity, visual_target: Entity) {
    let transform = world
        .get::<Transform>(body)
        .copied()
        .unwrap_or(Transform::IDENTITY);
    world
        .entity_mut(visual_target)
        .insert(VehicleVisualTransform(transform));
}

/// Sets the world gravity vector used by the backend integrator.
pub fn set_gravity(world: &mut World, gravity: Vec3) {
    world.insert_resource(Gravity(gravity));
}

/// Body state sampled immediately before a physics step: `(translation, linear velocity)`.
///
/// A `BTreeMap` keeps iteration ordered (determinism L1, `docs/physics-engines.md` §7).
#[derive(Resource, Default)]
struct PreStepSample(BTreeMap<Entity, (Vec3, Vec3)>);

/// Samples every body's translation and linear velocity before the solver runs.
fn sample_pre_step(
    bodies: Query<(Entity, &Transform, &LinearVelocity), With<RigidBody>>,
    mut sample: ResMut<PreStepSample>,
) {
    sample.0.clear();
    for (entity, transform, velocity) in &bodies {
        sample.0.insert(entity, (transform.translation, velocity.0));
    }
}

/// Translates engine contact messages into contract [`ImpactEvent`]s.
///
/// The solver has already changed the velocities by the time the message is read, so the
/// approach speed comes from the pre-step sample.
fn collect_impacts(
    mut starts: MessageReader<CollisionStart>,
    bodies: Query<(&LinearVelocity, &Transform)>,
    sample: Res<PreStepSample>,
    mut queue: ResMut<ImpactQueue>,
) {
    for event in starts.read() {
        let Some(first) = event.body1 else { continue };
        let Some(second) = event.body2 else { continue };

        let current = |entity: Entity| {
            bodies
                .get(entity)
                .map(|(velocity, transform)| (transform.translation, velocity.0))
                .unwrap_or((Vec3::ZERO, Vec3::ZERO))
        };
        let (position_a, velocity_a) = sample
            .0
            .get(&first)
            .copied()
            .unwrap_or_else(|| current(first));
        let (position_b, velocity_b) = sample
            .0
            .get(&second)
            .copied()
            .unwrap_or_else(|| current(second));

        let axis = (position_a - position_b).normalize_or_zero();
        let relative_speed = (velocity_a - velocity_b).dot(axis).abs();
        let body = if velocity_b.length_squared() > velocity_a.length_squared() {
            second
        } else {
            first
        };

        queue.0.push(ImpactEvent {
            body,
            relative_speed,
            point: position_a.lerp(position_b, 0.5),
        });
    }
}
