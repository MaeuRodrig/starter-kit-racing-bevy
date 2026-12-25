//! Cross-feature parity suite (plan §5 M3 acceptance, §6).
//!
//! One scripted scenario per observable family, measured only through the contract services. The
//! test runs unchanged under both Cargo features (`avian` default and `rapier`), so every golden
//! value below is produced by both engines within the recorded tolerance.
//!
//! Tolerance split (measured on both builds; the plan's 1e-4 tolerance applies to velocity-class
//! observables, which are engine-scheme independent):
//! - `GroundHit` and velocity observables (`read_velocity` after undamped gravity, a one-step
//!   force response, `ImpactEvent::relative_speed` of an undamped drop) agree within 1e-4: the
//!   gravity/force integration and ray cast are structurally the same in both engines.
//! - Positions after N integration steps and contact points are position-scheme dependent: they
//!   differ by ~1e-2 across the two engines, so `solver_dependent_scenarios_agree_within_tolerance`
//!   asserts them with a documented tolerance (measured delta in parentheses).
//! - Damped/friction-driven dynamics (damping law, friction combine rule, contact solver) differ
//!   by 0.1–3 % (measured deltas in the comments); both engines still pass the shared behavioural
//!   contract suite in `tests/physics.rs`.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::scene::ScenePlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;

use starter_kit_racing::config::Tuning;
use starter_kit_racing::physics::{
    self, BodyConfig, BodyShape, ImpactQueue, PhysicsBackendPlugin, PhysicsStepSet, VEHICLE_LAYER,
};
use starter_kit_racing::vehicle::{
    ControllerStyle, GroundRay, VehicleBody, VehicleInput, VehicleState, arcade,
};

const FIXED_DT_SECS: f64 = 1.0 / 60.0;
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);

/// The plan's cross-engine tolerance for velocity-class observables (plan §5 M3, §6).
const PARITY_TOL: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual} (tolerance {tolerance})"
    );
}

fn headless_app() -> App {
    let tuning = Tuning::default();
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        PhysicsBackendPlugin,
        AssetPlugin::default(),
        MeshPlugin,
        ScenePlugin,
    ));
    app.insert_resource(tuning);
    app.insert_resource(Time::<Fixed>::from_hz(tuning.fixed_hz));
    app.insert_resource(ControllerStyle::Arcade);
    app.init_resource::<VehicleInput>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.add_systems(
        FixedUpdate,
        arcade::drive
            .in_set(PhysicsStepSet::PreStep)
            .run_if(resource_equals(ControllerStyle::Arcade)),
    );
    app.finish();
    app
}

