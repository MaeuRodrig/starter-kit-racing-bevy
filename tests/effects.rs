//! Headless smoke-pool tests for M6 T4 (S1, S2, S3, S6, S7): pooled `Mesh3d` + `StandardMaterial`
//! sprites driven by the drift threshold, `Particles.js` emit order/curves, ring-buffer recycling
//! and deterministic seeded jitter (L1). Plain entities stand in for the GLB scene children; no
//! assets are loaded and no physics backend is used.

use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::mesh::{MeshPlugin, VertexAttributeValues};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::transform::TransformPlugin;

use starter_kit_racing::config::Tuning;
use starter_kit_racing::effects::drift_marks::{self, DriftMarks, MarkSegment};
use starter_kit_racing::effects::smoke::{self, SmokeParticle, SmokePool};
use starter_kit_racing::vehicle::{
    BodyTilt, ControllerStyle, VehicleBody, VehicleInput, VehicleState, Wheel,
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

/// Headless app with the smoke update system, the shared assets and a seeded clock.
fn effects_app(tuning: Tuning) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
    ));
    app.init_asset::<StandardMaterial>();
    app.insert_resource(tuning);
    app.insert_resource(ControllerStyle::Arcade);
    app.init_resource::<VehicleInput>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.add_systems(Update, smoke::update_smoke);
    app.finish();
    smoke::spawn_smoke_pool(app.world_mut(), Handle::default());
    // Prime the clock: `TimePlugin`'s first update has delta 0.
    app.update();
    app
}

fn wheel(front: bool, left: bool, tuning: &Tuning) -> Wheel {
    let mount = if front {
        tuning.wheel_mount_front
    } else {
        tuning.wheel_mount_back
    };
    Wheel {
        front,
        left,
        radius: tuning.wheel_radius,
        mount: Vec3::new(if left { mount.x } else { -mount.x }, mount.y, mount.z),
    }
}

/// Spawns the vehicle body (currently non-drifting) and its four wheels, then runs one update so
/// `TransformPlugin` propagates the wheel `GlobalTransform`s. Returns the body and the two rear
/// wheel entities (left, right).
fn spawn_vehicle(app: &mut App, tuning: &Tuning) -> (Entity, [Entity; 2]) {
    let body = app
        .world_mut()
        .spawn((
            VehicleBody,
            VehicleState::default(),
            BodyTilt::default(),
            Transform::from_xyz(0.0, 0.5, 0.0),
        ))
        .id();
    let mut rear_left = Entity::PLACEHOLDER;
    let mut rear_right = Entity::PLACEHOLDER;
    for (front, left) in [(true, true), (true, false), (false, true), (false, false)] {
        let component = wheel(front, left, tuning);
        let entity = app
            .world_mut()
            .spawn((component, Transform::from_translation(component.mount)))
            .id();
        if !front {
            if left {
                rear_left = entity;
            } else {
                rear_right = entity;
            }
        }
    }
    // Propagate the wheel `GlobalTransform`s; the default state does not drift.
    app.update();
    (body, [rear_left, rear_right])
}

fn set_drift(app: &mut App, body: Entity, speed: f32, acceleration: f32, lean: f32) {
    *app.world_mut().get_mut::<VehicleState>(body).unwrap() = VehicleState {
        speed,
        acceleration,
        ..default()
    };
    *app.world_mut().get_mut::<BodyTilt>(body).unwrap() = BodyTilt { lean, pitch: 0.0 };
}

fn slot_entities(app: &App) -> Vec<Entity> {
    app.world().resource::<SmokePool>().slots.clone()
}

fn particle(app: &App, entity: Entity) -> SmokeParticle {
    *app.world()
        .get::<SmokeParticle>(entity)
        .expect("smoke slot has SmokeParticle")
}

fn transform(app: &App, entity: Entity) -> Transform {
    *app.world()
        .get::<Transform>(entity)
        .expect("smoke slot has Transform")
}

fn material(app: &App, entity: Entity) -> StandardMaterial {
    let handle = app
        .world()
        .get::<MeshMaterial3d<StandardMaterial>>(entity)
        .expect("smoke slot has MeshMaterial3d<StandardMaterial>")
        .0
        .clone();
    app.world()
        .resource::<Assets<StandardMaterial>>()
        .get(&handle)
        .expect("slot material asset exists")
        .clone()
}

fn material_alpha(app: &App, entity: Entity) -> f32 {
    material(app, entity).base_color.to_srgba().alpha
}

fn alive_slots(app: &App) -> Vec<Entity> {
    slot_entities(app)
        .into_iter()
        .filter(|&entity| particle(app, entity).life > 0.0)
        .collect()
}

