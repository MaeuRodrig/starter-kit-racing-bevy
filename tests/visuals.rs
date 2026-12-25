//! Headless visual-feedback tests for M6 T2/T3 (S1, S2, S3, S4, S5, S8): GLB child marker
//! attachment, body tilt/rest offsets and wheel spin/yaw goldens from `vehicle.gd`, per-style
//! model placement, and the marker-gated motorcycle variant from `vehicle-motorcycle.gd`. Plain
//! entities stand in for the GLB scene children; no assets and no physics backend are used.

use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;
use bevy::world_serialization::WorldAssetRoot;

use starter_kit_racing::config::Tuning;
use starter_kit_racing::physics::VehicleVisualTransform;
use starter_kit_racing::scene_assets::AssetHandles;
use starter_kit_racing::vehicle::variant::{
    Fork, MotorcycleBody, MotorcycleLean, SingleTrail, VehicleVariant,
};
use starter_kit_racing::vehicle::{
    BodyTilt, ControllerStyle, VehicleBody, VehicleInput, VehicleModel, VehicleState, Wheel,
    WheelSpin, model_basis, variant, visuals,
};

const FIXED_DT_SECS: f64 = 1.0 / 60.0;
const DT: f32 = 1.0 / 60.0;
const TOL: f32 = 1e-4;

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < TOL,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_vec_close(actual: Vec3, expected: Vec3, what: &str) {
    assert!(
        (actual - expected).length() < TOL,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

fn assert_quat_close(actual: Quat, expected: Quat, what: &str) {
    let dot = actual.dot(expected).abs();
    assert!(
        (dot - 1.0).abs() < TOL,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

/// Headless app with the visual systems in their production order and no physics backend.
fn visuals_app(style: Option<ControllerStyle>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin));
    app.insert_resource(Tuning::default());
    if let Some(style) = style {
        app.insert_resource(style);
    }
    app.init_resource::<VehicleInput>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.add_systems(
        Update,
        (
            visuals::place_vehicle_model,
            visuals::sync_vehicle_model,
            visuals::attach_vehicle_markers,
            variant::motorcycle_lean,
            visuals::tilt_body,
            variant::fork_yaw,
            visuals::spin_wheels,
        )
            .chain(),
    );
    app.finish();
    // Prime the clock: `TimePlugin`'s first update has delta 0, so assert on later updates.
    app.update();
    app
}

fn spawn_body(app: &mut App, state: VehicleState, transform: Transform) -> Entity {
    app.world_mut()
        .spawn((
            VehicleBody,
            state,
            transform,
            VehicleVisualTransform::default(),
        ))
        .id()
}

#[test]
fn wheel_from_name_maps_the_glb_wheel_nodes_to_mounts_and_flags() {
    let t = Tuning::default();
    assert_close(t.wheel_radius, 0.15, "wheel radius golden");

    let front_left = visuals::wheel_from_name("wheel-front-left", &t).expect("front-left node");
    assert_eq!(
        front_left,
        Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        }
    );
    assert_close(front_left.mount.x, 0.275, "front-left mount x");
    assert_close(front_left.mount.y, 0.15, "front-left mount y");
    assert_close(front_left.mount.z, 0.4285, "front-left mount z");

    let front_right = visuals::wheel_from_name("wheel-front-right", &t).expect("front-right node");
    assert!(front_right.front, "front-right is a front wheel");
    assert!(!front_right.left, "front-right is not left");
    assert_eq!(front_right.radius, t.wheel_radius, "right radius");
    assert_close(
        front_right.mount.x,
        -t.wheel_mount_front.x,
        "right x mirror",
    );
    assert_close(front_right.mount.y, t.wheel_mount_front.y, "right y kept");
    assert_close(front_right.mount.z, t.wheel_mount_front.z, "right z kept");

    let back_left = visuals::wheel_from_name("wheel-back-left", &t).expect("back-left node");
    assert!(!back_left.front, "back-left is not front");
    assert!(back_left.left, "back-left is left");
    assert_eq!(back_left.mount, t.wheel_mount_back, "back-left mount");
    assert_close(back_left.mount.z, -0.3285, "back-left mount z");

    let back_right = visuals::wheel_from_name("wheel-back-right", &t).expect("back-right node");
    assert!(!back_right.front, "back-right is not front");
    assert!(!back_right.left, "back-right is not left");
    assert_close(
        back_right.mount.x,
        -t.wheel_mount_back.x,
        "back-right x mirror",
    );
    assert_close(
        back_right.mount.y,
        t.wheel_mount_back.y,
        "back-right y kept",
    );
    assert_close(
        back_right.mount.z,
        t.wheel_mount_back.z,
        "back-right z kept",
    );

    assert!(visuals::wheel_from_name("body", &t).is_none());
    assert!(visuals::wheel_from_name("underside", &t).is_none());
    assert!(visuals::wheel_from_name("wheel-middle", &t).is_none());
}

#[test]
fn attach_vehicle_markers_marks_nested_glb_children_and_is_idempotent() {
    let mut app = visuals_app(Some(ControllerStyle::Arcade));
    let world = app.world_mut();
    let root = world
        .spawn((VehicleModel, Transform::from_scale(Vec3::splat(0.5))))
        .id();
    let container = world.spawn((Name::new("Container"), ChildOf(root))).id();
    let model = world.spawn((Name::new("Model"), ChildOf(container))).id();
    let body = world
        .spawn((
            Name::new("body"),
            ChildOf(model),
            Transform::from_xyz(0.0, 0.4, 0.0),
        ))
        .id();
    let front_left = world
        .spawn((Name::new("wheel-front-left"), ChildOf(model)))
        .id();
    let front_right = world
        .spawn((Name::new("wheel-front-right"), ChildOf(model)))
        .id();
    let back_left = world
        .spawn((Name::new("wheel-back-left"), ChildOf(model)))
        .id();
    let back_right = world
        .spawn((Name::new("wheel-back-right"), ChildOf(model)))
        .id();
    let underside = world.spawn((Name::new("underside"), ChildOf(model))).id();

    // Marker attachment uses Commands; one update flushes them into the world.
    app.update();

    let t = Tuning::default();
    let world = app.world();
    assert_eq!(
        world.get::<BodyTilt>(body),
        Some(&BodyTilt::default()),
        "the nested `body` node gets BodyTilt::default()"
    );
    for (entity, name) in [
        (front_left, "wheel-front-left"),
        (front_right, "wheel-front-right"),
        (back_left, "wheel-back-left"),
        (back_right, "wheel-back-right"),
    ] {
        let wheel = world
            .get::<Wheel>(entity)
            .unwrap_or_else(|| panic!("{name} gets the Wheel marker"));
        assert_eq!(
            *wheel,
            visuals::wheel_from_name(name, &t).expect("known wheel node"),
            "{name} Wheel mount/radius/flags"
        );
        assert_eq!(
            world.get::<WheelSpin>(entity),
            Some(&WheelSpin::default()),
            "{name} gets WheelSpin::default()"
        );
    }
    assert!(
        world.get::<BodyTilt>(underside).is_none(),
        "unnamed non-body nodes are not marked"
    );
    assert!(world.get::<Wheel>(underside).is_none());

    // Idempotence: an update with existing markers must keep their stored state.
    app.world_mut().entity_mut(body).insert(BodyTilt {
        lean: 0.25,
        pitch: -0.5,
    });
    app.world_mut().entity_mut(front_left).insert(WheelSpin {
        angle: 1.25,
        yaw: 0.3,
    });
    app.update();

    let world = app.world();
    assert_eq!(
        world.get::<BodyTilt>(body),
        Some(&BodyTilt {
            lean: 0.25,
            pitch: -0.5
        }),
        "existing BodyTilt is not reset"
    );
    assert_eq!(
        world.get::<WheelSpin>(front_left),
        Some(&WheelSpin {
            angle: 1.25,
            yaw: 0.3
        }),
        "existing WheelSpin is not reset"
    );
}

#[test]
fn body_tilt_and_rest_offset_follow_vehicle_gd_after_one_update() {
    let mut app = visuals_app(Some(ControllerStyle::Arcade));
    let t = Tuning::default();
    let steer = 0.6_f32;
    let speed = 0.5_f32;
    let acceleration = 0.3_f32;
    let rest_start = Vec3::new(0.0, 0.1, 0.0);

    let body = spawn_body(
        &mut app,
        VehicleState {
            speed,
            acceleration,
            body_offset: rest_start,
            ..default()
        },
        Transform::from_xyz(0.0, 0.5, 0.0),
    );
    let body_node = app
        .world_mut()
        .spawn((
            Name::new("body"),
            BodyTilt::default(),
            Transform::from_xyz(0.0, 0.4, 0.0),
        ))
        .id();
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    // Golden values from `vehicle.gd:effect_body` at delta = 1/60.
    let lean_target = -steer * t.body_lean_gain * speed;
    let lean = lean_target * (t.body_lean_rate * DT);
    let pitch_target = -(speed - acceleration) / t.body_pitch_divisor;
    let pitch = pitch_target * (t.body_pitch_rate * DT);
    assert_close(lean_target, -0.06, "golden lean target");
    assert_close(lean, -0.005, "golden lean");
    assert_close(pitch_target, -0.2 / 6.0, "golden pitch target");
    assert_close(pitch, -0.2 / 36.0, "golden pitch");

    let tilt = *app
        .world()
        .get::<BodyTilt>(body_node)
        .expect("body node has BodyTilt");
    assert_close(tilt.lean, lean, "BodyTilt lean");
    assert_close(tilt.pitch, pitch, "BodyTilt pitch");

    let transform = *app
        .world()
        .get::<Transform>(body_node)
        .expect("body node has a Transform");
    let expected_rotation = Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean);
    assert_quat_close(
        transform.rotation,
        expected_rotation,
        "body rotation = Rx(pitch) * Rz(lean)",
    );
    assert_vec_close(
        transform.rotation * Vec3::Y,
        expected_rotation * Vec3::Y,
        "body rotation applied to Y",
    );

    // The visuals own `vehicle_body.position`: rest lerp toward (0, 0.2, 0) at delta * 5.
    let expected_offset = Vec3::new(
        0.0,
        rest_start.y + (t.body_rest_offset.y - rest_start.y) * (t.body_rest_rate * DT),
        0.0,
    );
    assert_close(expected_offset.y, 0.1 + 0.1 / 12.0, "golden rest offset y");
    assert_vec_close(
        transform.translation,
        expected_offset,
        "body child translation = lerped body_offset",
    );
    let state = *app
        .world()
        .get::<VehicleState>(body)
        .expect("body entity has VehicleState");
    assert_vec_close(
        state.body_offset,
        expected_offset,
        "state.body_offset receives the rest lerp",
    );
}

