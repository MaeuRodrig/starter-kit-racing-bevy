//! Headless R1 physics contract suite over the standalone `PhysicsWorld` service.
//!
//! Every assertion goes through the plain-data contract (`docs/macroquad-port-plan.md` §4 R1).
//! The arcade sphere config uses literal values matching the parked `Tuning` defaults from the
//! R1 task description: sphere radius 0.5, body mass 1000, friction 5, restitution 0,
//! gravity scale 1.5, linear damping 0.1, angular damping 4.0, CCD true, layer VEHICLE_LAYER.
//! (`Tuning` itself moves to `src/config.rs` in R2, so R1 cannot import it.)

use starter_kit_racing::math::{Quat, Transform, Vec3};
use starter_kit_racing::physics::{
    BodyConfig, BodyHandle, BodyShape, PhysicsWorld, VEHICLE_LAYER, VelocitySnapshot,
};

const DT: f32 = 1.0 / 60.0;
const TOL: f32 = 1e-4;
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_close_vec(actual: Vec3, expected: Vec3, what: &str) {
    assert_close(actual.x, expected.x, &format!("{what}.x"));
    assert_close(actual.y, expected.y, &format!("{what}.y"));
    assert_close(actual.z, expected.z, &format!("{what}.z"));
}

/// Creates a physics world with the game gravity vector (Godot/Tuning 9.81 m/s²).
fn physics_world() -> PhysicsWorld {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::new(0.0, -9.81, 0.0));
    world
}

/// Spawns the 60×60 static ground plane with its top face at y = 0.
fn spawn_ground(world: &mut PhysicsWorld) -> BodyHandle {
    let ground = world.spawn_static_cuboid(GROUND_HALF_EXTENTS, 1.0, 0.0);
    world.set_body_position(ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
    ground
}

fn vehicle_config() -> BodyConfig {
    BodyConfig {
        shape: BodyShape::Sphere { radius: 0.5 },
        mass: 1000.0,
        friction: 5.0,
        restitution: 0.0,
        gravity_scale: 1.5,
        linear_damping: 0.1,
        angular_damping: 4.0,
        ccd: true,
        layer: VEHICLE_LAYER,
    }
}

fn spawn_vehicle(world: &mut PhysicsWorld, at: Vec3) -> BodyHandle {
    let body = world.spawn_body(vehicle_config());
    world.set_body_position(body, at);
    body
}

#[test]
fn sphere_falls_and_rests_on_the_ground_at_radius_height() {
    let mut world = physics_world();
    spawn_ground(&mut world);
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 2.5, 0.0));

    for _ in 0..300 {
        world.step(DT);
    }

    let landed = world.body_transform(body).translation;
    assert!(
        (landed.y - 0.5).abs() < 0.05,
        "sphere rests on the plane at radius height, y = {}",
        landed.y
    );
    let velocity = world.read_velocity(body);
    assert!(
        velocity.linear.length() < TOL,
        "resting sphere is at rest, velocity = {velocity:?}"
    );
}

#[test]
fn probe_ray_hits_the_ground_and_respects_max_distance() {
    let mut world = physics_world();
    spawn_ground(&mut world);
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 0.5, 0.0));
    // Scene queries observe freshly spawned geometry after one fixed step (contract).
    world.step(DT);

    let origin = world.body_transform(body).translation + Vec3::new(0.0, 0.5, 0.0);
    let hit = world
        .probe_ray(origin, Vec3::NEG_Y, 1.2, body)
        .expect("the ground probe hits the plane");
    assert_close(hit.distance, origin.y, "hit distance reaches the plane");
    assert!(
        hit.normal.dot(Vec3::Y) > 0.99,
        "plane normal points up, normal = {}",
        hit.normal
    );
    assert_close(hit.point.y, 0.0, "hit point lies on the plane");
    assert!(
        world
            .probe_ray(Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y, 1.2, body)
            .is_none(),
        "a 1.2 m probe from y = 5.0 does not reach the plane"
    );
}

#[test]
fn velocity_read_write_round_trips_and_fresh_body_is_at_rest() {
    let mut world = physics_world();
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 5.0, 0.0));

    assert_eq!(
        world.read_velocity(body),
        VelocitySnapshot::default(),
        "a freshly spawned body is at rest"
    );

    let spin = Vec3::new(1.0, 2.0, 3.0);
    world.write_angular_velocity(body, spin);
    assert_eq!(
        world.read_velocity(body).angular,
        spin,
        "write_angular_velocity is read back unchanged"
    );

    let push = Vec3::new(-2.0, 0.5, 4.0);
    world.write_linear_velocity(body, push);
    assert_eq!(
        world.read_velocity(body).linear,
        push,
        "write_linear_velocity is read back unchanged"
    );
}

