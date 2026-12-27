//! Scripted headless arcade scenarios (plan §4 R4 acceptance, §5): the real `Game` +
//! `PhysicsWorld` contract with no ECS or engine schedule.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::game::{self, Game};
use starter_kit_racing::math::{Quat, Transform, Vec3};
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::{
    ControllerStyle, VehicleInput, VehicleState, model_basis, model_transform_for,
};

const DT: f32 = 1.0 / 60.0;
static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_arcade_{pid}_{id}_{label}",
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

fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual} (tolerance {tolerance})"
    );
}

fn assert_vec_close(actual: Vec3, expected: Vec3, tolerance: f32, what: &str) {
    assert_close(actual.x, expected.x, tolerance, &format!("{what}.x"));
    assert_close(actual.y, expected.y, tolerance, &format!("{what}.y"));
    assert_close(actual.z, expected.z, tolerance, &format!("{what}.z"));
}

/// Headless game with an isolated lap-timer storage directory.
fn headless_game() -> (Game, TempDir) {
    let dir = TempDir::new("game");
    let tuning = Tuning::default();
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let game = Game::with_style(tuning, ControllerStyle::Arcade, timer);
    (game, dir)
}

fn set_input(game: &mut Game, throttle: f32, steer: f32) {
    game.input = VehicleInput { throttle, steer };
}

/// Spawns the 60×60 static ground plane with its top face at y = 0, syncs the query pipeline
/// with one fixed step, then places the arcade sphere at `at` at rest with default state.
fn spawn_ground_and_place(game: &mut Game, at: Vec3) {
    let tuning = game.tuning;
    let ground = game.physics.spawn_static_cuboid(
        Vec3::new(30.0, 0.5, 30.0),
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics
        .set_body_position(ground, Vec3::new(0.0, -0.5, 0.0));
    // Scene queries observe freshly spawned geometry after one fixed step.
    game.physics.step(DT);
    game.physics.set_body_position(game.body, at);
    game.physics.set_body_rotation(game.body, Quat::IDENTITY);
    game.physics.write_linear_velocity(game.body, Vec3::ZERO);
    game.physics.write_angular_velocity(game.body, Vec3::ZERO);
    game.vehicle_state = VehicleState::default();
}

fn run(game: &mut Game, ticks: usize) {
    for _ in 0..ticks {
        let _ = game::fixed_tick(game);
    }
}

fn translation(game: &Game) -> Vec3 {
    game.physics.body_transform(game.body).translation
}

#[test]
fn render_transform_interpolates_previous_and_current_pose_by_alpha() {
    let (mut game, _dir) = headless_game();
    let tuning = game.tuning;
    let initial = model_transform_for(
        Transform::from_translation(starter_kit_racing::track::VEHICLE_SPAWN),
        &VehicleState::default(),
        ControllerStyle::Arcade,
        &tuning,
    );

    // No ground: the controller leaves the input-gated state untouched and the body falls one
    // fixed step, so the previous and current model poses differ.
    game::fixed_tick(&mut game);
    let body = game.physics.body_transform(game.body);
    let current = model_transform_for(body, &game.vehicle_state, ControllerStyle::Arcade, &tuning);

    let at_zero = game.render_transform(0.0);
    let at_half = game.render_transform(0.5);
    let at_one = game.render_transform(1.0);
    assert_vec_close(
        at_zero.translation,
        initial.translation,
        1e-6,
        "alpha 0 uses the previous pose",
    );
    assert_vec_close(
        at_one.translation,
        current.translation,
        1e-6,
        "alpha 1 uses the current pose",
    );
    assert_vec_close(
        at_half.translation,
        initial.translation.lerp(current.translation, 0.5),
        1e-6,
        "alpha 0.5 lerps between previous and current",
    );
    assert_eq!(at_half.scale, Vec3::ONE, "model pose scale stays ONE");
}

#[test]
fn fixed_tick_drains_the_impact_queue_and_updates_the_lap_timer() {
    let (mut game, _dir) = headless_game();
    let tuning = game.tuning;
    // Spawn the ground and sync the scene query pipeline before scripting the step.
    let ground = game.physics.spawn_static_cuboid(
        Vec3::new(30.0, 0.5, 30.0),
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics
        .set_body_position(ground, Vec3::new(0.0, -0.5, 0.0));
    game.physics.step(DT);

    // Place the sphere just above the plane and give it downward speed so this fixed step starts
    // the ground contact and queues an impact event.
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.52, 0.0));
    game.physics
        .write_linear_velocity(game.body, Vec3::new(0.0, -2.0, 0.0));
    game.vehicle_state = VehicleState::default();
    set_input(&mut game, 1.0, 0.0);

    let impacts = game::fixed_tick(&mut game);
    assert!(
        impacts.iter().any(|event| event.body == game.body),
        "fixed_tick returns the impact started in its physics step: {impacts:?}"
    );
    assert!(
        game.physics.take_impacts().is_empty(),
        "fixed_tick drained the impact queue"
    );
    assert!(
        game.lap_timer.running && game.lap_timer.current_lap_time > 0.0,
        "fixed_tick advances the lap timer by one fixed step"
    );
}

