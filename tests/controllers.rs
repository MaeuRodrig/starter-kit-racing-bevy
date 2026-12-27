//! Headless controller suite (plan §6): the pure controller seam, the ordered controller
//! dispatch, both controller styles on the linked physics backend and the runtime style switch.

use std::fs;
use std::path::{Path, PathBuf};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::Game;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::math::{Quat, Transform, Vec3};
use starter_kit_racing::physics::{BodyShape, VEHICLE_LAYER};
use starter_kit_racing::track::cells::TRACK_CELLS;
use starter_kit_racing::vehicle::controller;
use starter_kit_racing::vehicle::{
    ControllerStyle, VehicleInput, VehicleState, model_offset_y_for, model_transform_for,
};

const DT: f32 = 1.0 / 60.0;
/// Golden tolerance for float comparisons (plan §6).
const TOL: f32 = 1e-4;
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_controllers_{}_{label}",
            std::process::id()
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

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Builds a headless game for `style` with an isolated lap timer storage directory.
fn headless_game(style: ControllerStyle) -> (Game, TempDir) {
    let dir = TempDir::new("game");
    let tuning = Tuning::default();
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let game = Game::with_style(tuning, style, timer);
    (game, dir)
}

/// Spawns the 60×60 static ground plane with its top face at y = 0.
fn spawn_ground(game: &mut Game) {
    let tuning = Tuning::default();
    let ground = game.physics.spawn_static_cuboid(
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    game.physics
        .set_body_position(ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
}

fn set_input(game: &mut Game, throttle: f32, steer: f32) {
    game.input = VehicleInput { throttle, steer };
}

/// Runs the ordered fixed step through the style dispatcher: controller first, then the physics
/// step.
fn step_frame(game: &mut Game, style: ControllerStyle) {
    assert_eq!(
        game.controller_style, style,
        "the headless game was built with the requested controller style"
    );
    controller::drive(game);
    game.physics.step(DT);
}

fn run(game: &mut Game, style: ControllerStyle, updates: usize) {
    for _ in 0..updates {
        step_frame(game, style);
    }
}

fn translation(game: &Game) -> Vec3 {
    game.physics.body_transform(game.body).translation
}

/// Runs the ordered fixed tick through `Game`'s style dispatcher.
fn run_fixed(game: &mut Game, ticks: usize) {
    for _ in 0..ticks {
        let _ = starter_kit_racing::game::fixed_tick(game);
    }
}

/// Places the current vehicle body at `position`, unrotated and at rest, with default state.
fn place_vehicle(game: &mut Game, position: Vec3) {
    game.physics.set_body_position(game.body, position);
    game.physics.set_body_rotation(game.body, Quat::IDENTITY);
    game.physics.write_linear_velocity(game.body, Vec3::ZERO);
    game.physics.write_angular_velocity(game.body, Vec3::ZERO);
    game.vehicle_state = VehicleState::default();
}

fn assert_model_basis_is_valid(rotation: Quat, what: &str) {
    let axes = [rotation * Vec3::X, rotation * Vec3::Y, rotation * Vec3::Z];
    for axis in axes {
        assert!(
            axis.is_finite() && (axis.length() - 1.0).abs() < TOL,
            "{what}: model basis axis {axis} is unit"
        );
    }
    assert!(
        axes[0].dot(axes[1]).abs() < TOL
            && axes[1].dot(axes[2]).abs() < TOL
            && axes[2].dot(axes[0]).abs() < TOL,
        "{what}: model basis is orthonormal"
    );
}

fn assert_state_finite(s: &VehicleState, what: &str) {
    assert!(s.speed.is_finite(), "{what}: speed {}", s.speed);
    assert!(
        s.acceleration.is_finite(),
        "{what}: acceleration {}",
        s.acceleration
    );
    assert!(s.steer.is_finite(), "{what}: steer {}", s.steer);
    assert!(s.heading.is_finite(), "{what}: heading {}", s.heading);
    assert!(s.up.is_finite(), "{what}: up {}", s.up);
    assert!(
        s.body_offset.is_finite(),
        "{what}: body_offset {}",
        s.body_offset
    );
}

// --- T2: controller seam (S1, S3, S4) -----------------------------------------------------------

#[test]
fn controller_style_defaults_to_arcade() {
    assert_eq!(ControllerStyle::default(), ControllerStyle::Arcade);
}

#[test]
fn body_config_selects_the_body_shape_per_style() {
    let t = Tuning::default();

    let arcade = controller::body_config(ControllerStyle::Arcade, &t);
    assert_eq!(
        arcade.shape,
        BodyShape::Sphere {
            radius: t.sphere_radius
        },
        "arcade keeps the Godot sphere"
    );
    assert_close(arcade.friction, 5.0, "arcade friction");
    assert_close(arcade.angular_damping, 4.0, "arcade angular damping");
    assert_eq!(arcade.layer, VEHICLE_LAYER);
    assert!(arcade.ccd);

    let suspension = controller::body_config(ControllerStyle::Suspension, &t);
    assert_eq!(
        suspension.shape,
        BodyShape::Cuboid {
            half_extents: t.chassis_half_extents
        },
        "suspension uses the measured chassis cuboid"
    );
    assert_close(suspension.friction, 0.0, "chassis collider adds no grip");
    assert_close(
        suspension.angular_damping,
        2.0,
        "suspension angular damping",
    );
    // Shared by both styles: Godot mass 1000, gravity scale 1.5, damping 0.1, restitution 0.1.
    for config in [arcade, suspension] {
        assert_close(config.mass, 1000.0, "mass");
        assert_close(config.gravity_scale, 1.5, "gravity scale");
        assert_close(config.linear_damping, 0.1, "linear damping");
        assert_close(config.restitution, 0.1, "restitution");
    }
}

#[test]
fn spawn_vehicle_body_attaches_the_shared_contract_state() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    let position = Vec3::new(3.5, 0.5, 5.0);
    let body = controller::spawn_vehicle_body(&mut game, ControllerStyle::Suspension, position);

    let spawned_at = game.physics.body_transform(body).translation;
    assert_eq!(game.body, body, "game tracks the spawned body handle");
    assert_eq!(
        game.controller_style,
        ControllerStyle::Suspension,
        "controller style recorded"
    );
    let tuning = Tuning::default();
    assert_eq!(
        game.ground_ray.origin, tuning.ground_ray_origin,
        "ground ray origin"
    );
    assert_eq!(game.ground_ray.dir, Vec3::NEG_Y, "ground ray direction");
    assert_eq!(
        game.ground_ray.max, tuning.ground_ray_length,
        "ground ray length"
    );
    assert_eq!(
        game.vehicle_state,
        VehicleState::default(),
        "fresh VehicleState"
    );
    assert_eq!(spawned_at, position, "spawn position");
}

#[test]
fn arcade_drive_reads_the_ground_probe_and_updates_state_and_angular_velocity() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    spawn_ground(&mut game);
    let t = Tuning::default();
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    // Scene queries observe freshly spawned geometry after one fixed step.
    game.physics.step(DT);
    set_input(&mut game, 1.0, 0.0);

    // Landing edge: grounded becomes true while the previous state was airborne, clearing the
    // throttle for that step and resetting the body child offset.
    step_frame(&mut game, ControllerStyle::Arcade);
    let landed = game.vehicle_state;
    assert!(landed.grounded, "ground ray hits the plane");
    assert_eq!(landed.speed, 0.0, "landing edge clears the throttle");
    assert_eq!(
        landed.body_offset, t.landing_body_offset,
        "landing edge resets the body child offset"
    );
    assert!(landed.up.y > 0.99, "up stays aligned with the plane normal");

    // Grounded now: throttle accelerates the plan speed and adds drive torque.
    step_frame(&mut game, ControllerStyle::Arcade);
    let driving = game.vehicle_state;
    assert!(driving.grounded, "still grounded while driving");
    assert_close(driving.speed, 0.1, "speed_step(0, 1, 1/60)");
    assert!(driving.acceleration > 0.0, "acceleration readout smoothed");
    assert_close(driving.steer, 0.0, "no steer input keeps yaw rate zero");
    let angular = game.physics.read_velocity(game.body).angular;
    assert!(
        angular.x > 0.0,
        "drive torque adds angular velocity about the model right axis, got {angular:?}"
    );
}

