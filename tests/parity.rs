//! Parity golden snapshots (plan §4 R4, §5): the Bevy-era cross-engine goldens are kept as
//! regression locks for the single shipped rapier3d backend on the plain `PhysicsWorld` /
//! `Game` contract (no ECS, no engine schedule).
//!
//! Tolerance split (plan §5):
//! - `GroundHit` and velocity-class observables (`read_velocity` after undamped gravity, a
//!   one-step force response, `ImpactEvent::relative_speed` of an undamped drop) use the plan's
//!   1e-4 regression tolerance.
//! - Positions after N integration steps and contact points use the recorded solver tolerance.
//! - Damped/friction-driven dynamics keep the recorded 0.02-0.5 tolerances for the contact
//!   solver and friction combine rule.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::game::{self, Game};
use starter_kit_racing::math::{Quat, Vec3};
use starter_kit_racing::physics::{BodyConfig, BodyHandle, BodyShape, PhysicsWorld, VEHICLE_LAYER};
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::{ControllerStyle, VehicleInput, VehicleState};

const DT: f32 = 1.0 / 60.0;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);
/// The plan's regression tolerance for velocity-class observables (plan §5).
const PARITY_TOL: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual} (tolerance {tolerance})"
    );
}

/// Unique temporary directory removed when the test ends.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_parity_{pid}_{id}_{label}",
            pid = std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("the unique temp directory is created");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn physics_world() -> PhysicsWorld {
    let mut world = PhysicsWorld::new();
    world.set_gravity(Vec3::new(0.0, -9.81, 0.0));
    world
}