fn nearest_rear_wheel_distance(position: Vec3, rear: [Vec3; 2]) -> (usize, f32) {
    let dl = Vec2::new(position.x - rear[0].x, position.z - rear[0].z).length();
    let dr = Vec2::new(position.x - rear[1].x, position.z - rear[1].z).length();
    if dl <= dr { (0, dl) } else { (1, dr) }
}

#[test]
fn spawn_smoke_pool_creates_dead_invisible_slots() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        smoke_seed: 7,
        ..default()
    };
    let app = effects_app(tuning);

    let pool = app.world().resource::<SmokePool>();
    assert_eq!(pool.slots.len(), 8, "pool size comes from Tuning");
    assert_eq!(pool.materials.len(), 8, "one material per slot");
    assert_eq!(pool.next, 0, "ring starts at slot 0");
    assert_eq!(pool.rng, starter_kit_racing::effects::FxRng::new(7), "seed");
    let slots = pool.slots.clone();
    for slot in slots {
        assert_eq!(
            particle(&app, slot),
            SmokeParticle::default(),
            "spawned slots start dead"
        );
        let tr = transform(&app, slot);
        assert_eq!(tr.scale, Vec3::ZERO, "dead slots are scaled to zero");
        assert!(
            app.world().get::<smoke::SmokeSprite>(slot).is_some(),
            "slots carry the SmokeSprite marker"
        );
        let mat = material(&app, slot);
        assert_eq!(
            mat.base_color.to_srgba().alpha,
            0.0,
            "spawned material is transparent"
        );
        assert_eq!(mat.alpha_mode, AlphaMode::Blend, "blended material");
        assert_eq!(
            mat.base_color_texture,
            Some(Handle::default()),
            "smoke texture"
        );
    }
}

#[test]
fn emission_above_threshold_emits_from_both_rear_wheels() {
    let tuning = Tuning {
        smoke_pool_size: 16,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, rear) = spawn_vehicle(&mut app, &tuning);
    let rear_world = [
        app.world()
            .get::<GlobalTransform>(rear[0])
            .unwrap()
            .translation(),
        app.world()
            .get::<GlobalTransform>(rear[1])
            .unwrap()
            .translation(),
    ];

    // intensity = |0.9 - 0.2| + 0 * 2 = 0.7 > 0.25.
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    assert!(
        starter_kit_racing::vehicle::visuals::should_emit_smoke(0.7, &tuning),
        "0.7 is above the drift threshold"
    );
    app.update();

    let pool = app.world().resource::<SmokePool>();
    let expected_emitted = tuning.smoke_particles_per_emit * 2;
    assert_eq!(expected_emitted, 6, "golden 3 per rear wheel x 2 wheels");
    assert_eq!(
        pool.next,
        expected_emitted % tuning.smoke_pool_size,
        "ring buffer advances by the emitted count"
    );

    let alive = alive_slots(&app);
    assert_eq!(
        alive.len(),
        expected_emitted,
        "exactly six slots became alive"
    );

    let horizontal_bound =
        tuning.smoke_emit_jitter / 2.0 + (tuning.smoke_velocity_xz_spread / 2.0) * DT + TOL;
    let y_min = tuning.smoke_road_y_offset - TOL;
    let y_max = tuning.smoke_road_y_offset
        + tuning.smoke_emit_jitter
        + (tuning.smoke_velocity_y_min + tuning.smoke_velocity_y_range) * DT
        + TOL;
    let mut per_wheel = [0usize; 2];
    for slot in alive {
        let p = particle(&app, slot);
        assert_close(
            p.life,
            tuning.smoke_max_life - DT,
            "new particle integrates once in its emit frame",
        );
        let tr = transform(&app, slot);
        assert!(
            (y_min..=y_max).contains(&tr.translation.y),
            "emission y in [0.05, 0.05 + jitter] (+ one velocity step): {}",
            tr.translation.y
        );
        let (wheel_index, horizontal) = nearest_rear_wheel_distance(tr.translation, rear_world);
        assert!(
            horizontal <= horizontal_bound,
            "horizontal jitter within emit_jitter / 2: {horizontal} > {horizontal_bound}"
        );
        per_wheel[wheel_index] += 1;
        assert_close(
            material_alpha(&app, slot),
            smoke::smoke_opacity(smoke::smoke_t(p.life, &tuning), &tuning),
            "material alpha follows the opacity curve",
        );
        let tr = transform(&app, slot);
        assert_vec_close(
            tr.scale,
            Vec3::splat(smoke::smoke_size(
                p.initial_size,
                smoke::smoke_t(p.life, &tuning),
                &tuning,
            )),
            "sprite scale follows the size curve",
        );
    }
    assert_eq!(
        per_wheel, [tuning.smoke_particles_per_emit; 2],
        "each rear wheel emits smoke_particles_per_emit"
    );
}