#[test]
fn fixed_tick_respawns_a_fallen_vehicle_before_updating_the_lap_timer() {
    let (mut game, _dir) = headless_game();
    game.physics
        .write_linear_velocity(game.body, Vec3::new(1.0, -3.0, 0.5));
    game.physics
        .write_angular_velocity(game.body, Vec3::new(0.0, 2.0, 0.0));
    game.physics
        .set_body_position(game.body, Vec3::new(2.0, -12.0, 7.0));
    set_input(&mut game, 1.0, 0.0);

    game::fixed_tick(&mut game);

    let translation = translation(&game);
    assert_vec_close(
        translation,
        starter_kit_racing::track::VEHICLE_SPAWN,
        1e-4,
        "respawn returns the body to the spawn point",
    );
    let velocity = game.physics.read_velocity(game.body);
    assert_eq!(
        velocity.linear,
        Vec3::ZERO,
        "respawn zeroes linear velocity"
    );
    assert_eq!(
        velocity.angular,
        Vec3::ZERO,
        "respawn zeroes angular velocity"
    );
    assert_eq!(
        game.vehicle_state,
        VehicleState::default(),
        "respawn resets the vehicle state"
    );
    assert!(
        game.lap_timer.running && game.lap_timer.current_lap_time > 0.0,
        "lap timer updates after respawn"
    );
}

#[test]
fn sphere_falls_lands_on_the_plane_and_the_ground_ray_reports_ground() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 2.5, 0.0));

    // Airborne: gravity pulls it down and the ground ray (origin +0.5, length 1.2) cannot reach.
    run(&mut game, 5);
    let airborne_y = translation(&game).y;
    assert!(
        airborne_y < 2.5 && airborne_y > 1.5,
        "gravity pulls the sphere down while airborne, y = {airborne_y}"
    );
    assert!(
        !game.vehicle_state.grounded,
        "an airborne sphere 2 m above the plane is not grounded"
    );

    // Landing: the sphere rests on the plane at radius height, at rest, grounded.
    run(&mut game, 300);
    let landed = translation(&game);
    assert!(
        (landed.y - 0.5).abs() < 0.05,
        "sphere rests on the plane at radius height, y = {}",
        landed.y
    );
    let velocity = game.physics.read_velocity(game.body);
    assert!(
        velocity.linear.length() < 0.05,
        "resting sphere is at rest, velocity = {velocity:?}"
    );
    assert!(
        game.vehicle_state.grounded,
        "grounded flag is set on the plane"
    );

    // The probe itself: from body centre + (0, 0.5, 0) straight down, the plane is hit at y = 0.
    let origin = landed + Vec3::new(0.0, 0.5, 0.0);
    let hit = game
        .physics
        .probe_ray(origin, Vec3::NEG_Y, 1.2, game.body)
        .expect("the ground ray hits the plane");
    assert!(
        (hit.distance - origin.y).abs() < 0.05,
        "hit distance reaches the plane, distance = {}, origin y = {}",
        hit.distance,
        origin.y
    );
    assert!(
        hit.normal.dot(Vec3::Y) > 0.99,
        "plane normal points up, normal = {}",
        hit.normal
    );
    assert!(
        hit.point.y.abs() < 0.05,
        "hit point lies on the plane, y = {}",
        hit.point.y
    );
    assert!(
        game.physics
            .probe_ray(Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y, 1.2, game.body)
            .is_none(),
        "a 1.2 m probe from y = 5.0 does not reach the plane"
    );
}