fn spawn_ground(world: &mut PhysicsWorld) -> BodyHandle {
    let tuning = Tuning::default();
    let ground = world.spawn_static_cuboid(
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    world.set_body_position(ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
    ground
}

/// A sphere body with the tuning's arcade values; `damped` selects the tuning's damping or none.
fn spawn_sphere(
    world: &mut PhysicsWorld,
    at: Vec3,
    gravity_scale: f32,
    damped: bool,
) -> BodyHandle {
    let tuning = Tuning::default();
    let (linear_damping, angular_damping) = if damped {
        (tuning.body_linear_damping, tuning.body_angular_damping)
    } else {
        (0.0, 0.0)
    };
    let body = world.spawn_body(BodyConfig {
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
    });
    world.set_body_position(body, at);
    body
}

fn step(world: &mut PhysicsWorld, steps: usize) {
    for _ in 0..steps {
        world.step(DT);
    }
}

/// Engine-scheme-independent observables: `GroundHit` and velocity-class results keep the plan's
/// 1e-4 regression tolerance.
#[test]
fn contract_observables_match_the_golden_snapshot_within_1e4() {
    let tuning = Tuning::default();

    // Ray hit on the flat static plane (after one fixed step initializes the backend colliders).
    let mut world = physics_world();
    spawn_ground(&mut world);
    let excluded = spawn_sphere(&mut world, Vec3::new(0.0, 100.0, 0.0), 0.0, false);
    world.step(DT);
    let hit = world
        .probe_ray(Vec3::new(0.25, 5.0, -0.25), Vec3::NEG_Y, 20.0, excluded)
        .expect("ray hits the plane");
    assert_close(hit.distance, 5.0, PARITY_TOL, "GroundHit::distance");
    assert_close(hit.point.x, 0.25, PARITY_TOL, "GroundHit::point.x");
    assert_close(hit.point.y, 0.0, PARITY_TOL, "GroundHit::point.y");
    assert_close(hit.point.z, -0.25, PARITY_TOL, "GroundHit::point.z");
    assert_close(hit.normal.x, 0.0, PARITY_TOL, "GroundHit::normal.x");
    assert_close(hit.normal.y, 1.0, PARITY_TOL, "GroundHit::normal.y");
    assert_close(hit.normal.z, 0.0, PARITY_TOL, "GroundHit::normal.z");

    // One fixed step of apply_force on a gravity-free body: v = F/m * dt = -20000/1000/60.
    let mut world = physics_world();
    let body = spawn_sphere(&mut world, Vec3::new(0.0, 10.0, 0.0), 0.0, false);
    world.write_linear_velocity(body, Vec3::ZERO);
    world.apply_force(body, Vec3::new(0.0, 0.0, -20_000.0));
    world.step(DT);
    let forced = world.read_velocity(body);
    assert_close(forced.linear.x, 0.0, PARITY_TOL, "forced velocity.x");
    assert_close(forced.linear.y, 0.0, PARITY_TOL, "forced velocity.y");
    assert_close(
        forced.linear.z,
        -20000.0 / tuning.body_mass / 60.0,
        PARITY_TOL,
        "forced velocity.z (v = F/m*dt)",
    );
    assert_close(
        world.body_transform(body).translation.y,
        10.0,
        PARITY_TOL,
        "a gravity-free forced body does not move along y",
    );

    // Undamped free fall (gravity_scale 1.5) for 30 fixed steps: velocity after N steps is
    // N * g * scale * dt (measured delta 1.4e-5).
    let mut world = physics_world();
    let falling = spawn_sphere(
        &mut world,
        Vec3::new(0.0, 10.0, 0.0),
        tuning.body_gravity_scale,
        false,
    );
    step(&mut world, 30);
    let fall_velocity = world.read_velocity(falling);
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
    // velocity (measured delta 1.1e-5).
    let mut world = physics_world();
    spawn_ground(&mut world);
    let dropping = spawn_sphere(
        &mut world,
        Vec3::new(0.0, 3.0, 0.0),
        tuning.body_gravity_scale,
        false,
    );
    step(&mut world, 240);
    let impacts = world.take_impacts();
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

/// Solver-dependent scenarios: positions, contact points and damped/friction-driven dynamics keep
/// the recorded tolerances from the Bevy-era golden snapshots.
#[test]
fn solver_dependent_scenarios_agree_within_tolerance() {
    let tuning = Tuning::default();

    // Damped free fall (tuning damping 0.1 linear / 4.0 angular).
    let mut world = physics_world();
    let falling = spawn_sphere(
        &mut world,
        Vec3::new(0.0, 10.0, 0.0),
        tuning.body_gravity_scale,
        true,
    );
    step(&mut world, 30);
    let fall_position = world.body_transform(falling).translation;
    let fall_velocity = world.read_velocity(falling);
    assert_close(fall_position.y, 8.175_516, 0.02, "damped free-fall y");
    assert_close(
        fall_velocity.linear.y,
        -7.170_776,
        0.02,
        "damped free-fall velocity.y",
    );

    // Damped drop impact.
    let mut world = physics_world();
    spawn_ground(&mut world);
    let dropping = spawn_sphere(
        &mut world,
        Vec3::new(0.0, 3.0, 0.0),
        tuning.body_gravity_scale,
        true,
    );
    step(&mut world, 240);
    let impacts = world.take_impacts();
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
    // controller math; physical position/velocity depend on the friction combine rule and contact
    // solver.
    let dir = TempDir::new("driven");
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let mut game = Game::with_style(tuning, ControllerStyle::Arcade, timer);
    let ground = game.physics.spawn_static_cuboid(
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics
        .set_body_position(ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
    // Scene queries observe freshly spawned geometry after one fixed step.
    game.physics.step(DT);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    game.physics.set_body_rotation(game.body, Quat::IDENTITY);
    game.physics.write_linear_velocity(game.body, Vec3::ZERO);
    game.physics.write_angular_velocity(game.body, Vec3::ZERO);
    game.vehicle_state = VehicleState::default();
    game.input = VehicleInput {
        throttle: 1.0,
        steer: 0.0,
    };

    for _ in 0..120 {
        game::fixed_tick(&mut game);
    }
    let position = game.physics.body_transform(game.body).translation;
    let velocity = game.physics.read_velocity(game.body);
    let state = game.vehicle_state;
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
        "the driven vehicle is grounded on the plane"
    );
}