#[test]
fn emission_reads_bodystilt_from_a_separate_body_node() {
    // Production attaches `BodyTilt` to the GLB `body` child, not to the physics `VehicleBody`.
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, _rear) = spawn_vehicle(&mut app, &tuning);
    // Remove BodyTilt from the body entity and place it on a separate GLB body node.
    app.world_mut().entity_mut(body).remove::<BodyTilt>();
    let body_node = app
        .world_mut()
        .spawn((
            BodyTilt {
                lean: 0.5,
                pitch: 0.0,
            },
            Transform::default(),
        ))
        .id();
    let _ = body_node;
    // intensity = |0.1 - 0.0| + |0.5| * 2 = 1.1 > 0.25.
    *app.world_mut().get_mut::<VehicleState>(body).unwrap() = VehicleState {
        speed: 0.1,
        acceleration: 0.0,
        ..default()
    };
    app.update();

    let alive = alive_slots(&app);
    assert_eq!(
        alive.len(),
        tuning.smoke_particles_per_emit * 2,
        "smoke still reads the BodyTilt lean from the GLB body node"
    );
}

#[test]
fn no_emission_at_or_below_the_drift_threshold() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, _rear) = spawn_vehicle(&mut app, &tuning);

    // intensity = |0.5 - 0.25| = 0.25: `should_emit_smoke` uses strict `>`.
    assert!(!starter_kit_racing::vehicle::visuals::should_emit_smoke(
        0.25, &tuning
    ));
    set_drift(&mut app, body, 0.5, 0.25, 0.0);
    app.update();

    assert_eq!(
        app.world().resource::<SmokePool>().next,
        0,
        "threshold state emits no slot"
    );
    assert!(
        alive_slots(&app).is_empty(),
        "threshold state leaves every slot dead"
    );

    // Seed some particles, then drop to the threshold: no new emit and lives only decay.
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    let next_after_emit = app.world().resource::<SmokePool>().next;
    assert_eq!(next_after_emit, 6, "six slots emitted above threshold");
    let before: Vec<(Entity, f32)> = alive_slots(&app)
        .into_iter()
        .map(|slot| (slot, particle(&app, slot).life))
        .collect();

    set_drift(&mut app, body, 0.5, 0.25, 0.0);
    app.update();

    assert_eq!(
        app.world().resource::<SmokePool>().next,
        next_after_emit,
        "no new slot emitted at the threshold"
    );
    let after = alive_slots(&app);
    assert_eq!(after.len(), before.len(), "alive count only decays");
    for (slot, old_life) in before {
        assert_close(
            particle(&app, slot).life,
            old_life - DT,
            "existing particle life keeps decaying",
        );
    }
}

#[test]
fn particle_lifetime_opacity_and_size_follow_the_js_curves() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, _rear) = spawn_vehicle(&mut app, &tuning);

    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    let alive = alive_slots(&app);
    assert_eq!(alive.len(), 6, "emitted six slots");
    let recorded: Vec<_> = alive
        .iter()
        .map(|&slot| {
            let p = particle(&app, slot);
            let tr = transform(&app, slot);
            (slot, p.initial_size, p.velocity, tr.translation)
        })
        .collect();

    // Stop emission so the same slots age without being recycled.
    set_drift(&mut app, body, 0.0, 0.0, 0.0);
    app.update();

    let expected_life = tuning.smoke_max_life - 2.0 * DT;
    let t = smoke::smoke_t(expected_life, &tuning);
    assert_close(t, 2.0 * DT / tuning.smoke_max_life, "golden normalized age");
    let damping = smoke::smoke_damping(DT, &tuning);
    for (slot, initial_size, velocity_after_emit, position_after_emit) in recorded {
        let p = particle(&app, slot);
        assert_close(p.life, expected_life, "life after a second update");
        let expected_velocity = velocity_after_emit * damping;
        assert_vec_close(p.velocity, expected_velocity, "velocity damping");
        let expected_position = position_after_emit + expected_velocity * DT;
        assert_vec_close(
            transform(&app, slot).translation,
            expected_position,
            "position integrates the damped velocity",
        );
        assert_vec_close(
            transform(&app, slot).scale,
            Vec3::splat(smoke::smoke_size(initial_size, t, &tuning)),
            "size follows initial_size * (0.5 + t * 2.5)",
        );
        let expected_alpha = smoke::smoke_opacity(t, &tuning);
        assert_close(
            material_alpha(&app, slot),
            expected_alpha,
            "opacity follows (1 - t) * 0.25",
        );
        let base = material(&app, slot).base_color.to_srgba();
        assert_close(base.red, tuning.smoke_color.x, "material color r");
        assert_close(base.green, tuning.smoke_color.y, "material color g");
        assert_close(base.blue, tuning.smoke_color.z, "material color b");
    }

    // Run past `smoke_max_life`: every slot becomes dead, alpha 0 and scale 0.
    let extra = (tuning.smoke_max_life / DT).ceil() as usize + 2;
    for _ in 0..extra {
        app.update();
    }
    for slot in alive {
        let p = particle(&app, slot);
        assert_close(p.life, 0.0, "slot is dead after max life");
        assert_eq!(
            transform(&app, slot).scale,
            Vec3::ZERO,
            "dead slot is scaled to zero"
        );
        assert_close(
            material_alpha(&app, slot),
            0.0,
            "dead slot material alpha is zero",
        );
    }
}