#[test]
fn wheel_spin_and_front_yaw_follow_vehicle_gd_after_one_update() {
    let mut app = visuals_app(Some(ControllerStyle::Arcade));
    let t = Tuning::default();
    let acceleration = 0.25_f32;
    let steer = 0.9_f32;

    spawn_body(
        &mut app,
        VehicleState {
            acceleration,
            ..default()
        },
        Transform::default(),
    );
    let wheel_names = [
        "wheel-front-left",
        "wheel-front-right",
        "wheel-back-left",
        "wheel-back-right",
    ];
    let mut wheels = Vec::new();
    for name in wheel_names {
        let wheel = visuals::wheel_from_name(name, &t).expect("known wheel node");
        let entity = app
            .world_mut()
            .spawn((wheel, WheelSpin::default(), Transform::default()))
            .id();
        wheels.push((entity, wheel.front));
    }
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    let expected_angle = acceleration * t.wheel_spin_scale;
    assert_close(expected_angle, 0.25, "golden wheel spin");
    let yaw_target = -steer / t.wheel_yaw_divisor;
    let expected_front_yaw = yaw_target * (t.wheel_yaw_rate * DT);
    assert_close(yaw_target, -0.6, "golden front yaw target");
    assert_close(expected_front_yaw, -0.1, "golden front yaw");
    let expected_front_rotation =
        Quat::from_rotation_y(expected_front_yaw) * Quat::from_rotation_x(expected_angle);
    let expected_back_rotation = Quat::from_rotation_x(expected_angle);

    for &(entity, front) in &wheels {
        let spin = *app
            .world()
            .get::<WheelSpin>(entity)
            .expect("wheel entity has WheelSpin");
        assert_close(
            spin.angle,
            expected_angle,
            "all wheels spin by acceleration",
        );
        let transform = *app
            .world()
            .get::<Transform>(entity)
            .expect("wheel entity has a Transform");
        if front {
            assert_close(
                spin.yaw,
                expected_front_yaw,
                "front yaw lerps toward -input.x / 1.5",
            );
            assert_quat_close(
                transform.rotation,
                expected_front_rotation,
                "front rotation = Ry(yaw) * Rx(angle)",
            );
            assert_vec_close(
                transform.rotation * Vec3::X,
                expected_front_rotation * Vec3::X,
                "front rotation composition applied to X",
            );
        } else {
            assert_close(spin.yaw, 0.0, "back wheel yaw stays 0");
            assert_quat_close(
                transform.rotation,
                expected_back_rotation,
                "back rotation = Rx(angle)",
            );
        }
    }

    // Spin accumulates without delta scaling; front yaw keeps easing.
    app.update();
    let expected_angle2 = 2.0 * acceleration;
    let expected_front_yaw2 =
        expected_front_yaw + (yaw_target - expected_front_yaw) * (t.wheel_yaw_rate * DT);
    let front_left = *app.world().get::<WheelSpin>(wheels[0].0).unwrap();
    let back_left = *app.world().get::<WheelSpin>(wheels[2].0).unwrap();
    assert_close(
        front_left.angle,
        expected_angle2,
        "spin accumulates acceleration",
    );
    assert_close(
        front_left.yaw,
        expected_front_yaw2,
        "front yaw keeps lerping",
    );
    assert_close(back_left.angle, expected_angle2, "back spin accumulates");
    assert_close(back_left.yaw, 0.0, "back yaw stays 0");
}

