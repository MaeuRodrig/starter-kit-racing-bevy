//! Headless Avian acceptance suite for plan milestone M0 (S6).
//!
//! Spawns the real backend and the Arcade controller with `MinimalPlugins` and steps fixed
//! frames; every assertion is made through the public contract services or game components.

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
    VehicleVisualTransform, VelocitySnapshot,
};
use starter_kit_racing::vehicle::{
    ControllerStyle, GroundRay, VehicleBody, VehicleInput, VehicleState, arcade, model_basis,
};

const FIXED_DT_SECS: f64 = 1.0 / 60.0;

/// Golden tolerance for float comparisons (plan §6).
const TOL: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < TOL,
        "expected {expected}, got {actual}"
    );
}
const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);

fn headless_app() -> App {
    let tuning = Tuning::default();
    let mut app = App::new();
    // The extra asset/mesh/scene plugins mirror the backend's own headless test app: the
    // backend's default features include mesh colliders and scene support.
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

/// Spawns the 60×60 static ground plane with its top face at y = 0.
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

/// Spawns the arcade sphere vehicle at `at` with its ground ray and state.
fn spawn_vehicle(app: &mut App, at: Vec3) -> Entity {
    let tuning = Tuning::default();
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
            gravity_scale: tuning.body_gravity_scale,
            linear_damping: tuning.body_linear_damping,
            angular_damping: tuning.body_angular_damping,
            ccd: tuning.body_ccd,
            layer: VEHICLE_LAYER,
        },
    );
    physics::set_body_position(world, body, at);
    world.entity_mut(body).insert((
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

fn state(app: &App, entity: Entity) -> VehicleState {
    *app.world()
        .get::<VehicleState>(entity)
        .expect("vehicle has a VehicleState")
}

#[test]
fn sphere_falls_lands_on_the_plane_and_the_ground_ray_reports_ground() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 2.5, 0.0));

    // Airborne: gravity pulls it down and the ground ray (origin +0.5, length 1.2) cannot reach.
    run(&mut app, 5);
    let airborne_y = translation(&app, vehicle).y;
    assert!(
        airborne_y < 2.5 && airborne_y > 1.5,
        "gravity pulls the sphere down while airborne, y = {airborne_y}"
    );
    assert!(
        !state(&app, vehicle).grounded,
        "an airborne sphere 2 m above the plane is not grounded"
    );

    // Landing: the sphere rests on the plane at radius height, at rest, grounded.
    run(&mut app, 300);
    let landed = translation(&app, vehicle);
    assert!(
        (landed.y - 0.5).abs() < 0.05,
        "sphere rests on the plane at radius height, y = {}",
        landed.y
    );
    let velocity = physics::read_velocity(app.world(), vehicle);
    assert!(
        velocity.linear.length() < 0.05,
        "resting sphere is at rest, velocity = {velocity:?}"
    );
    assert!(
        state(&app, vehicle).grounded,
        "grounded flag is set on the plane"
    );

    // The probe itself: from body centre + (0, 0.5, 0) straight down, the plane is hit at y = 0.
    let origin = landed + Vec3::new(0.0, 0.5, 0.0);
    let hit = physics::probe_ray(app.world_mut(), origin, Dir3::NEG_Y, 1.2, vehicle)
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
        physics::probe_ray(
            app.world_mut(),
            Vec3::new(0.0, 5.0, 0.0),
            Dir3::NEG_Y,
            1.2,
            vehicle
        )
        .is_none(),
        "a 1.2 m probe from y = 5.0 does not reach the plane"
    );
}