#[test]
fn ring_buffer_wraps_and_recycles_slots() {
    let tuning = Tuning {
        smoke_pool_size: 8,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, rear) = spawn_vehicle(&mut app, &tuning);
    let rear_world = [
        app.world()
            .get::<GlobalTransform>(rear[0])
            .unwrap()
            .translation(),
        app.world()
            .get::<GlobalTransform>(rear[1])
            .unwrap()
            .translation(),
    ];
    let slots = slot_entities(&app);

    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    assert_eq!(
        app.world().resource::<SmokePool>().next,
        6,
        "first frame fills slots 0..6"
    );

    // Second emit writes 6 more into slots 6, 7, 0, 1, 2, 3 -> wraps > pool size 8.
    app.update();
    assert_eq!(
        app.world().resource::<SmokePool>().next,
        4,
        "(6 + 6) % 8 = 4: ring buffer wrapped"
    );
    assert_eq!(alive_slots(&app).len(), 8, "every slot is alive after wrap");

    let horizontal_bound =
        tuning.smoke_emit_jitter / 2.0 + (tuning.smoke_velocity_xz_spread / 2.0) * DT + TOL;
    for (index, &slot) in slots.iter().enumerate() {
        let p = particle(&app, slot);
        if index == 4 || index == 5 {
            assert_close(
                p.life,
                tuning.smoke_max_life - 2.0 * DT,
                "slots 4 and 5 keep aging",
            );
        } else {
            assert_close(
                p.life,
                tuning.smoke_max_life - DT,
                "recycled slots 0..4 and 6..8 get a fresh life",
            );
        }
    }
    for &slot in &slots[..4] {
        let (_wheel, horizontal) =
            nearest_rear_wheel_distance(transform(&app, slot).translation, rear_world);
        assert!(
            horizontal <= horizontal_bound,
            "recycled slot has a fresh wheel position: {horizontal} > {horizontal_bound}"
        );
    }
    for &slot in &slots[4..6] {
        let (_wheel, horizontal) =
            nearest_rear_wheel_distance(transform(&app, slot).translation, rear_world);
        assert!(
            horizontal
                <= horizontal_bound + (tuning.smoke_velocity_xz_spread / 2.0) * 2.0 * DT + TOL,
            "aged slot stays near the emitting wheel"
        );
    }
}

fn run_seeded(seed: u32) -> Vec<(Vec3, Vec3, f32)> {
    let tuning = Tuning {
        smoke_pool_size: 16,
        smoke_seed: seed,
        ..default()
    };
    let mut app = effects_app(tuning);
    let (body, _rear) = spawn_vehicle(&mut app, &tuning);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    for _ in 0..3 {
        app.update();
    }
    slot_entities(&app)
        .into_iter()
        .map(|slot| {
            let p = particle(&app, slot);
            (
                p.velocity,
                transform(&app, slot).translation,
                p.initial_size,
            )
        })
        .collect()
}

#[test]
fn seeded_jitter_is_deterministic_and_seed_dependent() {
    let first = run_seeded(1);
    let second = run_seeded(1);
    let other = run_seeded(2);
    assert_eq!(first.len(), 16, "all 16 slots observed");
    assert!(
        first
            .iter()
            .zip(&second)
            .any(|(a, _b)| a.0 != Vec3::ZERO || a.1 != Vec3::ZERO),
        "the scenario actually emitted particles"
    );
    for (a, b) in first.iter().zip(&second) {
        assert_eq!(a.0, b.0, "same seed: identical velocity");
        assert_eq!(a.1, b.1, "same seed: identical position");
        assert_eq!(a.2, b.2, "same seed: identical initial size");
    }
    let differs = first.iter().zip(&other).any(|(a, b)| {
        (a.0 - b.0).length() > TOL || (a.1 - b.1).length() > TOL || (a.2 - b.2).abs() > TOL
    });
    assert!(
        differs,
        "a different seed produces a different particle sequence"
    );
}

/// Headless app with the drift-marks update system, the shared assets and a seeded clock.
fn drift_app(tuning: Tuning) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        AssetPlugin::default(),
        MeshPlugin,
    ));
    app.init_asset::<StandardMaterial>();
    app.insert_resource(tuning);
    app.insert_resource(ControllerStyle::Arcade);
    app.init_resource::<VehicleInput>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        FIXED_DT_SECS,
    )));
    app.add_systems(Update, drift_marks::update_drift_marks);
    app.finish();
    drift_marks::spawn_drift_marks(app.world_mut());
    // Prime the clock: `TimePlugin`'s first update has delta 0.
    app.update();
    app
}