// --- T3: suspension controller (S1, S2, S4, S5, S6, S7) ----------------------------------------

#[test]
fn suspension_rests_at_the_expected_ride_height_without_sinking_or_oscillating() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    let t = Tuning::default();
    // The real spawn height: 0.5 m above the ground (track::VEHICLE_SPAWN). A hard drop from
    // much higher exceeds the 0.15 m travel and bottoms the chassis out on its collider.
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 0.0, 0.0);

    let expected_ride = t.chassis_center_y
        - (t.body_mass * t.gravity * t.body_gravity_scale) / (4.0 * t.suspension_stiffness);
    assert_close(expected_ride, 0.3955, "expected static ride height");
    let bump_stop = t.chassis_center_y - t.suspension_travel;

    let mut min_y = f32::INFINITY;
    let mut last_heights = Vec::with_capacity(60);
    for step in 0..240 {
        step_frame(&mut game, ControllerStyle::Suspension);
        let y = translation(&game).y;
        min_y = min_y.min(y);
        if step >= 180 {
            last_heights.push(y);
        }
    }

    let final_y = translation(&game).y;
    let s = game.vehicle_state;
    assert!(
        (final_y - expected_ride).abs() < 0.01,
        "final y {final_y} settles at expected ride height {expected_ride}"
    );
    assert!(
        min_y > bump_stop,
        "min y {min_y} stays above the bump stop {bump_stop}"
    );
    let min_last = last_heights.iter().copied().fold(f32::INFINITY, f32::min);
    let max_last = last_heights
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        max_last - min_last < 2e-3,
        "settled height variation {} over the last 60 steps",
        max_last - min_last
    );
    assert!(s.grounded, "grounded at rest");
    assert_state_finite(&s, "suspension at rest");
}