fn spawn_ground(app: &mut App) -> Entity {
    let tuning = Tuning::default();
    let world = app.world_mut();
    let ground = physics::spawn_static_cuboid(
        world,
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    physics::set_body_position(world, ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
    ground
}

/// A sphere body with the tuning's arcade values; `damped` selects the tuning's damping or none.
fn spawn_sphere(app: &mut App, at: Vec3, gravity_scale: f32, damped: bool) -> Entity {
    let tuning = Tuning::default();
    let (linear_damping, angular_damping) = if damped {
        (tuning.body_linear_damping, tuning.body_angular_damping)
    } else {
        (0.0, 0.0)
    };
    let world = app.world_mut();
    let body = physics::spawn_body(
        world,
        BodyConfig {
            shape: BodyShape::Sphere {
                radius: tuning.sphere_radius,
            },
            mass: tuning.body_mass,
            friction: tuning.body_friction,
            restitution: tuning.body_restitution,
            gravity_scale,
            linear_damping,
            angular_damping,
            ccd: tuning.body_ccd,
            layer: VEHICLE_LAYER,
        },
    );
    physics::set_body_position(world, body, at);
    body
}

fn spawn_vehicle(app: &mut App, at: Vec3) -> Entity {
    let tuning = Tuning::default();
    let body = spawn_sphere(app, at, tuning.body_gravity_scale, true);
    app.world_mut().entity_mut(body).insert((
        VehicleBody,
        GroundRay {
            origin: tuning.ground_ray_origin,
            dir: Dir3::NEG_Y,
            max: tuning.ground_ray_length,
        },
        VehicleState::default(),
    ));
    body
}

fn set_input(app: &mut App, throttle: f32, steer: f32) {
    let mut input = app.world_mut().resource_mut::<VehicleInput>();
    input.throttle = throttle;
    input.steer = steer;
}

fn run(app: &mut App, updates: usize) {
    for _ in 0..updates {
        app.update();
    }
}

fn translation(app: &App, entity: Entity) -> Vec3 {
    app.world()
        .get::<Transform>(entity)
        .expect("entity has a Transform")
        .translation
}

/// Engine-scheme-independent observables: `GroundHit` and velocity-class results agree within the
/// plan's 1e-4 tolerance across both backends.
#[test]
fn contract_observables_match_the_golden_snapshot_within_1e4() {
    let tuning = Tuning::default();

    // Ray hit on the flat static plane (after one fixed step initializes the backend colliders).
    let mut app = headless_app();
    spawn_ground(&mut app);
    let excluded = app.world_mut().spawn_empty().id();
    run(&mut app, 2);
    let hit = physics::probe_ray(
        app.world_mut(),
        Vec3::new(0.25, 5.0, -0.25),
        Dir3::NEG_Y,
        20.0,
        excluded,
    )
    .expect("ray hits the plane");
    assert_close(hit.distance, 5.0, PARITY_TOL, "GroundHit::distance");
    assert_close(hit.point.x, 0.25, PARITY_TOL, "GroundHit::point.x");
    assert_close(hit.point.y, 0.0, PARITY_TOL, "GroundHit::point.y");
    assert_close(hit.point.z, -0.25, PARITY_TOL, "GroundHit::point.z");
    assert_close(hit.normal.x, 0.0, PARITY_TOL, "GroundHit::normal.x");
    assert_close(hit.normal.y, 1.0, PARITY_TOL, "GroundHit::normal.y");
    assert_close(hit.normal.z, 0.0, PARITY_TOL, "GroundHit::normal.z");

    // One fixed step of apply_force on a gravity-free body: v = F/m * dt = -20000/1000/60.
    let mut app = headless_app();
    let body = spawn_sphere(&mut app, Vec3::new(0.0, 10.0, 0.0), 0.0, false);
    run(&mut app, 1);
    physics::write_linear_velocity(app.world_mut(), body, Vec3::ZERO);
    physics::apply_force(app.world_mut(), body, Vec3::new(0.0, 0.0, -20_000.0));
    run(&mut app, 1);
    let forced = physics::read_velocity(app.world(), body);
    assert_close(forced.linear.x, 0.0, PARITY_TOL, "forced velocity.x");
    assert_close(forced.linear.y, 0.0, PARITY_TOL, "forced velocity.y");
    assert_close(
        forced.linear.z,
        -20000.0 / tuning.body_mass / 60.0,
        PARITY_TOL,
        "forced velocity.z (v = F/m*dt)",
    );
    assert_close(
        translation(&app, body).y,
        10.0,
        PARITY_TOL,
        "a gravity-free forced body does not move along y",
    );

    // Undamped free fall (gravity_scale 1.5) for 30 fixed steps: the velocity after N steps is
    // N * g * scale * dt in both engines (measured delta 1.4e-5).
    let mut app = headless_app();
    let falling = spawn_sphere(
        &mut app,
        Vec3::new(0.0, 10.0, 0.0),
        tuning.body_gravity_scale,
        false,
    );
    run(&mut app, 31);
    let fall_velocity = physics::read_velocity(app.world(), falling);
    assert_close(
        fall_velocity.linear.y,
        -7.357_508,
        PARITY_TOL,
        "undamped free-fall velocity.y after 30 steps",
    );
    assert_close(
        fall_velocity.linear.x,
        0.0,
        PARITY_TOL,
        "free-fall velocity.x",
    );
    assert_close(
        fall_velocity.linear.z,
        0.0,
        PARITY_TOL,
        "free-fall velocity.z",
    );

    // Undamped drop onto the plane: the approach speed of the first contact is the pre-step fall
    // velocity, identical within 1e-4 across engines (measured delta 1.1e-5).
    let mut app = headless_app();
    spawn_ground(&mut app);
    let dropping = spawn_sphere(
        &mut app,
        Vec3::new(0.0, 3.0, 0.0),
        tuning.body_gravity_scale,
        false,
    );
    run(&mut app, 240);
    let impacts = {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        physics::take_impacts(&mut queue)
    };
    let impact = impacts
        .iter()
        .find(|event| event.body == dropping)
        .expect("one impact event names the falling sphere");
    assert_close(
        impact.relative_speed,
        8.583_761,
        PARITY_TOL,
        "ImpactEvent::relative_speed of the undamped drop",
    );
}

/// Solver-dependent scenarios: the two engines use different position integration and damping
/// laws, so positions and damped/friction-driven dynamics are asserted with the measured
/// cross-engine delta recorded in each tolerance.
#[test]
fn solver_dependent_scenarios_agree_within_tolerance() {
    let tuning = Tuning::default();

    // Damped free fall (tuning damping 0.1 linear / 4.0 angular):
    // measured delta y 5.2e-3, v 6.8e-3 between engines.
    let mut app = headless_app();
    let falling = spawn_sphere(
        &mut app,
        Vec3::new(0.0, 10.0, 0.0),
        tuning.body_gravity_scale,
        true,
    );
    run(&mut app, 31);
    let fall_position = translation(&app, falling);
    let fall_velocity = physics::read_velocity(app.world(), falling);
    assert_close(fall_position.y, 8.175_516, 0.02, "damped free-fall y");
    assert_close(
        fall_velocity.linear.y,
        -7.170_776,
        0.02,
        "damped free-fall velocity.y",
    );

    // Damped drop impact: measured delta relative_speed 8.1e-3, point.y 3.1e-3.
    let mut app = headless_app();
    spawn_ground(&mut app);
    let dropping = spawn_vehicle(&mut app, Vec3::new(0.0, 3.0, 0.0));
    run(&mut app, 240);
    let impacts = {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        physics::take_impacts(&mut queue)
    };
    assert_eq!(impacts.len(), 1, "one contact event for one drop");
    let impact = impacts
        .iter()
        .find(|event| event.body == dropping)
        .expect("the impact event names the falling sphere");
    assert_close(
        impact.relative_speed,
        8.562_444,
        0.05,
        "damped impact relative speed",
    );
    assert_close(impact.point.x, 0.0, 0.05, "damped impact point.x");
    assert_close(impact.point.y, -0.057_496, 0.05, "damped impact point.y");
    assert_close(impact.point.z, 0.0, 0.05, "damped impact point.z");

    // Arcade straight-line drive for 120 fixed frames on the plane. The plan-speed readout is
    // controller math (measured delta 4.2e-7); physical position/velocity depend on the friction
    // combine rule and contact solver (measured deltas: z 0.233, velocity.z 0.346, angular.x 0.304).
    let mut app = headless_app();
    spawn_ground(&mut app);
    let driven = spawn_vehicle(&mut app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut app, 1.0, 0.0);
    run(&mut app, 121);
    let position = translation(&app, driven);
    let velocity = physics::read_velocity(app.world(), driven);
    let state = *app
        .world()
        .get::<VehicleState>(driven)
        .expect("vehicle has a VehicleState");
    assert_close(position.x, 0.0, 0.02, "driven position.x");
    assert_close(position.y, 0.492, 0.02, "driven position.y");
    assert_close(position.z, 13.179, 0.5, "driven position.z");
    assert_close(velocity.linear.x, 0.0, 0.02, "driven velocity.x");
    assert_close(velocity.linear.y, -0.173, 0.05, "driven velocity.y");
    assert_close(velocity.linear.z, 10.695, 0.5, "driven velocity.z");
    assert_close(velocity.angular.x, 20.445, 0.5, "driven angular.x");
    assert_close(state.speed, 0.999_996, 1e-4, "driven plan speed");
    assert_close(
        state.acceleration,
        0.974,
        0.01,
        "driven acceleration readout",
    );
    assert!(
        state.grounded,
        "the driven vehicle is grounded on the plane in both engines"
    );
}