fn wheel_world(app: &App, entity: Entity) -> Vec3 {
    app.world()
        .get::<GlobalTransform>(entity)
        .expect("wheel has GlobalTransform")
        .translation()
}

/// Moves a wheel `Transform`, mirrors it into `GlobalTransform` so the same update's `Update`
/// systems observe the new position, then runs one update.
fn move_wheel(app: &mut App, entity: Entity, translation: Vec3) {
    let transform = {
        let mut transform = app
            .world_mut()
            .get_mut::<Transform>(entity)
            .expect("wheel has Transform");
        transform.translation = translation;
        *transform
    };
    *app.world_mut()
        .get_mut::<GlobalTransform>(entity)
        .expect("wheel has GlobalTransform") = GlobalTransform::from(transform);
    app.update();
}

/// Spawns a body and one rear wheel (motorcycle-like trail count) and primes transforms.
fn spawn_single_rear_vehicle(app: &mut App, tuning: &Tuning) -> (Entity, Entity) {
    let body = app
        .world_mut()
        .spawn((
            VehicleBody,
            VehicleState::default(),
            BodyTilt::default(),
            Transform::from_xyz(0.0, 0.5, 0.0),
        ))
        .id();
    let component = wheel(false, true, tuning);
    let rear = app
        .world_mut()
        .spawn((component, Transform::from_translation(component.mount)))
        .id();
    app.update();
    (body, rear)
}

fn ground_point(world: Vec3, tuning: &Tuning) -> Vec3 {
    Vec3::new(world.x, drift_marks::ground_mark_y(0.0, tuning), world.z)
}

#[test]
fn drift_marks_gate_requires_intensity_and_speed() {
    let tuning = Tuning::default();
    let mut app = drift_app(tuning);
    let (body, rear) = spawn_vehicle(&mut app, &tuning);
    // The priming update ran with the default non-drifting state: trails exist for the two rear
    // wheels only and no segment was written.
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(marks.trails.len(), 2, "one trail per rear wheel");
        assert!(marks.trails.contains_key(&rear[0]));
        assert!(marks.trails.contains_key(&rear[1]));
        assert_eq!(
            marks.segment_count(),
            0,
            "stationary default state writes none"
        );
        assert_eq!(marks.ring_index, 0);
    }
    let stationary_start = wheel_world(&app, rear[0]);
    move_wheel(
        &mut app,
        rear[0],
        stationary_start + Vec3::new(0.0, 0.0, 0.1),
    );
    assert_eq!(
        app.world().resource::<DriftMarks>().segment_count(),
        0,
        "moving without drifting writes no segment"
    );

    // Drifting: speed 0.9, acceleration 0.2, lean 0 -> intensity 0.7 > 0.5, |speed| > 0.15.
    assert!(drift_marks::should_emit_marks(0.7, 0.9, &tuning));
    let pos_left = wheel_world(&app, rear[0]);
    let pos_right = wheel_world(&app, rear[1]);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update(); // first emitting frame records prev only
    assert_eq!(
        app.world().resource::<DriftMarks>().segment_count(),
        0,
        "first emitting frame records the point but writes no segment"
    );
    assert_eq!(app.world().resource::<DriftMarks>().ring_index, 0);
    move_wheel(&mut app, rear[0], pos_left + Vec3::new(0.0, 0.0, 0.1));
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(
            marks.segment_count(),
            1,
            "second emitting frame writes a segment"
        );
        assert_eq!(marks.ring_index, 1);
    }
    move_wheel(&mut app, rear[1], pos_right + Vec3::new(0.0, 0.0, 0.1));
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(marks.segment_count(), 2, "the other rear wheel also trails");
        assert_eq!(marks.ring_index, 2);
    }

    // Speed gate: intensity |0.15 - (-0.4)| = 0.55 > 0.5, but |speed| == 0.15 (strict >) fails.
    assert!(!drift_marks::should_emit_marks(0.55, 0.15, &tuning));
    set_drift(&mut app, body, 0.15, -0.4, 0.0);
    move_wheel(&mut app, rear[0], pos_left + Vec3::new(0.0, 0.0, 0.2));
    assert_eq!(
        app.world().resource::<DriftMarks>().ring_index,
        2,
        "speed gate blocks emission"
    );
    assert_eq!(app.world().resource::<DriftMarks>().segment_count(), 2);

    // Intensity gate: speed 0.6, acceleration 0.25 -> intensity 0.35 <= 0.5 -> no emit.
    set_drift(&mut app, body, 0.6, 0.25, 0.0);
    move_wheel(&mut app, rear[0], pos_left + Vec3::new(0.0, 0.0, 0.3));
    assert_eq!(
        app.world().resource::<DriftMarks>().ring_index,
        2,
        "intensity gate blocks emission"
    );
    assert_eq!(app.world().resource::<DriftMarks>().segment_count(), 2);
}