#[test]
fn suspension_drives_forward_and_reports_the_plan_speed_contract() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    let t = Tuning::default();
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 0.0, 0.0);
    run(&mut game, ControllerStyle::Suspension, 120);
    assert!(game.vehicle_state.grounded, "settled before driving");

    set_input(&mut game, 0.6, 0.0);
    run(&mut game, ControllerStyle::Suspension, 119);
    let v_before_last = game.physics.read_velocity(game.body).linear;
    step_frame(&mut game, ControllerStyle::Suspension);
    let v = game.physics.read_velocity(game.body).linear;
    let s = game.vehicle_state;

    assert!(
        v.dot(Vec3::Z) > 3.0,
        "forward speed {} exceeds 3 m/s",
        v.dot(Vec3::Z)
    );
    let expected_speed = (v_before_last.length() / t.plan_speed_reference).clamp(0.0, 1.0);
    assert_close(s.speed, expected_speed, "state.speed matches clamp(|v|/25)");
    assert!(s.grounded, "grounded while driving");
    // The alignment rule slerps 0.2 per step toward the ground normal, so engine pitch torque
    // leaves a small residual tilt; the up vector stays essentially world up and unit length.
    assert!(
        s.up.y > 0.99 && (s.up.length() - 1.0).abs() < 1e-3,
        "state.up stays aligned with world up, got {}",
        s.up
    );
}

#[test]
fn suspension_steers_with_the_input_direction() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut game, 0.0, 0.0);
    run(&mut game, ControllerStyle::Suspension, 120);
    let heading_before = game.vehicle_state.heading;

    set_input(&mut game, 0.6, 1.0);
    run(&mut game, ControllerStyle::Suspension, 60);

    let s = game.vehicle_state;
    let body_up = game.physics.body_transform(game.body).rotation * Vec3::Y;
    assert!(
        s.steer < 0.0,
        "positive steer input gives negative yaw rate"
    );
    assert!(
        s.heading < heading_before - 0.05,
        "heading decreased: before {heading_before}, after {}",
        s.heading
    );
    assert!(
        body_up.y > 0.99,
        "chassis stays upright while steering: up.y {}",
        body_up.y
    );
}