#[test]
fn place_and_sync_use_per_style_offsets_and_preserve_the_root_scale() {
    let t = Tuning::default();
    let body_translation = Vec3::new(3.5, 0.5, 5.0);
    let heading = 0.4_f32;
    let state = VehicleState {
        heading,
        ..default()
    };
    let body_transform = Transform::from_translation(body_translation);

    // Arcade: Godot sphere offset 0.65.
    let mut arcade = visuals_app(Some(ControllerStyle::Arcade));
    let arcade_body = spawn_body(&mut arcade, state, body_transform);
    let arcade_root = arcade
        .world_mut()
        .spawn((VehicleModel, Transform::from_scale(Vec3::splat(0.5))))
        .id();
    arcade.update();
    let arcade_visual = arcade
        .world()
        .get::<VehicleVisualTransform>(arcade_body)
        .expect("body has VehicleVisualTransform")
        .0;
    assert_vec_close(
        arcade_visual.translation,
        body_translation - Vec3::Y * t.model_offset_y,
        "arcade model offset",
    );
    assert_close(
        arcade_visual.translation.y,
        0.5 - 0.65,
        "arcade golden offset y",
    );
    assert_quat_close(
        arcade_visual.rotation,
        model_basis(heading, state.up),
        "model basis rotation",
    );
    let parity = visuals::model_transform(body_transform, &state, &t);
    assert_vec_close(
        arcade_visual.translation,
        parity.translation,
        "arcade placement keeps model_transform parity",
    );
    assert_quat_close(
        arcade_visual.rotation,
        parity.rotation,
        "arcade rotation keeps model_transform parity",
    );
    let arcade_root_transform = *arcade
        .world()
        .get::<Transform>(arcade_root)
        .expect("model root has Transform");
    assert_vec_close(
        arcade_root_transform.translation,
        arcade_visual.translation,
        "sync copies translation to the model root",
    );
    assert_quat_close(
        arcade_root_transform.rotation,
        arcade_visual.rotation,
        "sync copies rotation to the model root",
    );
    assert_vec_close(
        arcade_root_transform.scale,
        Vec3::splat(0.5),
        "sync keeps the GLB root scale 0.5",
    );

    // Missing ControllerStyle resource (existing headless tests): Arcade default.
    let mut headless = visuals_app(None);
    let headless_body = spawn_body(&mut headless, state, body_transform);
    headless.update();
    let headless_visual = headless
        .world()
        .get::<VehicleVisualTransform>(headless_body)
        .unwrap()
        .0;
    assert_vec_close(
        headless_visual.translation,
        body_translation - Vec3::Y * t.model_offset_y,
        "missing style resource uses the arcade offset 0.65",
    );

    // Suspension: measured chassis-centre offset seats the GLB root on the ground plane.
    let mut suspension = visuals_app(Some(ControllerStyle::Suspension));
    let suspension_body = spawn_body(
        &mut suspension,
        state,
        Transform::from_xyz(0.0, 0.4004, 0.0),
    );
    let suspension_root = suspension
        .world_mut()
        .spawn((VehicleModel, Transform::from_scale(Vec3::splat(0.5))))
        .id();
    suspension.update();
    let suspension_visual = suspension
        .world()
        .get::<VehicleVisualTransform>(suspension_body)
        .unwrap()
        .0;
    assert_close(
        suspension_visual.translation.y,
        0.4004 - t.suspension_model_offset_y,
        "suspension model offset",
    );
    assert_close(
        t.suspension_model_offset_y,
        0.3954,
        "suspension offset golden",
    );
    assert_vec_close(
        suspension_visual.translation,
        Vec3::new(0.0, 0.005, 0.0),
        "suspension model root sits on the ground plane",
    );
    let suspension_root_transform = *suspension
        .world()
        .get::<Transform>(suspension_root)
        .unwrap();
    assert_vec_close(
        suspension_root_transform.translation,
        suspension_visual.translation,
        "suspension sync translation",
    );
    assert_vec_close(
        suspension_root_transform.scale,
        Vec3::splat(0.5),
        "suspension sync keeps the root scale 0.5",
    );
}