#[test]
fn sphere_drives_forward_on_throttle_and_converges_to_plan_speed() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut app, 1.0, 0.0);

    run(&mut app, 180);
    let state = state(&app, vehicle);
    let position = translation(&app, vehicle);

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
    let mut slow_app = headless_app();
    spawn_ground(&mut slow_app);
    let slow = spawn_vehicle(&mut slow_app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut slow_app, 0.0, 1.0);
    run(&mut slow_app, 60);
    let slow_state = state(&slow_app, slow);

    // Full speed: speed 1.0 → grip 1.0 → target yaw rate -4 rad/s.
    let mut fast_app = headless_app();
    spawn_ground(&mut fast_app);
    let fast = spawn_vehicle(&mut fast_app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut fast_app, 1.0, 1.0);
    run(&mut fast_app, 60);
    let fast_state = state(&fast_app, fast);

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
fn velocity_and_transform_services_round_trip() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let body = spawn_vehicle(&mut app, Vec3::new(0.0, 5.0, 0.0));
    let visual = app
        .world_mut()
        .spawn(VehicleVisualTransform::default())
        .id();

    assert_eq!(
        physics::read_velocity(app.world(), body),
        VelocitySnapshot::default(),
        "a freshly spawned body is at rest"
    );

    let spin = Vec3::new(1.0, 2.0, 3.0);
    physics::write_angular_velocity(app.world_mut(), body, spin);
    assert_eq!(
        physics::read_velocity(app.world(), body).angular,
        spin,
        "write_angular_velocity is read back unchanged"
    );

    let push = Vec3::new(-2.0, 0.5, 4.0);
    physics::write_linear_velocity(app.world_mut(), body, push);
    assert_eq!(
        physics::read_velocity(app.world(), body).linear,
        push,
        "write_linear_velocity is read back unchanged"
    );

    physics::mirror_transforms(app.world_mut(), body, visual);
    let mirrored = *app
        .world()
        .get::<VehicleVisualTransform>(visual)
        .expect("mirror_transforms writes the visual target");
    assert_eq!(
        mirrored.0.translation,
        Vec3::new(0.0, 5.0, 0.0),
        "mirror_transforms copies the body translation"
    );
    assert_eq!(
        mirrored.0.translation,
        translation(&app, body),
        "mirrored transform equals the body transform"
    );
}

#[test]
fn apply_force_pushes_and_apply_force_at_point_torques_the_body() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let pushed = spawn_vehicle(&mut app, Vec3::new(0.0, 8.0, 0.0));
    let spun = spawn_vehicle(&mut app, Vec3::new(4.0, 8.0, 0.0));

    for _ in 0..20 {
        let spun_position = translation(&app, spun);
        let world = app.world_mut();
        physics::apply_force(world, pushed, Vec3::new(0.0, 0.0, -20_000.0));
        physics::apply_force_at_point(
            world,
            spun,
            Vec3::new(0.0, 0.0, -1_000.0),
            spun_position + Vec3::new(0.5, 0.0, 0.0),
        );
        app.update();
    }

    let pushed_z = translation(&app, pushed).z;
    assert!(
        pushed_z < -0.05,
        "apply_force moves the body along the force (-Z), z = {pushed_z}"
    );
    let angular = physics::read_velocity(app.world(), spun).angular;
    assert!(
        angular.y > 0.0,
        "apply_force_at_point about +X lever with -Z force adds +Y torque, angular = {angular:?}"
    );
}

#[test]
fn falling_body_reports_one_impact_event_and_the_queue_drains() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let body = spawn_vehicle(&mut app, Vec3::new(0.0, 3.0, 0.0));

    run(&mut app, 240);

    let impacts = {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        physics::take_impacts(&mut queue)
    };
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
        "the impact speed is the pre-step approach speed of the fall, got {}",
        impact.relative_speed
    );
    assert!(
        impact.point.y > -0.6 && impact.point.y < 0.6,
        "contact point is the midpoint of the two body translations, y = {}",
        impact.point.y
    );

    let drained = {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        physics::take_impacts(&mut queue)
    };
    assert!(drained.is_empty(), "take_impacts drains the queue");
}

