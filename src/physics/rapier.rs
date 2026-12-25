//! Backend implementation 2 of 2 (feature `rapier`) — the only file allowed to name the engine crate.
//!
//! Every public item here implements the contract documented in [`super`] (the engine-facing
//! physics vocabulary). Nothing outside this file may import the physics crate.
//!
//! The adapter is shape-agnostic and engine-agnostic at its surface: Rapier runs in `FixedUpdate`
//! (`PhysicsSet` = SyncBackend → StepSimulation → Writeback), controllers in
//! [`PhysicsStepSet::PreStep`] run before `PhysicsSet::SyncBackend`, and the post-step systems
//! (force clearing, impact collection) run in `FixedPostUpdate` after the step of the same fixed
//! frame.

use bevy::prelude::*;
use bevy_rapier3d::prelude::{
    ActiveEvents, Ccd, Collider, ColliderMassProperties, CollisionEvent, CollisionGroups, Damping,
    DefaultRapierContext, ExternalForce, Friction, GravityScale, Group, NoUserData, PhysicsSet,
    QueryFilter, RapierConfiguration, RapierPhysicsPlugin, ReadRapierContext, Restitution,
    RigidBody, TimestepMode, Velocity,
};
use std::collections::BTreeMap;

use super::{
    BodyConfig, BodyShape, GroundHit, ImpactEvent, ImpactQueue, PhysicsStepSet,
    VehicleVisualTransform, VelocitySnapshot,
};

/// The Rapier backend plugin: registers the simulation in the fixed timestep and the contract's
/// backend systems.
///
/// Rapier itself runs in `FixedUpdate` with `PhysicsSet::SyncBackend → StepSimulation → Writeback`;
/// [`PhysicsStepSet::PreStep`] is ordered before `SyncBackend` so controller and contract writes
/// (velocity, pose, forces) reach the engine before the step they drive.
pub struct PhysicsBackendPlugin;

impl Plugin for PhysicsBackendPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(RapierPhysicsPlugin::<NoUserData>::default().in_fixed_schedule());
        app.init_resource::<ImpactQueue>();
        app.init_resource::<GravitySetting>();
        app.init_resource::<PreStepSample>();
        app.configure_sets(
            FixedUpdate,
            PhysicsStepSet::PreStep.before(PhysicsSet::SyncBackend),
        );
        app.add_systems(
            FixedUpdate,
            (sync_timestep, sync_gravity).before(PhysicsSet::SyncBackend),
        );
        app.add_systems(
            FixedUpdate,
            sample_pre_step
                .after(PhysicsStepSet::PreStep)
                .before(PhysicsSet::SyncBackend),
        );
        app.add_systems(FixedPostUpdate, (clear_forces, collect_impacts));
    }
}

/// The gravity vector requested through [`set_gravity`]; copied into Rapier's configuration by
/// [`sync_gravity`] (the configuration lives on the context entity, which exists only after the
/// software startup phase, so the value is stashed first).
#[derive(Resource, Default)]
struct GravitySetting(Option<Vec3>);

/// Keeps Rapier's timestep in step with Bevy's fixed timestep resource.
fn sync_timestep(time: Option<Res<Time<Fixed>>>, mut mode: ResMut<TimestepMode>) {
    let Some(time) = time else { return };
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let wanted = TimestepMode::Fixed { dt, substeps: 1 };
    if *mode != wanted {
        *mode = wanted;
    }
}

/// Copies the stashed gravity into Rapier's configuration on the default context entity.
fn sync_gravity(
    setting: Res<GravitySetting>,
    mut configurations: Query<&mut RapierConfiguration, With<DefaultRapierContext>>,
) {
    let Some(gravity) = setting.0 else { return };
    for mut configuration in &mut configurations {
        configuration.gravity = gravity;
    }
}