#[test]
fn spawn_vehicle_model_spawns_the_truck_root_with_0_5_scale() {
    let mut app = visuals_app(None);
    let mut handles = AssetHandles::default();
    assert!(
        visuals::spawn_vehicle_model(app.world_mut(), &handles).is_none(),
        "no vehicle handle -> no model spawn"
    );

    handles
        .models
        .insert("vehicle-truck-yellow", Handle::default());
    let model = visuals::spawn_vehicle_model(app.world_mut(), &handles)
        .expect("spawns from the vehicle handle");
    assert!(
        app.world().get::<VehicleModel>(model).is_some(),
        "model root carries the VehicleModel marker"
    );
    assert!(
        app.world().get::<WorldAssetRoot>(model).is_some(),
        "model root is a GLB scene root"
    );
    let transform = *app
        .world()
        .get::<Transform>(model)
        .expect("model root has a Transform");
    assert_vec_close(transform.scale, Vec3::splat(0.5), "spawn root scale 0.5");
}

#[test]
fn spawn_vehicle_model_supports_truck_and_motorcycle_variants() {
    let mut app = visuals_app(None);
    let mut handles = AssetHandles::default();
    assert_eq!(
        VehicleVariant::default(),
        VehicleVariant::Truck,
        "truck is the default variant"
    );
    assert_eq!(
        VehicleVariant::Truck.model_name(),
        "vehicle-truck-yellow",
        "truck model name"
    );
    assert_eq!(
        VehicleVariant::Motorcycle.model_name(),
        "vehicle-motorcycle",
        "motorcycle model name"
    );
    assert!(
        variant::spawn_vehicle_model(app.world_mut(), &handles, VehicleVariant::Motorcycle)
            .is_none(),
        "no motorcycle handle -> no model spawn"
    );

    handles
        .models
        .insert("vehicle-truck-yellow", Handle::default());
    let truck = variant::spawn_vehicle_model(app.world_mut(), &handles, VehicleVariant::Truck)
        .expect("truck spawns from its handle");
    assert!(
        app.world().get::<VehicleModel>(truck).is_some(),
        "truck root carries the VehicleModel marker"
    );
    assert!(
        app.world().get::<WorldAssetRoot>(truck).is_some(),
        "truck root is a GLB scene root"
    );
    let truck_transform = *app
        .world()
        .get::<Transform>(truck)
        .expect("truck root has a Transform");
    assert_vec_close(
        truck_transform.scale,
        Vec3::splat(0.5),
        "truck root scale 0.5",
    );
    assert!(
        app.world().get::<SingleTrail>(truck).is_none(),
        "truck spawn has no SingleTrail"
    );
    assert!(
        app.world().get::<MotorcycleLean>(truck).is_none(),
        "truck spawn has no MotorcycleLean"
    );

    handles
        .models
        .insert("vehicle-motorcycle", Handle::default());
    let motorcycle =
        variant::spawn_vehicle_model(app.world_mut(), &handles, VehicleVariant::Motorcycle)
            .expect("motorcycle spawns from its handle");
    assert!(
        app.world().get::<VehicleModel>(motorcycle).is_some(),
        "motorcycle root carries the VehicleModel marker"
    );
    assert!(
        app.world().get::<WorldAssetRoot>(motorcycle).is_some(),
        "motorcycle root is a GLB scene root"
    );
    let motorcycle_transform = *app
        .world()
        .get::<Transform>(motorcycle)
        .expect("motorcycle root has a Transform");
    assert_vec_close(
        motorcycle_transform.scale,
        Vec3::splat(0.5),
        "motorcycle root scale 0.5",
    );
    assert!(
        app.world().get::<SingleTrail>(motorcycle).is_some(),
        "motorcycle root has SingleTrail"
    );
    let lean = app
        .world()
        .get::<MotorcycleLean>(motorcycle)
        .expect("motorcycle root stores MotorcycleLean");
    assert_close(lean.angle, 0.0, "MotorcycleLean starts at 0");
}