#[test]
fn surface_normal_alignment_keeps_up_vertical_on_flat_ground() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 2.5, 0.0));

    // Airborne: no probe hit, so the alignment state is untouched.
    run(&mut app, 5);
    let airborne = state(&app, vehicle);
    assert!(!airborne.grounded, "still airborne after 5 frames");
    assert!(
        airborne.up.dot(Vec3::Y) > 0.999,
        "airborne up stays at +Y, up = {}",
        airborne.up
    );

    // Landed on the flat plane: the hit normal is +Y already, so up stays +Y.
    run(&mut app, 300);
    let landed = state(&app, vehicle);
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
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 2.5, 0.0));
    set_input(&mut app, 1.0, 0.0);
    // Deviate the body child offset so the reset can be observed.
    app.world_mut()
        .get_mut::<VehicleState>(vehicle)
        .expect("vehicle has a VehicleState")
        .body_offset = Vec3::new(0.0, 0.9, 0.0);

    let tuning = Tuning::default();
    let mut frames = 0;
    while !state(&app, vehicle).grounded && frames < 600 {
        app.update();
        frames += 1;
    }
    let landed = state(&app, vehicle);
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
    app.update();
    let after = state(&app, vehicle);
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
fn visuals_apply_the_model_offset_to_the_mirrored_body_pose() {
    use starter_kit_racing::vehicle::visuals;

    let mut app = headless_app();
    app.add_systems(Update, visuals::place_vehicle_model);
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 0.5, 0.0));
    app.world_mut()
        .entity_mut(vehicle)
        .insert(VehicleVisualTransform::default());
    set_input(&mut app, 1.0, 0.0);

    run(&mut app, 120);
    let body = translation(&app, vehicle);
    let visual = app
        .world()
        .get::<VehicleVisualTransform>(vehicle)
        .expect("vehicle has a mirrored visual transform")
        .0;
    let tuning = Tuning::default();

    assert_close(visual.translation.x, body.x);
    assert_close(visual.translation.y, body.y - tuning.model_offset_y);
    assert_close(visual.translation.z, body.z);
    assert!(
        state(&app, vehicle).grounded,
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
    use starter_kit_racing::vehicle::respawn::{self, RespawnPoint};

    let mut app = headless_app();
    app.insert_resource(RespawnPoint::default());
    app.add_systems(
        FixedUpdate,
        respawn::respawn_step.after(PhysicsStepSet::PreStep),
    );
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(2.0, 0.5, 7.0));

    // Live driving state, then drop the body below the track (JS threshold y < -10).
    {
        let mut parked = app
            .world_mut()
            .get_mut::<VehicleState>(vehicle)
            .expect("vehicle has a VehicleState");
        parked.speed = 0.8;
        parked.acceleration = 0.6;
        parked.steer = -1.5;
        parked.heading = 1.2;
        parked.grounded = true;
        parked.up = Vec3::new(0.2, 0.9, 0.0).normalize();
        parked.body_offset = Vec3::new(0.0, 0.1, 0.0);
    }
    physics::write_angular_velocity(app.world_mut(), vehicle, Vec3::new(0.0, 2.0, 0.0));
    physics::write_linear_velocity(app.world_mut(), vehicle, Vec3::new(1.0, -3.0, 0.5));
    physics::set_body_position(app.world_mut(), vehicle, Vec3::new(2.0, -12.0, 7.0));

    // The first `app.update()` only fills the fixed timestep accumulator; the respawn runs on the
    // first fixed step.
    run(&mut app, 2);

    let respawned = translation(&app, vehicle);
    assert!(
        (respawned.x - 3.5).abs() < 1e-3 && (respawned.z - 5.0).abs() < 1e-3,
        "respawn returns the body to the JS spawn x/z [3.5, 5], at {respawned}"
    );
    assert!(
        (respawned.y - 0.5).abs() < 0.05,
        "respawn y is 0.5 (plus at most one gravity step), at y = {}",
        respawned.y
    );
    let velocity = physics::read_velocity(app.world(), vehicle);
    assert!(
        velocity.linear.x.abs() < 1e-3 && velocity.linear.z.abs() < 1e-3,
        "linear velocity is zeroed on respawn, velocity = {velocity:?}"
    );
    assert!(
        velocity.angular.length() < 1e-3,
        "angular velocity is zeroed on respawn, velocity = {velocity:?}"
    );
    assert_eq!(
        state(&app, vehicle),
        VehicleState::default(),
        "respawn resets speed, acceleration, steer, heading, up and the body offset"
    );

    // Driving resumes and no second respawn happens once the vehicle is above the threshold.
    set_input(&mut app, 1.0, 0.0);
    run(&mut app, 60);
    let after = translation(&app, vehicle);
    assert!(
        after.z > 5.2,
        "the respawned vehicle drives forward again, z = {}",
        after.z
    );
    assert!(
        state(&app, vehicle).grounded,
        "the respawned vehicle is grounded again"
    );
}
#[test]
fn straight_line_run_reaches_and_holds_steady_plan_speed() {
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut app, 1.0, 0.0);

    // 120 fixed frames = 2 s at 60 Hz: inside the 60x60 plane (z ~ 12.9 at the end).
    run(&mut app, 120);
    let settled_state = state(&app, vehicle);
    let settled_velocity = physics::read_velocity(app.world(), vehicle).linear;
    let settled_position = translation(&app, vehicle);

    run(&mut app, 30);
    let held_state = state(&app, vehicle);
    let held_velocity = physics::read_velocity(app.world(), vehicle).linear;
    let held_position = translation(&app, vehicle);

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
    let mut app = headless_app();
    spawn_ground(&mut app);
    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 0.5, 0.0));
    set_input(&mut app, 1.0, 0.0);

    // Reach steady speed first, draining the landing contact event so the wall impact is clean.
    run(&mut app, 120);
    {
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        physics::take_impacts(&mut queue);
    }
    let cruising_velocity = physics::read_velocity(app.world(), vehicle).linear.length();
    let ahead = translation(&app, vehicle);
    assert!(
        cruising_velocity > 9.0,
        "the vehicle cruises before the wall, |v| = {cruising_velocity}"
    );

    // Wall ahead on the line of travel: face 2.5 m past the sphere, 4x1.5 half extents.
    let wall = physics::spawn_static_cuboid(app.world_mut(), Vec3::new(4.0, 1.5, 0.5), 0.0, 0.1);
    let wall_center_z = ahead.z + 3.0;
    physics::set_body_position(
        app.world_mut(),
        wall,
        Vec3::new(ahead.x, 1.5, wall_center_z),
    );
    let wall_face_z = wall_center_z - 0.5;

    let mut impacts = Vec::new();
    for _ in 0..120 {
        app.update();
        let mut queue = app.world_mut().resource_mut::<ImpactQueue>();
        impacts.extend(
            physics::take_impacts(&mut queue)
                .into_iter()
                .filter(|event| event.body == vehicle),
        );
    }

    let stopped_position = translation(&app, vehicle);
    let stopped_velocity = physics::read_velocity(app.world(), vehicle).linear;
    let stopped_state = state(&app, vehicle);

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
        "the first contact approaches at cruising speed (measured 7.47), relative speed = {hardest}"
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
    let mut app = headless_app();
    // A wide ramp tilted 0.3 rad about X: its top normal is rotation_x(0.3) * +Y.
    let ramp_rotation = Quat::from_rotation_x(0.3);
    let ramp = physics::spawn_static_cuboid(
        app.world_mut(),
        Vec3::new(20.0, 0.5, 20.0),
        Tuning::default().ground_friction,
        Tuning::default().ground_restitution,
    );
    physics::set_body_rotation(app.world_mut(), ramp, ramp_rotation);
    physics::set_body_position(app.world_mut(), ramp, Vec3::new(0.0, -0.5, 0.0));
    let ramp_normal = ramp_rotation * Vec3::Y;
    assert!(
        ramp_normal.dot(Vec3::Y) > 0.9 && ramp_normal.z > 0.2,
        "the ramp normal is tilted inside the alignment gate, normal = {ramp_normal}"
    );

    let vehicle = spawn_vehicle(&mut app, Vec3::new(0.0, 1.5, 0.0));
    run(&mut app, 60);

    let aligned = state(&app, vehicle);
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