#[test]
fn suspension_corners_without_tipping_at_moderate_speed() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));

    let mut min_up_y = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let sample = |game: &Game, min_up_y: &mut f32, min_y: &mut f32, max_y: &mut f32| {
        let transform = game.physics.body_transform(game.body);
        let up_y = (transform.rotation * Vec3::Y).y;
        *min_up_y = min_up_y.min(up_y);
        *min_y = min_y.min(transform.translation.y);
        *max_y = max_y.max(transform.translation.y);
    };

    set_input(&mut game, 0.8, 0.0);
    for _ in 0..180 {
        step_frame(&mut game, ControllerStyle::Suspension);
        sample(&game, &mut min_up_y, &mut min_y, &mut max_y);
    }
    let heading_start = game.vehicle_state.heading;

    set_input(&mut game, 0.8, 1.0);
    for _ in 0..150 {
        step_frame(&mut game, ControllerStyle::Suspension);
        sample(&game, &mut min_up_y, &mut min_y, &mut max_y);
    }

    let s = game.vehicle_state;
    assert!(
        min_up_y > 0.95,
        "chassis never tips over: min up.y {min_up_y}"
    );
    assert!(
        min_y >= 0.30 && max_y <= 0.50,
        "ride height stays between 0.30 and 0.50: [{min_y}, {max_y}]"
    );
    assert!(
        (s.heading - heading_start).abs() > 0.2,
        "heading turns more than 0.2 rad: start {heading_start}, end {}",
        s.heading
    );
    assert_state_finite(&s, "suspension cornering");
}

#[test]
fn suspension_brakes_to_a_stop_and_reverses_at_low_speed() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    game.physics
        .set_body_position(game.body, Vec3::new(0.0, 0.5, 0.0));
    let t = Tuning::default();
    set_input(&mut game, 0.0, 0.0);
    run(&mut game, ControllerStyle::Suspension, 120);

    set_input(&mut game, 1.0, 0.0);
    run(&mut game, ControllerStyle::Suspension, 180);
    let forward_before = game.physics.read_velocity(game.body).linear.z;
    assert!(
        forward_before > 1.0,
        "moving forward before braking: {forward_before} m/s"
    );

    set_input(&mut game, -1.0, 0.0);
    let mut stopped = false;
    let mut reversed = false;
    for _ in 0..120 {
        step_frame(&mut game, ControllerStyle::Suspension);
        let forward = game.physics.read_velocity(game.body).linear.z;
        if forward.abs() < t.reverse_speed_threshold {
            stopped = true;
        }
        if stopped && forward < -0.05 {
            reversed = true;
            break;
        }
    }
    assert!(
        stopped,
        "brakes to |v| < {} m/s within 120 steps",
        t.reverse_speed_threshold
    );
    assert!(reversed, "reverses at low speed after stopping");
}

// --- R5: runtime controller-style switch and shared presentation contract -----------------------