#[test]
fn attach_vehicle_markers_marks_motorcycle_nodes_and_is_idempotent() {
    let mut app = visuals_app(None);
    let t = Tuning::default();
    let (root, body, fork, front, back, _truck_root, truck_body) = {
        let world = app.world_mut();
        let root = world
            .spawn((
                VehicleModel,
                SingleTrail,
                Transform::from_scale(Vec3::splat(0.5)),
            ))
            .id();
        let body = world.spawn((Name::new("body"), ChildOf(root))).id();
        let fork = world.spawn((Name::new("fork"), ChildOf(root))).id();
        let front = world.spawn((Name::new("wheel-front"), ChildOf(root))).id();
        let back = world.spawn((Name::new("wheel-back"), ChildOf(root))).id();
        let truck_root = world
            .spawn((VehicleModel, Transform::from_scale(Vec3::splat(0.5))))
            .id();
        let truck_body = world.spawn((Name::new("body"), ChildOf(truck_root))).id();
        (root, body, fork, front, back, truck_root, truck_body)
    };

    app.update();

    let world = app.world();
    assert_eq!(
        world.get::<BodyTilt>(body),
        Some(&BodyTilt::default()),
        "motorcycle `body` gets BodyTilt::default()"
    );
    assert!(
        world.get::<MotorcycleBody>(body).is_some(),
        "body under a SingleTrail root gets MotorcycleBody"
    );
    assert_eq!(
        world.get::<Fork>(fork),
        Some(&Fork { yaw: 0.0 }),
        "`fork` gets Fork::default()"
    );
    assert_eq!(
        world.get::<Wheel>(front),
        Some(&Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        }),
        "`wheel-front` is the front left wheel at wheel_mount_front"
    );
    assert_eq!(
        world.get::<WheelSpin>(front),
        Some(&WheelSpin::default()),
        "`wheel-front` gets WheelSpin::default()"
    );
    assert_eq!(
        world.get::<Wheel>(back),
        Some(&Wheel {
            front: false,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_back,
        }),
        "`wheel-back` is the back left wheel at wheel_mount_back"
    );
    assert_eq!(
        world.get::<WheelSpin>(back),
        Some(&WheelSpin::default()),
        "`wheel-back` gets WheelSpin::default()"
    );
    assert_eq!(
        world.get::<MotorcycleLean>(root),
        Some(&MotorcycleLean::default()),
        "SingleTrail root gets default MotorcycleLean"
    );
    assert_eq!(
        world.get::<BodyTilt>(truck_body),
        Some(&BodyTilt::default()),
        "truck body still gets BodyTilt"
    );
    assert!(
        world.get::<MotorcycleBody>(truck_body).is_none(),
        "truck body is not gated as motorcycle"
    );
    assert!(
        world.get::<Fork>(truck_body).is_none(),
        "truck body does not get Fork"
    );

    // Idempotence: an update with existing markers keeps their stored state.
    app.world_mut().entity_mut(body).insert((
        BodyTilt {
            lean: 0.25,
            pitch: -0.5,
        },
        MotorcycleBody,
    ));
    app.world_mut().entity_mut(fork).insert(Fork { yaw: 0.4 });
    app.world_mut().entity_mut(front).insert(WheelSpin {
        angle: 1.25,
        yaw: 0.3,
    });
    app.world_mut()
        .entity_mut(root)
        .insert(MotorcycleLean { angle: 0.7 });
    app.update();

    let world = app.world();
    assert_eq!(
        world.get::<BodyTilt>(body),
        Some(&BodyTilt {
            lean: 0.25,
            pitch: -0.5
        }),
        "existing BodyTilt is not reset"
    );
    assert!(
        world.get::<MotorcycleBody>(body).is_some(),
        "existing MotorcycleBody is kept"
    );
    assert_eq!(
        world.get::<Fork>(fork),
        Some(&Fork { yaw: 0.4 }),
        "existing Fork.yaw is not reset"
    );
    assert_eq!(
        world.get::<WheelSpin>(front),
        Some(&WheelSpin {
            angle: 1.25,
            yaw: 0.3
        }),
        "existing WheelSpin is not reset"
    );
    assert_eq!(
        world.get::<MotorcycleLean>(root),
        Some(&MotorcycleLean { angle: 0.7 }),
        "existing MotorcycleLean is not reset"
    );
    assert!(
        world.get::<Wheel>(front).is_some(),
        "existing Wheel is kept"
    );
}