#[test]
fn drift_marks_accumulate_geometry_alpha_and_assets() {
    let tuning = Tuning {
        drift_mark_max_segments: 8,
        ..default()
    };
    let mut app = drift_app(tuning);
    let (body, wheel_entity) = spawn_single_rear_vehicle(&mut app, &tuning);
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(marks.trails.len(), 1, "single rear wheel: one trail");
        assert_eq!(marks.segments.len(), tuning.drift_mark_max_segments);
    }
    let start = wheel_world(&app, wheel_entity);
    let start_ground = ground_point(start, &tuning);
    let intensity = 0.7_f32;
    let alpha = drift_marks::mark_alpha(intensity, &tuning);
    assert_close(
        alpha,
        (intensity - tuning.drift_mark_threshold)
            / (tuning.drift_mark_intensity_max - tuning.drift_mark_threshold),
        "alpha golden (intensity - 0.5) / 1.5",
    );
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update(); // records prev at the initial wheel position
    let moved = start + Vec3::new(0.0, 0.0, 0.1);
    move_wheel(&mut app, wheel_entity, moved);
    let end_ground = ground_point(moved, &tuning);
    let side = Vec3::new(1.0, 0.0, 0.0) * tuning.drift_mark_width;
    let expected_vertices = [
        start_ground + side,
        start_ground - side,
        end_ground - side,
        start_ground + side,
        end_ground - side,
        end_ground + side,
    ];
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(marks.segment_count(), 1);
    assert_eq!(marks.ring_index, 1);
    let segment = marks.segments[0].expect("slot 0 holds the segment");
    for (vertex, expected) in segment.vertices.iter().zip(expected_vertices) {
        assert_vec_close(*vertex, expected, "ribbon vertex");
        assert_close(
            vertex.y,
            tuning.drift_mark_y_offset,
            "ground mark height 0 + 0.05",
        );
    }
    for a in segment.alpha {
        assert_close(a, alpha, "per-vertex alpha");
    }
    assert_close(
        (segment.vertices[0] - segment.vertices[1]).length(),
        2.0 * tuning.drift_mark_width,
        "side vector spans 2 * WIDTH between left and right edges",
    );

    // Mesh asset: segments * 6 vertices, per-vertex alpha in color attribute.
    let mesh_handle = marks.mesh.clone();
    let material_handle = marks.material.clone();
    let ribbon_entity = marks.entity;
    let mesh_assets = app.world().resource::<Assets<Mesh>>();
    let mesh = mesh_assets
        .get(&mesh_handle)
        .expect("ribbon mesh asset exists");
    match mesh
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .expect("positions attribute")
    {
        VertexAttributeValues::Float32x3(positions) => {
            assert_eq!(positions.len(), 6, "one segment = six vertices");
            for p in positions {
                assert_close(p[1], tuning.drift_mark_y_offset, "mesh position y");
            }
        }
        other => panic!("unexpected position attribute: {other:?}"),
    }
    match mesh
        .attribute(Mesh::ATTRIBUTE_COLOR)
        .expect("color attribute")
    {
        VertexAttributeValues::Float32x4(colors) => {
            assert_eq!(colors.len(), 6, "one color per vertex");
            for c in colors {
                assert_eq!(c[0], 1.0, "JS pre-fills vertex color RGB with 1");
                assert_eq!(c[1], 1.0);
                assert_eq!(c[2], 1.0);
                assert_close(c[3], alpha, "vertex alpha carries per-segment alpha");
            }
        }
        other => panic!("unexpected color attribute: {other:?}"),
    }

    // Material asset: 0x111111, opacity 0.5, blended and double-sided.
    let material_assets = app.world().resource::<Assets<StandardMaterial>>();
    let material = material_assets
        .get(&material_handle)
        .expect("ribbon material asset exists");
    let base = material.base_color.to_srgba();
    assert_close(base.red, 17.0 / 255.0, "0x111111 red");
    assert_close(base.green, 17.0 / 255.0, "0x111111 green");
    assert_close(base.blue, 17.0 / 255.0, "0x111111 blue");
    assert_close(base.alpha, tuning.drift_mark_opacity, "opacity 0.5");
    assert_eq!(material.alpha_mode, AlphaMode::Blend, "blended ribbon");
    assert_eq!(material.cull_mode, None, "double-sided: no face culling");
    assert!(material.double_sided, "two-sided lighting flag");
    assert!(material.unlit, "JS MeshBasicMaterial parity: unlit ribbon");
    assert_eq!(
        app.world().get::<Mesh3d>(ribbon_entity).expect("Mesh3d").0,
        mesh_handle,
        "ribbon entity holds the mesh handle"
    );
    assert_eq!(
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(ribbon_entity)
            .expect("MeshMaterial3d")
            .0,
        material_handle,
        "ribbon entity holds the material handle"
    );

    // A second segment accumulates: ring advances and the mesh grows to 12 vertices.
    let moved_again = moved + Vec3::new(0.0, 0.0, 0.1);
    move_wheel(&mut app, wheel_entity, moved_again);
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(marks.segment_count(), 2);
    assert_eq!(marks.ring_index, 2);
    let mesh_assets = app.world().resource::<Assets<Mesh>>();
    let mesh = mesh_assets.get(&marks.mesh).expect("mesh asset");
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() {
        VertexAttributeValues::Float32x3(positions) => {
            assert_eq!(positions.len(), 12, "two segments = twelve vertices");
        }
        other => panic!("unexpected position attribute: {other:?}"),
    }
}