#[test]
fn sphere_drives_forward_on_throttle_and_converges_to_plan_speed() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 1.0, 0.0);

    run(&mut game, 180);
    let state = game.vehicle_state;
    let position = translation(&game);

    assert!(
        state.speed > 0.9,
        "plan speed converges to the throttle target 1.0, speed = {}",
        state.speed
    );
    assert!(
        position.z > 0.5,
        "positive throttle drives the sphere forward along +Z at heading 0 (the JS reference's `_forward.set(0, 0, 1)`), z = {}",
        position.z
    );
    assert!(
        state.heading.abs() < 1e-3,
        "no steering input leaves the heading unchanged, heading = {}",
        state.heading
    );
    assert!(
        (position.y - 0.5).abs() < 0.05,
        "the sphere stays on the plane, y = {}",
        position.y
    );
    assert!(state.grounded, "driving sphere is grounded");
    assert!(
        state.acceleration > 0.5,
        "acceleration readout follows the speed, acceleration = {}",
        state.acceleration
    );
}

#[test]
fn steering_is_speed_scaled() {
    // Standstill: speed 0 → grip floor 0.2 → target yaw rate -0.8 rad/s.
    let (mut slow_game, _slow_dir) = headless_game();
    spawn_ground_and_place(&mut slow_game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut slow_game, 0.0, 1.0);
    run(&mut slow_game, 60);
    let slow_state = slow_game.vehicle_state;

    // Full speed: speed 1.0 → grip 1.0 → target yaw rate -4 rad/s.
    let (mut fast_game, _fast_dir) = headless_game();
    spawn_ground_and_place(&mut fast_game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut fast_game, 1.0, 1.0);
    run(&mut fast_game, 60);
    let fast_state = fast_game.vehicle_state;

    assert!(
        slow_state.grounded && fast_state.grounded,
        "both steering cases run on the plane"
    );
    assert!(
        slow_state.steer < -0.6 && slow_state.steer > -1.0,
        "standstill yaw rate settles near the -0.8 grip-floor target, steer = {}",
        slow_state.steer
    );
    assert!(
        fast_state.steer < -3.0 && fast_state.steer > -4.0,
        "full-speed yaw rate settles near the -4 target, steer = {}",
        fast_state.steer
    );
    assert!(
        slow_state.heading < -0.05 && fast_state.heading < -1.0,
        "right steer turns the heading negative in both cases: slow = {}, fast = {}",
        slow_state.heading,
        fast_state.heading
    );
    assert!(
        fast_state.heading < slow_state.heading * 3.0,
        "speed-scaled grip makes full speed turn much faster: slow = {}, fast = {}",
        slow_state.heading,
        fast_state.heading
    );
}

#[test]
fn surface_normal_alignment_keeps_up_vertical_on_flat_ground() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 2.5, 0.0));

    // Airborne: no probe hit, so the alignment state is untouched.
    run(&mut game, 5);
    let airborne = game.vehicle_state;
    assert!(!airborne.grounded, "still airborne after 5 frames");
    assert!(
        airborne.up.dot(Vec3::Y) > 0.999,
        "airborne up stays at +Y, up = {}",
        airborne.up
    );

    // Landed on the flat plane: the hit normal is +Y already, so up stays +Y.
    run(&mut game, 300);
    let landed = game.vehicle_state;
    assert!(landed.grounded, "grounded on the plane");
    assert!(
        landed.up.dot(Vec3::Y) > 0.999,
        "flat ground keeps up at +Y, up = {}",
        landed.up
    );
    assert!(
        (landed.up.length() - 1.0).abs() < 1e-3,
        "the alignment up vector is normalised, |up| = {}",
        landed.up.length()
    );
}