#[test]
fn motorcycle_lean_steps_toward_steer_times_speed_and_preserves_the_model_basis() {
    let mut app = visuals_app(None);
    let t = Tuning::default();
    let steer = 1.0_f32;
    let speed = 0.5_f32;
    let state = VehicleState {
        speed,
        heading: 0.3,
        ..default()
    };
    let body = spawn_body(&mut app, state, Transform::from_xyz(0.0, 0.5, 0.0));
    let root = app
        .world_mut()
        .spawn((
            VehicleModel,
            SingleTrail,
            MotorcycleLean::default(),
            Transform::from_scale(Vec3::splat(0.5)),
        ))
        .id();
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    let target = steer * speed * t.motorcycle_lean_gain;
    assert_close(target, 0.5, "golden motorcycle lean target input.x * speed");
    let lean = target * (t.motorcycle_lean_rate * DT);
    assert_close(lean, 0.5 * 3.0 / 60.0, "golden lean step delta * 3");
    let stored = *app
        .world()
        .get::<MotorcycleLean>(root)
        .expect("root has MotorcycleLean");
    assert_close(stored.angle, lean, "stored lean angle");

    let base = model_basis(state.heading, state.up);
    let visual = app
        .world()
        .get::<VehicleVisualTransform>(body)
        .expect("body has VehicleVisualTransform")
        .0;
    assert_quat_close(visual.rotation, base, "model basis is the base rotation");
    let transform = *app
        .world()
        .get::<Transform>(root)
        .expect("root has a Transform");
    let expected_rotation = base * Quat::from_rotation_z(lean);
    assert_quat_close(
        transform.rotation,
        expected_rotation,
        "root rotation = base * Rz(lean)",
    );
    assert_vec_close(
        transform.rotation * Vec3::Y,
        expected_rotation * Vec3::Y,
        "root rotation applied to Y",
    );
    assert_vec_close(
        transform.translation,
        visual.translation,
        "sync translation preserved",
    );
    assert_vec_close(transform.scale, Vec3::splat(0.5), "root scale preserved");

    // Second frame: sync resets the base basis before lean multiplies by Rz(angle).
    app.update();
    let lean2 = lean + (target - lean) * (t.motorcycle_lean_rate * DT);
    let stored2 = *app
        .world()
        .get::<MotorcycleLean>(root)
        .expect("root has MotorcycleLean");
    assert_close(stored2.angle, lean2, "stored lean after second update");
    let transform2 = *app
        .world()
        .get::<Transform>(root)
        .expect("root has a Transform");
    assert_quat_close(
        transform2.rotation,
        base * Quat::from_rotation_z(lean2),
        "second frame rotation = base * Rz(lean2), not accumulated",
    );
}

