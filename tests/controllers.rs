//! Headless controller suite (plan §6): both `ControllerStyle`s on the linked backend.
//!
//! Runs under both features: `cargo test` (avian) and
//! `cargo test --no-default-features --features rapier`.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::scene::ScenePlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;

use starter_kit_racing::config::Tuning;
use starter_kit_racing::physics::{
    self, BodyShape, PhysicsBackendPlugin, PhysicsStepSet, VEHICLE_LAYER, VehicleVisualTransform,
};
use starter_kit_racing::vehicle::controller::{self, ActiveController};
use starter_kit_racing::vehicle::{
    ControllerStyle, GroundRay, Vehicle, VehicleBody, VehicleInput, VehicleState, arcade,
    suspension,
};

const FIXED_DT_SECS: f64 = 1.0 / 60.0;
/// Golden tolerance for float comparisons (plan §6).
const TOL: f32 = 1e-4;
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

fn headless_app(style: ControllerStyle) -> App {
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
    app.init_asset::<StandardMaterial>();
    app.insert_resource(tuning);
    app.insert_resource(Time::<Fixed>::from_hz(tuning.fixed_hz));
    app.insert_resource(style);
    app.init_resource::<VehicleInput>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.add_systems(
        FixedUpdate,
        (
            controller::apply_style_switch.before(PhysicsStepSet::PreStep),
            arcade::drive
                .in_set(PhysicsStepSet::PreStep)
                .run_if(resource_equals(ControllerStyle::Arcade)),
            suspension::drive
                .in_set(PhysicsStepSet::PreStep)
                .run_if(resource_equals(ControllerStyle::Suspension)),
        ),
    );
    app.finish();
    app
}

/// Spawns the 60×60 static ground plane with its top face at y = 0.
fn spawn_ground(app: &mut App) {
    let tuning = Tuning::default();
    let world = app.world_mut();
    let ground = physics::spawn_static_cuboid(
        world,
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    physics::set_body_position(world, ground, Vec3::new(0.0, -GROUND_HALF_EXTENTS.y, 0.0));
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

fn body_entity(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<VehicleBody>>()
        .iter(app.world())
        .next()
        .expect("a vehicle body exists")
}

fn translation(app: &App, entity: Entity) -> Vec3 {
    app.world()
        .get::<Transform>(entity)
        .expect("entity has a Transform")
        .translation
}

fn state(app: &App, entity: Entity) -> VehicleState {
    *app.world()
        .get::<VehicleState>(entity)
        .expect("entity has VehicleState")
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
fn spawn_vehicle_body_attaches_the_shared_contract_components() {
    let mut app = headless_app(ControllerStyle::Suspension);
    let position = Vec3::new(3.5, 0.5, 5.0);
    let body =
        controller::spawn_vehicle_body(app.world_mut(), ControllerStyle::Suspension, position);

    let spawned_at = translation(&app, body);
    let world = app.world();
    assert!(world.get::<Vehicle>(body).is_some(), "Vehicle marker");
    assert!(
        world.get::<VehicleBody>(body).is_some(),
        "VehicleBody marker"
    );
    assert!(
        world.get::<GroundRay>(body).is_some(),
        "GroundRay component"
    );
    assert!(
        world.get::<VehicleState>(body).is_some(),
        "VehicleState component"
    );
    assert!(
        world.get::<VehicleVisualTransform>(body).is_some(),
        "VehicleVisualTransform component"
    );
    assert_eq!(
        world.get::<ActiveController>(body),
        Some(&ActiveController(ControllerStyle::Suspension)),
        "style marker"
    );
    assert_eq!(spawned_at, position, "spawn position");
}

#[test]
fn style_switch_rebuilds_the_body_in_place_and_keeps_the_mesh() {
    let mut app = headless_app(ControllerStyle::Arcade);
    spawn_ground(&mut app);

    let spawn = Vec3::new(3.5, 0.5, 5.0);
    let body = controller::spawn_vehicle_body(app.world_mut(), ControllerStyle::Arcade, spawn);
    let mesh: Handle<Mesh> = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Sphere::new(0.5));
    let material: Handle<StandardMaterial> = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial::default());
    app.world_mut()
        .entity_mut(body)
        .insert((Mesh3d(mesh.clone()), MeshMaterial3d(material.clone())));

    // Let the arcade sphere settle on the ground at the Godot height (radius 0.5).
    set_input(&mut app, 0.0, 0.0);
    run(&mut app, 120);
    let arcade_entity = body_entity(&mut app);
    let before = translation(&app, arcade_entity);
    // Rest height is solver-dependent: the contact solver leaves ~1e-4 of penetration slop
    // (rapier rests at 0.499897, avian at 0.5), so this seat check uses the parity suite's
    // looser solver tolerance rather than the 1e-4 golden gate.
    assert!(
        (before.y - 0.5).abs() < 1e-3,
        "arcade sphere rests at its radius: {}",
        before.y
    );
    // Runtime switch: no restart, no new spawn call from the caller. The rebuild spans two fixed
    // steps (despawn, then spawn after the old collider is gone from the engine's world).
    app.insert_resource(ControllerStyle::Suspension);
    run(&mut app, 2);
    let switched = body_entity(&mut app);
    assert_ne!(
        switched, arcade_entity,
        "the body entity is rebuilt for the new shape"
    );
    assert_eq!(
        app.world().get::<ActiveController>(switched),
        Some(&ActiveController(ControllerStyle::Suspension)),
        "the new body carries the suspension style marker"
    );
    let after = translation(&app, switched);
    assert_close(after.x, before.x, "switch keeps x");
    assert_close(after.z, before.z, "switch keeps z");
    assert!(
        (after.y - before.y).abs() < 0.05,
        "switch keeps the height (one gravity step): before {before}, after {after}"
    );
    assert_eq!(
        app.world().get::<Mesh3d>(switched).map(|m| m.0.id()),
        Some(mesh.id()),
        "the placeholder mesh handle follows the rebuilt body"
    );
    assert_eq!(
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(switched)
            .map(|m| m.0.id()),
        Some(material.id()),
        "the placeholder material handle follows the rebuilt body"
    );
    assert!(
        app.world().get_entity(arcade_entity).is_err(),
        "the old body entity is despawned"
    );

    // And back: switching to Arcade rebuilds the sphere body again.
    app.insert_resource(ControllerStyle::Arcade);
    run(&mut app, 2);
    let back = body_entity(&mut app);
    assert_ne!(back, switched, "switching back rebuilds the body");
    assert_eq!(
        app.world().get::<ActiveController>(back),
        Some(&ActiveController(ControllerStyle::Arcade)),
        "arcade marker restored"
    );
    let back_position = translation(&app, back);
    assert_close(back_position.x, before.x, "return switch keeps x");
    assert_close(back_position.z, before.z, "return switch keeps z");
}

#[test]
fn style_switch_does_nothing_while_the_style_is_unchanged() {
    let mut app = headless_app(ControllerStyle::Arcade);
    spawn_ground(&mut app);
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Arcade,
        Vec3::new(0.0, 8.0, 0.0),
    );
    run(&mut app, 30);
    assert_eq!(
        body_entity(&mut app),
        body,
        "the body survives unchanged steps"
    );
    let before = translation(&app, body);
    run(&mut app, 30);
    assert_eq!(body_entity(&mut app), body, "still the same entity");
    assert!(
        translation(&app, body).y < before.y,
        "it falls under gravity"
    );
    let _ = state(&app, body);
}