#[test]
fn landing_frame_clears_throttle_and_resets_the_body_offset() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 2.5, 0.0));
    set_input(&mut game, 1.0, 0.0);
    let tuning = game.tuning;
    // Deviate the body child offset so the reset can be observed.
    game.vehicle_state.body_offset = Vec3::new(0.0, 0.9, 0.0);

    let mut frames = 0;
    while !game.vehicle_state.grounded && frames < 600 {
        let _ = game::fixed_tick(&mut game);
        frames += 1;
    }
    let landed = game.vehicle_state;
    assert!(landed.grounded, "the vehicle landed within 600 frames");
    assert_eq!(
        landed.body_offset, tuning.landing_body_offset,
        "the landing frame resets the body child offset to (0, 0.1, 0)"
    );
    assert!(
        landed.speed == 0.0,
        "the landing frame clears the throttle (Godot `input.z = 0`), speed = {}",
        landed.speed
    );

    // The next frame reads the throttle again and the offset is no longer reset.
    let _ = game::fixed_tick(&mut game);
    let after = game.vehicle_state;
    assert!(
        after.speed > 0.05,
        "throttle applies again on the frame after landing, speed = {}",
        after.speed
    );
    assert_eq!(
        after.body_offset, tuning.landing_body_offset,
        "grounded frames keep the offset"
    );
}

#[test]
fn model_offset_is_applied_to_the_render_pose() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 1.0, 0.0);

    run(&mut game, 120);
    let body = translation(&game);
    let visual = game.render_transform(1.0);
    let tuning = game.tuning;

    assert_close(visual.translation.x, body.x, 1e-4, "model offset x");
    assert_close(
        visual.translation.y,
        body.y - tuning.model_offset_y,
        1e-4,
        "model offset y",
    );
    assert_close(visual.translation.z, body.z, 1e-4, "model offset z");
    assert!(
        game.vehicle_state.grounded,
        "the model offset is asserted on the plane where the vehicle is grounded"
    );
    assert!(
        (visual.rotation * Vec3::Y).dot(Vec3::Y) > 0.999,
        "flat ground leaves the model up at +Y, up = {}",
        visual.rotation * Vec3::Y
    );
}

#[test]
fn fallen_vehicle_respawns_at_the_spawn_point_with_a_reset_state() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(2.0, 0.5, 7.0));

    // Live driving state, then drop the body below the track (JS threshold y < -10).
    game.vehicle_state = VehicleState {
        speed: 0.8,
        acceleration: 0.6,
        steer: -1.5,
        heading: 1.2,
        grounded: true,
        up: Vec3::new(0.2, 0.9, 0.0).normalize(),
        body_offset: Vec3::new(0.0, 0.1, 0.0),
    };
    game.physics
        .write_angular_velocity(game.body, Vec3::new(0.0, 2.0, 0.0));
    game.physics
        .write_linear_velocity(game.body, Vec3::new(1.0, -3.0, 0.5));
    game.physics
        .set_body_position(game.body, Vec3::new(2.0, -12.0, 7.0));

    let _ = game::fixed_tick(&mut game);

    let respawned = translation(&game);
    assert!(
        (respawned.x - 3.5).abs() < 1e-3 && (respawned.z - 5.0).abs() < 1e-3,
        "respawn returns the body to the JS spawn x/z [3.5, 5], at {respawned}"
    );
    assert!(
        (respawned.y - 0.5).abs() < 0.05,
        "respawn y is 0.5, at y = {}",
        respawned.y
    );
    let velocity = game.physics.read_velocity(game.body);
    assert!(
        velocity.linear.x.abs() < 1e-3 && velocity.linear.z.abs() < 1e-3,
        "linear velocity is zeroed on respawn, velocity = {velocity:?}"
    );
    assert!(
        velocity.angular.length() < 1e-3,
        "angular velocity is zeroed on respawn, velocity = {velocity:?}"
    );
    assert_eq!(
        game.vehicle_state,
        VehicleState::default(),
        "respawn resets speed, acceleration, steer, heading, up and the body offset"
    );

    // Driving resumes and no second respawn happens once the vehicle is above the threshold.
    set_input(&mut game, 1.0, 0.0);
    run(&mut game, 60);
    let after = translation(&game);
    assert!(
        after.z > 5.2,
        "the respawned vehicle drives forward again, z = {}",
        after.z
    );
    assert!(
        game.vehicle_state.grounded,
        "the respawned vehicle is grounded again"
    );
}