#[test]
fn motorcycle_body_applies_pitch_only_while_lean_state_follows_the_body_rule() {
    let mut app = visuals_app(None);
    let t = Tuning::default();
    let steer = 0.5_f32;
    let speed = 0.5_f32;
    let acceleration = 0.3_f32;
    let start_offset = Vec3::new(0.0, 0.4, 0.0);

    spawn_body(
        &mut app,
        VehicleState {
            speed,
            acceleration,
            ..default()
        },
        Transform::default(),
    );
    let motorcycle_body = app
        .world_mut()
        .spawn((BodyTilt::default(), MotorcycleBody, Transform::default()))
        .id();
    let truck_body = app
        .world_mut()
        .spawn((BodyTilt::default(), Transform::default()))
        .id();
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    let lean_target = -steer * t.body_lean_gain * speed;
    assert_close(lean_target, -0.05, "golden body lean target");
    let lean = lean_target * (t.body_lean_rate * DT);
    assert_close(lean, -0.05 * 5.0 / 60.0, "golden body lean step");
    let pitch_target = -(speed - acceleration) / t.body_pitch_divisor;
    let pitch = pitch_target * (t.body_pitch_rate * DT);
    let expected_offset =
        start_offset.lerp(t.body_rest_offset, (t.body_rest_rate * DT).clamp(0.0, 1.0));

    let moto_tilt = *app
        .world()
        .get::<BodyTilt>(motorcycle_body)
        .expect("motorcycle body has BodyTilt");
    assert_close(
        moto_tilt.lean,
        lean,
        "motorcycle BodyTilt.lean follows the shared body rule",
    );
    assert_close(moto_tilt.pitch, pitch, "motorcycle BodyTilt.pitch");
    let moto_transform = *app
        .world()
        .get::<Transform>(motorcycle_body)
        .expect("motorcycle body has a Transform");
    assert_quat_close(
        moto_transform.rotation,
        Quat::from_rotation_x(pitch),
        "motorcycle body = Rx(pitch) only, no z roll",
    );
    assert_vec_close(
        moto_transform.translation,
        expected_offset,
        "motorcycle body rest offset",
    );

    let truck_tilt = *app
        .world()
        .get::<BodyTilt>(truck_body)
        .expect("truck body has BodyTilt");
    assert_close(
        truck_tilt.lean,
        lean,
        "truck BodyTilt.lean follows the rule",
    );
    assert_close(truck_tilt.pitch, pitch, "truck BodyTilt.pitch");
    let truck_transform = *app
        .world()
        .get::<Transform>(truck_body)
        .expect("truck body has a Transform");
    assert_quat_close(
        truck_transform.rotation,
        Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean),
        "truck body = Rx(pitch) * Rz(lean)",
    );
    assert_vec_close(
        truck_transform.translation,
        expected_offset,
        "truck body rest offset",
    );
}