#[test]
fn style_switch_rebuilds_the_body_in_place_and_keeps_the_mesh() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    spawn_ground(&mut game);
    game.physics.step(DT);
    place_vehicle(&mut game, Vec3::new(3.5, 0.5, 5.0));

    // Let the arcade sphere settle on the ground at the Godot height (radius 0.5).
    set_input(&mut game, 0.0, 0.0);
    run_fixed(&mut game, 120);
    let arcade_body = game.body;
    let before = translation(&game);
    // Rest height is solver-dependent: rapier leaves ~1e-4 of penetration slop, so this seat
    // check uses the parity suite's looser solver tolerance.
    assert!(
        (before.y - 0.5).abs() < 1e-3,
        "arcade sphere rests at its radius: {}",
        before.y
    );

    // A non-identity orientation pins that the rebuild preserves the body orientation.
    let orientation = Quat::from_rotation_y(0.3);
    game.physics.set_body_rotation(arcade_body, orientation);
    controller::switch_controller_style(&mut game, ControllerStyle::Suspension);
    let switched = game.body;
    assert_ne!(
        switched, arcade_body,
        "the body is rebuilt for the new shape"
    );
    assert_eq!(
        game.controller_style,
        ControllerStyle::Suspension,
        "the style switches to suspension"
    );
    assert_eq!(
        game.physics.body_transform(arcade_body),
        Transform::IDENTITY,
        "the retired arcade body is removed from the physics world"
    );
    let switched_transform = game.physics.body_transform(switched);
    let after = switched_transform.translation;
    assert_close(after.x, before.x, "switch keeps x");
    assert_close(after.z, before.z, "switch keeps z");
    assert!(
        (after.y - before.y).abs() < 0.05,
        "switch keeps the height (one gravity step): before {before}, after {after}"
    );
    assert_close(
        switched_transform.rotation.y,
        orientation.y,
        "switch keeps the orientation yaw",
    );

    // Macroquad keeps the vehicle model in the shared `gfx` asset library, not on the physics
    // body handle, so "keeps the mesh" means the rebuilt body still drives the model pose: the
    // render transform stays finite and orthonormal for the new style offset.
    run_fixed(&mut game, 1);
    let body_transform = game.physics.body_transform(game.body);
    let model = model_transform_for(
        body_transform,
        &game.vehicle_state,
        game.controller_style,
        &game.tuning,
    );
    assert!(
        model.translation.is_finite(),
        "rebuilt body still produces a finite model translation"
    );
    assert_model_basis_is_valid(model.rotation, "switched model");
    assert_eq!(model.scale, Vec3::ONE, "model pose scale stays ONE");
    let rendered = game.render_transform(1.0);
    assert_close(
        rendered.translation.y,
        model.translation.y,
        "render pose follows the switched body and style offset",
    );

    // And back: switching to Arcade rebuilds the sphere body again.
    controller::switch_controller_style(&mut game, ControllerStyle::Arcade);
    let back = game.body;
    assert_ne!(back, switched, "switching back rebuilds the body");
    assert_eq!(
        game.controller_style,
        ControllerStyle::Arcade,
        "arcade style restored"
    );
    assert_eq!(
        game.physics.body_transform(switched),
        Transform::IDENTITY,
        "the retired suspension body is removed from the physics world"
    );
    let back_position = translation(&game);
    assert_close(back_position.x, before.x, "return switch keeps x");
    assert_close(back_position.z, before.z, "return switch keeps z");
}

#[test]
fn style_switch_does_nothing_while_the_style_is_unchanged() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    spawn_ground(&mut game);
    game.physics.step(DT);
    place_vehicle(&mut game, Vec3::new(0.0, 8.0, 0.0));
    let body = game.body;
    run_fixed(&mut game, 30);
    assert_eq!(game.body, body, "the body survives unchanged steps");
    let before = translation(&game);

    controller::switch_controller_style(&mut game, ControllerStyle::Arcade);
    assert_eq!(game.body, body, "same-style switch keeps the body handle");
    assert_eq!(
        game.controller_style,
        ControllerStyle::Arcade,
        "same-style switch keeps the style"
    );
    run_fixed(&mut game, 30);
    assert_eq!(game.body, body, "still the same body handle");
    assert!(
        translation(&game).y < before.y,
        "it falls under gravity after the no-op switch"
    );
    assert_state_finite(&game.vehicle_state, "arcade falling");
}

#[test]
fn both_styles_produce_vehicle_state_the_presentation_consumes_unchanged() {
    let t = Tuning::default();
    for style in [ControllerStyle::Arcade, ControllerStyle::Suspension] {
        let (mut game, _dir) = headless_game(style);
        spawn_ground(&mut game);
        game.physics.step(DT);
        place_vehicle(&mut game, Vec3::new(0.0, 0.5, 0.0));
        set_input(&mut game, 0.5, 0.0);
        run_fixed(&mut game, 60);

        let s = game.vehicle_state;
        assert_state_finite(&s, &format!("{style:?}"));
        assert!(
            (0.0..=1.0).contains(&s.speed),
            "{style:?} speed {} in 0..=1",
            s.speed
        );
        assert!(s.grounded, "{style:?} grounded");
        assert_close(s.up.length(), 1.0, &format!("{style:?} up unit length"));

        let body_transform = game.physics.body_transform(game.body);
        let model = model_transform_for(body_transform, &s, style, &t);
        assert!(
            model.translation.is_finite(),
            "{style:?} model translation {} finite",
            model.translation
        );
        assert!(
            model.rotation.is_finite(),
            "{style:?} model rotation finite"
        );
        assert_model_basis_is_valid(model.rotation, &format!("{style:?}"));
        assert_eq!(model.scale, Vec3::ONE, "{style:?} model scale stays ONE");
        assert_close(
            model.translation.y,
            body_transform.translation.y - model_offset_y_for(style, &t),
            &format!("{style:?} per-style model offset"),
        );

        let distance = starter_kit_racing::camera::speed_distance(s.speed, &t);
        assert!(
            distance >= t.camera_distance_near && distance <= t.camera_distance_far,
            "{style:?} camera distance {distance} within near..far"
        );
    }
}