// --- T3: suspension controller (S1, S2, S4, S5, S6, S7) ----------------------------------------

#[test]
fn suspension_rests_at_the_expected_ride_height_without_sinking_or_oscillating() {
    let mut app = headless_app(ControllerStyle::Suspension);
    spawn_ground(&mut app);
    let t = Tuning::default();
    // The real spawn height: 0.5 m above the ground (track::VEHICLE_SPAWN). A hard drop from
    // much higher exceeds the 0.15 m travel and bottoms the chassis out on its collider.
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Suspension,
        Vec3::new(0.0, 0.5, 0.0),
    );
    set_input(&mut app, 0.0, 0.0);

    let expected_ride = t.chassis_center_y
        - (t.body_mass * t.gravity * t.body_gravity_scale) / (4.0 * t.suspension_stiffness);
    assert_close(expected_ride, 0.3955, "expected static ride height");
    let bump_stop = t.chassis_center_y - t.suspension_travel;

    let mut min_y = f32::INFINITY;
    let mut last_heights = Vec::with_capacity(60);
    for step in 0..240 {
        app.update();
        let y = translation(&app, body).y;
        min_y = min_y.min(y);
        if step >= 180 {
            last_heights.push(y);
        }
    }

    let final_y = translation(&app, body).y;
    let s = state(&app, body);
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
    let mut app = headless_app(ControllerStyle::Suspension);
    spawn_ground(&mut app);
    let t = Tuning::default();
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Suspension,
        Vec3::new(0.0, 0.5, 0.0),
    );
    set_input(&mut app, 0.0, 0.0);
    run(&mut app, 120);
    assert!(state(&app, body).grounded, "settled before driving");

    set_input(&mut app, 0.6, 0.0);
    run(&mut app, 119);
    let v_before_last = physics::read_velocity(app.world(), body).linear;
    app.update();
    let v = physics::read_velocity(app.world(), body).linear;
    let s = state(&app, body);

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
    let mut app = headless_app(ControllerStyle::Suspension);
    spawn_ground(&mut app);
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Suspension,
        Vec3::new(0.0, 0.5, 0.0),
    );
    set_input(&mut app, 0.0, 0.0);
    run(&mut app, 120);
    let heading_before = state(&app, body).heading;

    set_input(&mut app, 0.6, 1.0);
    run(&mut app, 60);

    let s = state(&app, body);
    let body_up = app
        .world()
        .get::<Transform>(body)
        .expect("body has a Transform")
        .rotation
        * Vec3::Y;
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
    let mut app = headless_app(ControllerStyle::Suspension);
    spawn_ground(&mut app);
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Suspension,
        Vec3::new(0.0, 0.5, 0.0),
    );

    let mut min_up_y = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let sample = |app: &mut App, min_up_y: &mut f32, min_y: &mut f32, max_y: &mut f32| {
        let transform = *app
            .world()
            .get::<Transform>(body)
            .expect("body has a Transform");
        let up_y = (transform.rotation * Vec3::Y).y;
        *min_up_y = min_up_y.min(up_y);
        *min_y = min_y.min(transform.translation.y);
        *max_y = max_y.max(transform.translation.y);
    };

    set_input(&mut app, 0.8, 0.0);
    for _ in 0..180 {
        app.update();
        sample(&mut app, &mut min_up_y, &mut min_y, &mut max_y);
    }
    let heading_start = state(&app, body).heading;

    set_input(&mut app, 0.8, 1.0);
    for _ in 0..150 {
        app.update();
        sample(&mut app, &mut min_up_y, &mut min_y, &mut max_y);
    }

    let s = state(&app, body);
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
    let mut app = headless_app(ControllerStyle::Suspension);
    spawn_ground(&mut app);
    let body = controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Suspension,
        Vec3::new(0.0, 0.5, 0.0),
    );
    let t = Tuning::default();
    set_input(&mut app, 0.0, 0.0);
    run(&mut app, 120);

    set_input(&mut app, 1.0, 0.0);
    run(&mut app, 180);
    let forward_before = physics::read_velocity(app.world(), body).linear.z;
    assert!(
        forward_before > 1.0,
        "moving forward before braking: {forward_before} m/s"
    );

    set_input(&mut app, -1.0, 0.0);
    let mut stopped = false;
    let mut reversed = false;
    for _ in 0..120 {
        app.update();
        let forward = physics::read_velocity(app.world(), body).linear.z;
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

#[test]
fn both_styles_produce_vehicle_state_the_presentation_consumes_unchanged() {
    let t = Tuning::default();
    for style in [ControllerStyle::Arcade, ControllerStyle::Suspension] {
        let mut app = headless_app(style);
        spawn_ground(&mut app);
        let body = controller::spawn_vehicle_body(app.world_mut(), style, Vec3::new(0.0, 0.5, 0.0));
        set_input(&mut app, 0.5, 0.0);
        run(&mut app, 60);

        let s = state(&app, body);
        assert_state_finite(&s, &format!("{style:?}"));
        assert!(
            (0.0..=1.0).contains(&s.speed),
            "{style:?} speed {} in 0..=1",
            s.speed
        );
        assert!(s.grounded, "{style:?} grounded");
        assert_close(s.up.length(), 1.0, &format!("{style:?} up unit length"));

        let body_transform = *app
            .world()
            .get::<Transform>(body)
            .expect("body has a Transform");
        let model = starter_kit_racing::vehicle::visuals::model_transform(body_transform, &s, &t);
        assert!(
            model.translation.is_finite(),
            "{style:?} model translation {} finite",
            model.translation
        );
        assert!(
            model.rotation.is_finite(),
            "{style:?} model rotation finite"
        );
        let basis = Mat3::from_quat(model.rotation);
        for axis in [basis.x_axis, basis.y_axis, basis.z_axis] {
            assert!(
                axis.is_finite() && (axis.length() - 1.0).abs() < TOL,
                "{style:?} model basis axis {axis} is unit"
            );
        }
        assert!(
            basis.x_axis.dot(basis.y_axis).abs() < TOL
                && basis.y_axis.dot(basis.z_axis).abs() < TOL
                && basis.z_axis.dot(basis.x_axis).abs() < TOL,
            "{style:?} model basis is orthonormal"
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
    let mut app = headless_app(ControllerStyle::Arcade);
    spawn_ground(&mut app);
    controller::spawn_vehicle_body(
        app.world_mut(),
        ControllerStyle::Arcade,
        Vec3::new(3.5, 0.5, 5.0),
    );
    set_input(&mut app, 0.0, 0.0);
    run(&mut app, 60);

    app.insert_resource(ControllerStyle::Suspension);
    run(&mut app, 240);
    let body = body_entity(&mut app);
    let y = translation(&app, body).y;
    let s = state(&app, body);
    assert!(
        (y - 0.3955).abs() < 0.03,
        "suspension ride height after switch: {y}"
    );
    assert!(s.grounded, "suspension grounded after switch");

    set_input(&mut app, 0.6, 0.0);
    run(&mut app, 120);
    let forward = physics::read_velocity(app.world(), body).linear.z;
    assert!(forward > 3.0, "suspension forward speed {forward} m/s");

    app.insert_resource(ControllerStyle::Arcade);
    run(&mut app, 2);
    let arcade_body = body_entity(&mut app);
    assert_eq!(
        app.world().get::<ActiveController>(arcade_body),
        Some(&ActiveController(ControllerStyle::Arcade)),
        "body rebuilt as the arcade sphere"
    );
    set_input(&mut app, 0.5, 0.0);
    run(&mut app, 90);
    let arcade_state = state(&app, arcade_body);
    assert!(
        arcade_state.speed > 0.1,
        "arcade plan speed {} after switch back",
        arcade_state.speed
    );
}