#[test]
fn drift_marks_skip_short_segments_and_keep_previous_point() {
    let tuning = Tuning::default();
    let mut app = drift_app(tuning);
    let (body, wheel_entity) = spawn_single_rear_vehicle(&mut app, &tuning);
    let start = wheel_world(&app, wheel_entity);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update(); // prev = start
    let short1 = start + Vec3::new(0.0, 0.0, 0.01);
    move_wheel(&mut app, wheel_entity, short1);
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(
            marks.segment_count(),
            0,
            "0.01 < 0.02: short segment skipped"
        );
        assert_eq!(marks.ring_index, 0);
        let trail = marks.trails.get(&wheel_entity).expect("trail");
        assert!(trail.active, "trail stays active across a skipped segment");
        assert_vec_close(
            trail.prev,
            ground_point(short1, &tuning),
            "prev still updates when the segment is skipped",
        );
    }
    let short2 = short1 + Vec3::new(0.0, 0.0, 0.01);
    move_wheel(&mut app, wheel_entity, short2);
    assert_eq!(
        app.world().resource::<DriftMarks>().segment_count(),
        0,
        "another 0.01 step stays below the minimum from the updated prev"
    );
    let long = short2 + Vec3::new(0.0, 0.0, 0.03);
    move_wheel(&mut app, wheel_entity, long);
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(marks.segment_count(), 1, "0.03 >= 0.02: segment written");
    assert_eq!(marks.ring_index, 1);
    let expected = drift_marks::ribbon_segment(
        ground_point(short2, &tuning),
        ground_point(long, &tuning),
        0.7,
        &tuning,
    )
    .expect("segment above the minimum length");
    let segment = marks.segments[0].expect("slot 0");
    for (actual, want) in segment.vertices.iter().zip(expected.vertices) {
        assert_vec_close(
            *actual,
            want,
            "segment starts at the updated prev point, not the skipped one",
        );
    }
}

#[test]
fn drift_marks_ring_buffer_wraps_and_overwrites_oldest() {
    let tuning = Tuning {
        drift_mark_max_segments: 4,
        ..default()
    };
    let mut app = drift_app(tuning);
    let (body, wheel_entity) = spawn_single_rear_vehicle(&mut app, &tuning);
    let start = wheel_world(&app, wheel_entity);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update(); // records prev at start
    for step in 1..=6 {
        let target = start + Vec3::new(0.0, 0.0, 0.1 * step as f32);
        move_wheel(&mut app, wheel_entity, target);
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(
            marks.ring_index,
            step % tuning.drift_mark_max_segments,
            "ring index wraps modulo MAX_SEGMENTS"
        );
        assert_eq!(
            marks.segment_count(),
            step.min(tuning.drift_mark_max_segments),
            "segment count saturates at the ring size"
        );
    }
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(marks.segment_count(), 4);
    assert_eq!(marks.ring_index, 2, "6 % 4 = 2");
    assert_eq!(
        drift_marks::next_ring_index(3, &tuning),
        0,
        "wrap at last slot"
    );
    let base_z = start.z;
    // Step 5 overwrote the oldest slot (0): it now spans 0.4..0.5 instead of 0.0..0.1.
    let slot0 = marks.segments[0].expect("slot 0 overwritten");
    assert_close(
        slot0.vertices[0].z,
        base_z + 0.4,
        "oldest segment overwritten by the fifth segment",
    );
    assert_close(slot0.vertices[2].z, base_z + 0.5, "fifth segment end");
    let slot1 = marks.segments[1].expect("slot 1 overwritten");
    assert_close(slot1.vertices[0].z, base_z + 0.5, "sixth segment start");
    assert_close(slot1.vertices[2].z, base_z + 0.6, "sixth segment end");
    let slot2 = marks.segments[2].expect("slot 2 kept");
    assert_close(
        slot2.vertices[0].z,
        base_z + 0.2,
        "slot 2 still holds the third segment",
    );
    // Mesh rebuild mirrors the ring buffer only: 4 live segments = 24 vertices.
    let mesh_assets = app.world().resource::<Assets<Mesh>>();
    let mesh = mesh_assets.get(&marks.mesh).expect("mesh");
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() {
        VertexAttributeValues::Float32x3(positions) => {
            assert_eq!(positions.len(), 24, "only the four ring slots are meshed");
        }
        other => panic!("unexpected position attribute: {other:?}"),
    }
}