#[test]
fn straight_line_run_reaches_and_holds_steady_plan_speed() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 1.0, 0.0);

    // 120 fixed frames = 2 s at 60 Hz: inside the 60x60 plane (z ~ 12.9 at the end).
    run(&mut game, 120);
    let settled_state = game.vehicle_state;
    let settled_velocity = game.physics.read_velocity(game.body).linear;
    let settled_position = translation(&game);

    run(&mut game, 30);
    let held_state = game.vehicle_state;
    let held_velocity = game.physics.read_velocity(game.body).linear;
    let held_position = translation(&game);

    assert!(
        settled_state.grounded && held_state.grounded,
        "the run stays grounded on the plane"
    );
    assert!(
        settled_state.speed > 0.999,
        "plan speed converges to the throttle target 1.0, speed = {}",
        settled_state.speed
    );
    assert!(
        (held_state.speed - settled_state.speed).abs() < 1e-3,
        "steady plan speed holds: {} -> {}",
        settled_state.speed,
        held_state.speed
    );
    assert!(
        settled_state.heading.abs() < 1e-3 && held_state.heading.abs() < 1e-3,
        "no steer input keeps the heading at 0, heading = {} -> {}",
        settled_state.heading,
        held_state.heading
    );
    assert!(
        settled_position.x.abs() < 1e-2 && held_position.x.abs() < 1e-2,
        "the run stays on the straight line x = 0: x = {} -> {}",
        settled_position.x,
        held_position.x
    );
    assert!(
        (held_position.y - 0.5).abs() < 0.05,
        "the sphere rides at radius height, y = {}",
        held_position.y
    );
    assert!(
        settled_velocity.length() > 9.0 && held_velocity.length() > 9.0,
        "physical travel speed reaches a steady ~10.5 m/s: {} -> {}",
        settled_velocity.length(),
        held_velocity.length()
    );
    assert!(
        (held_velocity.length() - settled_velocity.length()).abs() < 1.5,
        "physical travel speed is steady over 30 frames: {} -> {}",
        settled_velocity.length(),
        held_velocity.length()
    );
    assert!(
        held_position.z - settled_position.z > 4.0,
        "the sphere covers ground along +Z: z = {} -> {}",
        settled_position.z,
        held_position.z
    );
    assert!(
        settled_state.acceleration > 0.9,
        "the acceleration readout follows the speed, acceleration = {}",
        settled_state.acceleration
    );
}