#[test]
fn fork_yaw_steps_toward_minus_steer_over_divisor_and_rotates_y() {
    let mut app = visuals_app(None);
    let t = Tuning::default();
    let steer = 1.0_f32;
    let fork = app
        .world_mut()
        .spawn((Fork { yaw: 0.0 }, Transform::default()))
        .id();
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    let target = -steer / t.motorcycle_fork_yaw_divisor;
    assert_close(target, -1.0 / 1.5, "golden fork yaw target");
    let yaw = target * (t.motorcycle_fork_yaw_rate * DT);
    assert_close(
        yaw,
        -(1.0 / 1.5) * (5.0 / 60.0),
        "golden fork yaw after one update",
    );
    let stored = *app.world().get::<Fork>(fork).expect("fork has Fork");
    assert_close(stored.yaw, yaw, "Fork.yaw");
    let transform = *app
        .world()
        .get::<Transform>(fork)
        .expect("fork has a Transform");
    assert_quat_close(
        transform.rotation,
        Quat::from_rotation_y(yaw),
        "fork rotation = Ry(yaw)",
    );
}

#[test]
fn motorcycle_wheels_use_the_motorcycle_names_for_front_yaw_and_spin() {
    let mut app = visuals_app(None);
    let t = Tuning::default();
    let acceleration = 0.25_f32;
    let steer = 1.0_f32;

    spawn_body(
        &mut app,
        VehicleState {
            acceleration,
            ..default()
        },
        Transform::default(),
    );
    let front_wheel = visuals::wheel_from_name("wheel-front", &t).expect("motorcycle front");
    let back_wheel = visuals::wheel_from_name("wheel-back", &t).expect("motorcycle back");
    assert_eq!(
        front_wheel,
        Wheel {
            front: true,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_front,
        },
        "wheel-front maps to the front left wheel at wheel_mount_front"
    );
    assert_eq!(
        back_wheel,
        Wheel {
            front: false,
            left: true,
            radius: t.wheel_radius,
            mount: t.wheel_mount_back,
        },
        "wheel-back maps to the back left wheel at wheel_mount_back"
    );
    let front = app
        .world_mut()
        .spawn((front_wheel, WheelSpin::default(), Transform::default()))
        .id();
    let back = app
        .world_mut()
        .spawn((back_wheel, WheelSpin::default(), Transform::default()))
        .id();
    app.world_mut().resource_mut::<VehicleInput>().steer = steer;

    app.update();

    let expected_angle = acceleration * t.wheel_spin_scale;
    assert_close(expected_angle, 0.25, "golden wheel spin");
    let front_yaw_target = -steer / t.wheel_yaw_divisor;
    let expected_front_yaw = front_yaw_target * (t.wheel_yaw_rate * DT);
    assert_close(
        expected_front_yaw,
        -(1.0 / 1.5) * (10.0 / 60.0),
        "golden front yaw",
    );

    let front_spin = *app
        .world()
        .get::<WheelSpin>(front)
        .expect("front WheelSpin");
    assert_close(
        front_spin.angle,
        expected_angle,
        "front wheel spins by acceleration",
    );
    assert_close(
        front_spin.yaw,
        expected_front_yaw,
        "front wheel yaws toward -input.x/1.5 at delta*10",
    );
    let front_transform = *app
        .world()
        .get::<Transform>(front)
        .expect("front Transform");
    assert_quat_close(
        front_transform.rotation,
        Quat::from_rotation_y(expected_front_yaw) * Quat::from_rotation_x(expected_angle),
        "front rotation = Ry(yaw) * Rx(angle)",
    );

    let back_spin = *app.world().get::<WheelSpin>(back).expect("back WheelSpin");
    assert_close(
        back_spin.angle,
        expected_angle,
        "back wheel spins by acceleration",
    );
    assert_close(back_spin.yaw, 0.0, "back wheel yaw stays 0");
    let back_transform = *app.world().get::<Transform>(back).expect("back Transform");
    assert_quat_close(
        back_transform.rotation,
        Quat::from_rotation_x(expected_angle),
        "back rotation = Rx(angle)",
    );
}