#[test]
fn drift_marks_stroke_reset_does_not_connect_across_the_gap() {
    let tuning = Tuning::default();
    let mut app = drift_app(tuning);
    let (body, wheel_entity) = spawn_single_rear_vehicle(&mut app, &tuning);
    let start = wheel_world(&app, wheel_entity);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    let first_end = start + Vec3::new(0.0, 0.0, 0.1);
    move_wheel(&mut app, wheel_entity, first_end);
    assert_eq!(app.world().resource::<DriftMarks>().segment_count(), 1);

    // Stop emitting (speed below the gate) and teleport the wheel far away.
    set_drift(&mut app, body, 0.1, 0.0, 0.0);
    let far = start + Vec3::new(0.0, 0.0, 5.0);
    move_wheel(&mut app, wheel_entity, far);
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(marks.segment_count(), 1, "no emission while below the gate");
        let trail = marks.trails.get(&wheel_entity).expect("trail");
        assert!(!trail.active, "trail deactivates when emission stops");
    }

    // Emit again: the first emitting frame only records the new stroke origin.
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    assert_eq!(
        app.world().resource::<DriftMarks>().segment_count(),
        1,
        "first emitting frame records the new stroke origin only"
    );
    let next = far + Vec3::new(0.0, 0.0, 0.1);
    move_wheel(&mut app, wheel_entity, next);
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(
        marks.segment_count(),
        2,
        "new stroke writes its own segment"
    );
    assert_eq!(marks.ring_index, 2);
    let segment = marks.segments[1].expect("second slot");
    let expected_start = ground_point(far, &tuning);
    assert_vec_close(
        segment.vertices[0],
        expected_start + Vec3::new(tuning.drift_mark_width, 0.0, 0.0),
        "new stroke starts at the far position",
    );
    for vertex in segment.vertices {
        assert!(
            vertex.z >= far.z - TOL,
            "no connector spans the gap: {vertex:?}"
        );
    }
}

#[test]
fn drift_marks_track_one_trail_per_rear_wheel_entity() {
    let tuning = Tuning::default();

    // Single rear wheel (motorcycle-like): one trail, one segment per movement.
    let mut app = drift_app(tuning);
    let (body, single_rear) = spawn_single_rear_vehicle(&mut app, &tuning);
    assert_eq!(
        app.world().resource::<DriftMarks>().trails.len(),
        1,
        "one rear wheel -> one trail"
    );
    let single_start = wheel_world(&app, single_rear);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    move_wheel(
        &mut app,
        single_rear,
        single_start + Vec3::new(0.0, 0.0, 0.1),
    );
    assert_eq!(app.world().resource::<DriftMarks>().segment_count(), 1);

    // Truck-like: two rear wheels plus two front wheels -> two trails, front wheels ignored.
    let mut app = drift_app(tuning);
    let (body, rear) = spawn_vehicle(&mut app, &tuning);
    {
        let marks = app.world().resource::<DriftMarks>();
        assert_eq!(marks.trails.len(), 2, "two rear wheels -> two trails");
        assert!(marks.trails.contains_key(&rear[0]));
        assert!(marks.trails.contains_key(&rear[1]));
    }
    let left_start = wheel_world(&app, rear[0]);
    let right_start = wheel_world(&app, rear[1]);
    set_drift(&mut app, body, 0.9, 0.2, 0.0);
    app.update();
    move_wheel(&mut app, rear[0], left_start + Vec3::new(0.0, 0.0, 0.1));
    move_wheel(&mut app, rear[1], right_start + Vec3::new(0.0, 0.0, 0.1));
    let marks = app.world().resource::<DriftMarks>();
    assert_eq!(
        marks.segment_count(),
        2,
        "each rear wheel accumulated its own segment"
    );
    assert_eq!(marks.ring_index, 2);
    let segments: Vec<MarkSegment> = marks.segments.iter().flatten().copied().collect();
    let mut xs: Vec<f32> = segments.iter().map(|s| s.vertices[0].x).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(
        xs[0] < 0.0 && xs[1] > 0.0,
        "segments come from both rear wheels: {xs:?}"
    );
}