#[test]
fn runtime_switch_drives_without_restart() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    spawn_ground(&mut game);
    game.physics.step(DT);
    place_vehicle(&mut game, Vec3::new(3.5, 0.5, 5.0));
    set_input(&mut game, 0.0, 0.0);
    run_fixed(&mut game, 60);
    let arcade_body = game.body;

    controller::switch_controller_style(&mut game, ControllerStyle::Suspension);
    assert_eq!(
        game.controller_style,
        ControllerStyle::Suspension,
        "runtime switch selects suspension"
    );
    assert_ne!(game.body, arcade_body, "runtime switch rebuilds the body");
    assert_eq!(
        game.physics.body_transform(arcade_body),
        Transform::IDENTITY,
        "the retired arcade body is removed from the world"
    );
    run_fixed(&mut game, 240);
    let body = game.body;
    let y = translation(&game).y;
    let s = game.vehicle_state;
    assert!(
        (y - 0.3955).abs() < 0.03,
        "suspension ride height after switch: {y}"
    );
    assert!(s.grounded, "suspension grounded after switch");

    set_input(&mut game, 0.6, 0.0);
    run_fixed(&mut game, 120);
    let forward = game.physics.read_velocity(body).linear.z;
    assert!(forward > 3.0, "suspension forward speed {forward} m/s");

    controller::switch_controller_style(&mut game, ControllerStyle::Arcade);
    let arcade_body = game.body;
    assert_eq!(
        game.controller_style,
        ControllerStyle::Arcade,
        "second runtime switch selects arcade"
    );
    assert_ne!(arcade_body, body, "switching back rebuilds the body");
    assert_eq!(
        game.physics.body_transform(body),
        Transform::IDENTITY,
        "the retired suspension body is removed from the world"
    );
    run_fixed(&mut game, 2);
    set_input(&mut game, 0.5, 0.0);
    run_fixed(&mut game, 90);
    let arcade_state = game.vehicle_state;
    assert!(
        arcade_state.speed > 0.1,
        "arcade plan speed {} after switch back",
        arcade_state.speed
    );
}

#[test]
fn fixed_tick_runs_the_suspension_controller_and_captures_the_render_pose() {
    let (mut game, _dir) = headless_game(ControllerStyle::Suspension);
    spawn_ground(&mut game);
    game.physics.step(DT);
    place_vehicle(&mut game, Vec3::new(0.0, 0.5, 0.0));

    set_input(&mut game, 0.8, 0.0);
    run_fixed(&mut game, 120);
    let body = translation(&game);
    let s = game.vehicle_state;

    assert!(s.grounded, "suspension fixed tick stays grounded");
    assert!(
        s.speed > 0.1,
        "suspension fixed tick drives, speed = {}",
        s.speed
    );
    assert!(
        body.z > 0.5,
        "suspension fixed tick drives along +Z, z = {}",
        body.z
    );
    let visual = game.render_transform(1.0);
    assert_close(
        visual.translation.y,
        body.y - game.tuning.suspension_model_offset_y,
        "render pose captures the suspension model offset",
    );
    assert_model_basis_is_valid(visual.rotation, "suspension fixed tick");
    assert!(
        game.lap_timer.running,
        "fixed tick keeps the lap timer running"
    );
}