#[test]
fn apply_force_pushes_and_is_cleared_after_one_step() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 8.0, 0.0));

    for _ in 0..20 {
        world.apply_force(body, Vec3::new(0.0, 0.0, -20_000.0));
        world.step(DT);
    }

    let pushed = world.body_transform(body).translation;
    assert!(
        pushed.z < -0.05,
        "apply_force moves the body along the force (-Z), z = {}",
        pushed.z
    );

    let after_force = world.read_velocity(body).linear;
    world.step(DT);
    let after_idle = world.read_velocity(body).linear;
    assert!(
        after_idle.z >= after_force.z - TOL,
        "no residual force accelerates the body after the step: {after_force:?} -> {after_idle:?}"
    );
    assert!(
        (after_idle.z - after_force.z).abs() < 0.05,
        "the next step without re-applying changes z only by damping: {after_force:?} -> {after_idle:?}"
    );

    world.apply_force(body, Vec3::new(0.0, 0.0, -20_000.0));
    world.step(DT);
    let after_reapply = world.read_velocity(body).linear;
    assert!(
        after_reapply.z < after_idle.z - 0.1,
        "re-applied force accelerates again, {after_idle:?} -> {after_reapply:?}"
    );
}

#[test]
fn apply_force_at_point_adds_positive_angular_velocity_about_the_lever_axis() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);
    let body = spawn_vehicle(&mut world, Vec3::new(4.0, 8.0, 0.0));

    for _ in 0..20 {
        let center = world.body_transform(body).translation;
        world.apply_force_at_point(
            body,
            Vec3::new(0.0, 0.0, -1_000.0),
            center + Vec3::new(0.5, 0.0, 0.0),
        );
        world.step(DT);
    }

    let angular = world.read_velocity(body).angular;
    assert!(
        angular.y > 0.0,
        "apply_force_at_point about +X lever with -Z force adds +Y angular velocity, angular = {angular:?}"
    );
}

#[test]
fn falling_body_reports_an_impact_event_and_the_queue_drains() {
    let mut world = physics_world();
    spawn_ground(&mut world);
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 3.0, 0.0));

    for _ in 0..240 {
        world.step(DT);
    }

    let impacts = world.take_impacts();
    assert!(
        !impacts.is_empty(),
        "the landing contact produced an impact event"
    );
    let impact = impacts
        .iter()
        .find(|event| event.body == body)
        .expect("one impact event names the falling sphere");
    assert!(
        impact.relative_speed > 2.0,
        "impact speed is the pre-step approach speed of the fall, got {}",
        impact.relative_speed
    );
    assert!(
        impact.point.y > -0.6 && impact.point.y < 0.6,
        "contact point is the midpoint of the body translations, y = {}",
        impact.point.y
    );
    assert!(
        world.take_impacts().is_empty(),
        "take_impacts drains the queue"
    );
}

#[test]
fn body_transform_follows_position_and_rotation_with_unit_scale() {
    let mut world = physics_world();
    let body = spawn_vehicle(&mut world, Vec3::ZERO);
    assert_eq!(
        world.body_transform(body).translation,
        Vec3::ZERO,
        "fresh body starts at the origin"
    );
    assert_eq!(
        world.body_transform(body).rotation,
        Quat::IDENTITY,
        "fresh body starts unrotated"
    );

    let position = Vec3::new(2.0, 5.0, -3.0);
    let rotation = Quat::from_rotation_x(0.3);
    world.set_body_position(body, position);
    world.set_body_rotation(body, rotation);

    let transform = world.body_transform(body);
    assert_close_vec(transform.translation, position, "transform translation");
    assert_close(transform.rotation.x, rotation.x, "rotation x");
    assert_close(transform.rotation.y, rotation.y, "rotation y");
    assert_close(transform.rotation.z, rotation.z, "rotation z");
    assert_close(transform.rotation.w, rotation.w, "rotation w");
    assert_eq!(transform.scale, Vec3::ONE, "body transform scale is ONE");
}

#[test]
fn static_cuboid_position_and_rotation_changes_preserve_zero_velocity() {
    let mut world = physics_world();
    let ground = world.spawn_static_cuboid(GROUND_HALF_EXTENTS, 1.0, 0.0);
    assert_eq!(
        world.read_velocity(ground),
        VelocitySnapshot::default(),
        "fresh static cuboid has zero velocity"
    );

    let position = Vec3::new(1.0, -0.5, 2.0);
    let rotation = Quat::from_rotation_y(0.4);
    world.set_body_position(ground, position);
    world.set_body_rotation(ground, rotation);

    assert_eq!(
        world.read_velocity(ground),
        VelocitySnapshot::default(),
        "setting a static cuboid's position/rotation preserves its zero velocity"
    );
    let transform = world.body_transform(ground);
    assert_close_vec(transform.translation, position, "static translation");
    assert_close(transform.rotation.y, rotation.y, "static rotation y");
    assert_eq!(transform.scale, Vec3::ONE, "static transform scale is ONE");
}