fn probe_ray_system(In(args): In<RayProbeArgs>, rc: ReadRapierContext) -> Option<GroundHit> {
    let context = rc.single().ok()?;
    let filter = QueryFilter::new()
        .exclude_rigid_body(args.exclude)
        .exclude_collider(args.exclude);
    let (_, hit) = context.cast_ray_and_get_normal(
        args.origin,
        args.dir.as_vec3(),
        args.max_distance,
        true,
        filter,
    )?;
    Some(GroundHit {
        point: hit.point,
        normal: hit.normal,
        distance: hit.time_of_impact,
    })
}

/// Arguments for the cached ray-probe system.
#[derive(Debug, Clone, Copy)]
struct RayProbeArgs {
    origin: Vec3,
    dir: Dir3,
    max_distance: f32,
    exclude: Entity,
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
        BodyShape::Sphere { radius } => Collider::ball(radius),
        // Rapier cuboids take half extents, like the contract's `BodyShape::Cuboid`.
        BodyShape::Cuboid { half_extents } => {
            Collider::cuboid(half_extents.x, half_extents.y, half_extents.z)
        }
    };

    let mut body = world.spawn((
        Transform::default(),
        GlobalTransform::default(),
        RigidBody::Dynamic,
        collider,
        ColliderMassProperties::Mass(config.mass),
        Friction::new(config.friction),
        Restitution::new(config.restitution),
        GravityScale(config.gravity_scale),
        Damping {
            linear_damping: config.linear_damping,
            angular_damping: config.angular_damping,
        },
        CollisionGroups::new(Group::from_bits_retain(config.layer), Group::ALL),
        ActiveEvents::COLLISION_EVENTS,
        Velocity::zero(),
        ExternalForce::default(),
    ));

    if config.ccd {
        body.insert(Ccd::enabled());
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
            Transform::default(),
            GlobalTransform::default(),
            RigidBody::Fixed,
            Collider::cuboid(half_extents.x, half_extents.y, half_extents.z),
            Friction::new(friction),
            Restitution::new(restitution),
            CollisionGroups::new(Group::ALL, Group::ALL),
            ActiveEvents::COLLISION_EVENTS,
        ))
        .id()
}

/// Moves `body` to the world `position`; its velocity is left untouched.
pub fn set_body_position(world: &mut World, body: Entity, position: Vec3) {
    let mut entity = world.entity_mut(body);
    if let Some(mut transform) = entity.get_mut::<Transform>() {
        transform.translation = position;
    } else {
        entity.insert(Transform::from_translation(position));
    }
    // Rapier detects user pose changes on `Changed<GlobalTransform>`, so write both.
    let transform = *entity.get::<Transform>().expect("body has a Transform");
    let global = GlobalTransform::from(transform);
    if let Some(mut current) = entity.get_mut::<GlobalTransform>() {
        *current = global;
    } else {
        entity.insert(global);
    }
}

/// Sets `body`'s world orientation; its velocities are left untouched.
pub fn set_body_rotation(world: &mut World, body: Entity, rotation: Quat) {
    let mut entity = world.entity_mut(body);
    if let Some(mut transform) = entity.get_mut::<Transform>() {
        transform.rotation = rotation;
    } else {
        entity.insert(Transform::from_rotation(rotation));
    }
    let transform = *entity.get::<Transform>().expect("body has a Transform");
    let global = GlobalTransform::from(transform);
    if let Some(mut current) = entity.get_mut::<GlobalTransform>() {
        *current = global;
    } else {
        entity.insert(global);
    }
}

/// Reads the body's linear and angular velocity.
pub fn read_velocity(world: &World, body: Entity) -> VelocitySnapshot {
    world
        .get::<Velocity>(body)
        .map(|velocity| VelocitySnapshot {
            linear: velocity.linear,
            angular: velocity.angular,
        })
        .unwrap_or_default()
}