#[test]
fn wall_hit_reduces_speed_and_logs_one_impact() {
    let (mut game, _dir) = headless_game();
    spawn_ground_and_place(&mut game, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 1.0, 0.0);

    // Reach steady speed first; `fixed_tick` drains the landing contact events so the wall
    // impact is clean.
    run(&mut game, 120);
    let cruising_velocity = game.physics.read_velocity(game.body).linear.length();
    let ahead = translation(&game);
    assert!(
        cruising_velocity > 9.0,
        "the vehicle cruises before the wall, |v| = {cruising_velocity}"
    );

    // Wall ahead on the line of travel: face 2.5 m past the sphere, 4x1.5 half extents.
    let wall = game
        .physics
        .spawn_static_cuboid(Vec3::new(4.0, 1.5, 0.5), 0.0, 0.1);
    let wall_center_z = ahead.z + 3.0;
    game.physics
        .set_body_position(wall, Vec3::new(ahead.x, 1.5, wall_center_z));
    let wall_face_z = wall_center_z - 0.5;

    let mut impacts = Vec::new();
    for _ in 0..120 {
        let tick_impacts = game::fixed_tick(&mut game);
        impacts.extend(
            tick_impacts
                .into_iter()
                .filter(|event| event.body == game.body),
        );
    }

    let stopped_position = translation(&game);
    let stopped_velocity = game.physics.read_velocity(game.body).linear;
    let stopped_state = game.vehicle_state;

    assert!(
        !impacts.is_empty(),
        "the wall hit logs at least one ImpactEvent for the vehicle"
    );
    let hardest = impacts
        .iter()
        .map(|event| event.relative_speed)
        .fold(0.0_f32, f32::max);
    assert!(
        hardest > 5.0,
        "the first contact approaches at cruising speed, relative speed = {hardest}"
    );
    assert!(
        stopped_velocity.length() < 0.5,
        "the wall reduces physical travel speed from {cruising_velocity:.3} to {}",
        stopped_velocity.length()
    );
    assert!(
        stopped_state.grounded,
        "the vehicle stays on the plane against the wall"
    );
    assert!(
        stopped_position.z <= wall_face_z - 0.5 + 0.05,
        "the sphere rests before the wall face ({} - radius 0.5), z = {}",
        wall_face_z,
        stopped_position.z
    );
    assert!(
        stopped_position.z > wall_face_z - 1.0,
        "the sphere actually reached the wall, z = {}",
        stopped_position.z
    );
    assert!(
        stopped_state.speed > 0.99,
        "plan speed keeps tracking the held throttle (Godot parity: the wall does not reset it), speed = {}",
        stopped_state.speed
    );
}

#[test]
fn surface_normal_alignment_tilts_up_toward_a_sloped_ground() {
    let (mut game, _dir) = headless_game();
    // A wide ramp tilted 0.3 rad about X: its top normal is rotation_x(0.3) * +Y.
    let tuning = game.tuning;
    let ramp_rotation = Quat::from_rotation_x(0.3);
    let ramp = game.physics.spawn_static_cuboid(
        Vec3::new(20.0, 0.5, 20.0),
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics.set_body_rotation(ramp, ramp_rotation);
    game.physics
        .set_body_position(ramp, Vec3::new(0.0, -0.5, 0.0));
    // Scene queries observe freshly spawned geometry after one fixed step.
    game.physics.step(DT);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 1.5, 0.0));
    game.physics.set_body_rotation(game.body, Quat::IDENTITY);
    game.physics.write_linear_velocity(game.body, Vec3::ZERO);
    game.physics.write_angular_velocity(game.body, Vec3::ZERO);
    game.vehicle_state = VehicleState::default();

    let ramp_normal = ramp_rotation * Vec3::Y;
    assert!(
        ramp_normal.dot(Vec3::Y) > 0.9 && ramp_normal.z > 0.2,
        "the ramp normal is tilted inside the alignment gate, normal = {ramp_normal}"
    );

    run(&mut game, 60);

    let aligned = game.vehicle_state;
    assert!(
        aligned.grounded,
        "the sphere is probing the tilted ground, grounded = {}",
        aligned.grounded
    );
    assert!(
        aligned.up.dot(ramp_normal) > 0.99,
        "up slerps toward the ramp normal, up = {} vs normal = {}",
        aligned.up,
        ramp_normal
    );
    assert!(
        aligned.up.dot(Vec3::Y) < 0.99,
        "up is no longer world up on the ramp, up = {}",
        aligned.up
    );
    // The model basis follows the tilt: its y axis is the aligned up.
    let basis = model_basis(aligned.heading, aligned.up);
    assert!(
        (basis * Vec3::Y).dot(aligned.up) > 0.999,
        "the model basis y axis equals the aligned up"
    );
}