#[test]
fn remove_body_retires_the_handle_and_removes_its_geometry() {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::ZERO);
    let obstacle = world.spawn_static_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.0, 0.0);
    world.set_body_position(obstacle, Vec3::new(0.0, 1.0, 10.0));
    let body = spawn_vehicle(&mut world, Vec3::new(0.0, 2.0, 0.0));
    world.step(DT);

    let hit = world
        .probe_ray(Vec3::new(0.0, 4.0, 0.0), Vec3::NEG_Y, 10.0, obstacle)
        .expect("the dynamic body blocks the ray before retirement");
    assert_close(hit.distance, 1.5, "ray reaches the sphere top");
    let static_hit = world
        .probe_ray(Vec3::new(0.0, 4.0, 10.0), Vec3::NEG_Y, 10.0, body)
        .expect("the static obstacle blocks the ray before retirement");
    assert_close(static_hit.distance, 2.0, "ray reaches the static top");

    world.remove_body(body);
    assert_eq!(
        world.body_transform(body),
        Transform::IDENTITY,
        "a retired body reads as the identity transform"
    );
    assert_eq!(
        world.read_velocity(body),
        VelocitySnapshot::default(),
        "a retired body reads as at rest"
    );
    assert!(
        world
            .probe_ray(Vec3::new(0.0, 4.0, 0.0), Vec3::NEG_Y, 10.0, obstacle,)
            .is_none(),
        "a retired body no longer blocks rays, even before the next step"
    );

    world.write_linear_velocity(body, Vec3::new(1.0, 2.0, 3.0));
    world.write_angular_velocity(body, Vec3::new(1.0, 2.0, 3.0));
    world.set_body_position(body, Vec3::new(9.0, 9.0, 9.0));
    world.set_body_rotation(body, Quat::from_rotation_y(0.5));
    world.apply_force(body, Vec3::new(1.0, 2.0, 3.0));
    world.apply_force_at_point(body, Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO);
    assert_eq!(
        world.body_transform(body),
        Transform::IDENTITY,
        "retired handle operations are no-ops"
    );
    assert_eq!(
        world.read_velocity(body),
        VelocitySnapshot::default(),
        "retired handle velocity writes are no-ops"
    );

    world.remove_body(obstacle);
    assert!(
        world
            .probe_ray(Vec3::new(0.0, 4.0, 10.0), Vec3::NEG_Y, 10.0, body)
            .is_none(),
        "a retired static cuboid no longer blocks rays"
    );

    // Removing an already retired or unknown handle is a no-op and handles are never reused.
    world.remove_body(body);
    world.remove_body(BodyHandle(999));
    let next = spawn_vehicle(&mut world, Vec3::new(1.0, 3.0, 0.0));
    assert_ne!(next, body, "retired handles are not reused");
    assert_eq!(
        world.body_transform(next).translation,
        Vec3::new(1.0, 3.0, 0.0),
        "the next spawned body starts clean at its position"
    );
    world.step(DT);
}

#[test]
fn remove_body_purges_queued_impacts_and_leaves_other_bodies_stepping() {
    let mut world = physics_world();
    spawn_ground(&mut world);
    let falling = spawn_vehicle(&mut world, Vec3::new(0.0, 3.0, 0.0));
    for _ in 0..240 {
        world.step(DT);
    }
    let survivor = spawn_vehicle(&mut world, Vec3::new(5.0, 4.0, 0.0));

    world.remove_body(falling);
    let queued = world.take_impacts();
    assert!(
        queued.iter().all(|event| event.body != falling),
        "queued impacts naming the retired body are dropped: {queued:?}"
    );

    for _ in 0..300 {
        world.step(DT);
    }
    let position = world.body_transform(survivor).translation;
    assert!(
        (position.y - 0.5).abs() < 0.05,
        "the remaining body still falls and rests on the ground, y = {position:?}"
    );
    assert!(
        world
            .probe_ray(Vec3::new(5.0, 3.0, 0.0), Vec3::NEG_Y, 10.0, survivor,)
            .is_some(),
        "ground queries still hit the plane after a body retirement"
    );
    let impacts = world.take_impacts();
    assert!(
        impacts.iter().any(|event| event.body == survivor),
        "the remaining body still reports its landing impact: {impacts:?}"
    );
}