/// Overwrites the body's angular velocity.
pub fn write_angular_velocity(world: &mut World, body: Entity, angular_velocity: Vec3) {
    if let Some(mut velocity) = world.get_mut::<Velocity>(body) {
        velocity.angular = angular_velocity;
    } else if let Ok(mut entity) = world.get_entity_mut(body) {
        entity.insert(Velocity {
            linear: Vec3::ZERO,
            angular: angular_velocity,
        });
    }
}

/// Overwrites the body's linear velocity.
pub fn write_linear_velocity(world: &mut World, body: Entity, linear_velocity: Vec3) {
    if let Some(mut velocity) = world.get_mut::<Velocity>(body) {
        velocity.linear = linear_velocity;
    } else if let Ok(mut entity) = world.get_entity_mut(body) {
        entity.insert(Velocity {
            linear: linear_velocity,
            angular: Vec3::ZERO,
        });
    }
}

/// Adds `force` and `torque` to the body's external force component.
///
/// Rapier keeps rigid-body forces until they are reset, while the contract says a force applies
/// to one fixed step only: the force is accumulated here and zeroed after the step by
/// [`clear_forces`], which Rapier sees as a component change and mirrors by resetting its forces.
fn add_force(world: &mut World, body: Entity, force: Vec3, torque: Vec3) {
    if let Some(mut applied) = world.get_mut::<ExternalForce>(body) {
        applied.force += force;
        applied.torque += torque;
    } else if let Ok(mut entity) = world.get_entity_mut(body) {
        entity.insert(ExternalForce { force, torque });
    }
}

/// Applies `force` to `body` for the current fixed step (cleared by the backend afterwards).
pub fn apply_force(world: &mut World, body: Entity, force: Vec3) {
    add_force(world, body, force, Vec3::ZERO);
}

/// Applies `force` at world-space `point` on `body` for the current fixed step.
pub fn apply_force_at_point(world: &mut World, body: Entity, force: Vec3, point: Vec3) {
    let center_of_mass = world
        .get::<Transform>(body)
        .map(|transform| transform.translation)
        .unwrap_or(Vec3::ZERO);
    let torque = ExternalForce::at_point(force, point, center_of_mass).torque;
    add_force(world, body, force, torque);
}

/// Zeroes every body's external force after the step, so a contract force lasts exactly one step.
fn clear_forces(mut bodies: Query<&mut ExternalForce>) {
    for mut applied in &mut bodies {
        if applied.force != Vec3::ZERO || applied.torque != Vec3::ZERO {
            *applied = ExternalForce::default();
        }
    }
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
    world.insert_resource(GravitySetting(Some(gravity)));
}

/// Body state sampled immediately before a physics step: `(translation, linear velocity)`.
///
/// A `BTreeMap` keeps iteration ordered (determinism L1, `docs/physics-engines.md` §7).
#[derive(Resource, Default)]
struct PreStepSample(BTreeMap<Entity, (Vec3, Vec3)>);

/// Samples every body's translation and linear velocity before the solver runs.
fn sample_pre_step(
    bodies: Query<(Entity, &Transform, Option<&Velocity>), With<RigidBody>>,
    mut sample: ResMut<PreStepSample>,
) {
    sample.0.clear();
    for (entity, transform, velocity) in &bodies {
        let linear = velocity
            .map(|velocity| velocity.linear)
            .unwrap_or(Vec3::ZERO);
        sample.0.insert(entity, (transform.translation, linear));
    }
}

/// Translates engine contact messages into contract [`ImpactEvent`]s.
///
/// The solver has already changed the velocities by the time the message is read, so the
/// approach speed comes from the pre-step sample.
fn collect_impacts(
    mut starts: MessageReader<CollisionEvent>,
    bodies: Query<(&Velocity, &Transform)>,
    sample: Res<PreStepSample>,
    mut queue: ResMut<ImpactQueue>,
) {
    for event in starts.read() {
        let CollisionEvent::Started(first, second, _) = *event else {
            continue;
        };

        let current = |entity: Entity| {
            bodies
                .get(entity)
                .map(|(velocity, transform)| (transform.translation, velocity.linear))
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
