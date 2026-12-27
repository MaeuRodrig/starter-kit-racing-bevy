//! Headless track tests (plan §4 R3, §5).
//!
//! Layout data (`cells.rs`) and the collider recipe (`colliders.rs`) are checked against golden
//! numbers derived from the JS reference (`origin/kit-Racing-js/js/Track.js`,
//! `origin/kit-Racing-js/js/Physics.js`); the spawn and wall-collision acceptance checks run on the
//! real physics backend with plain `PhysicsWorld`/`Game` values.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::game::Game;
use starter_kit_racing::game::lap_timer::LapTimer;
use starter_kit_racing::gfx::assets::ModelLibrary;
use starter_kit_racing::math::{Quat, Vec3};
use starter_kit_racing::physics::{BodyHandle, PhysicsWorld};
use starter_kit_racing::track::cells::{
    CELL_RAW, CELL_SIZE, GRID_SCALE, TRACK_CELLS, TRACK_VISUAL_Y, TrackCell, TrackCellKind,
    TrackOrient,
};
use starter_kit_racing::track::colliders::{StaticBoxSpec, WALL_Y, cell_collider_specs};
use starter_kit_racing::track::decor::{self, NPC_TRUCKS};
use starter_kit_racing::track::{
    self, StaticVisual, TrackSpawn, colliders, spawn_track, spawn_track_visuals,
};
use starter_kit_racing::vehicle::{ControllerStyle, VehicleState, arcade};

const DT: f32 = 1.0 / 60.0;

/// JS `TRACK_CELLS` verbatim (grid x, grid z, kind, orient code).
const JS_TRACK_CELLS: [(i32, i32, TrackCellKind, TrackOrient); 16] = [
    (-3, -3, TrackCellKind::Corner, TrackOrient::Deg90),
    (-2, -3, TrackCellKind::Straight, TrackOrient::Deg270),
    (-1, -3, TrackCellKind::Straight, TrackOrient::Deg270),
    (0, -3, TrackCellKind::Corner, TrackOrient::Deg0),
    (-3, -2, TrackCellKind::Straight, TrackOrient::Deg0),
    (0, -2, TrackCellKind::Straight, TrackOrient::Deg0),
    (-3, -1, TrackCellKind::Corner, TrackOrient::Deg180),
    (-2, -1, TrackCellKind::Corner, TrackOrient::Deg0),
    (0, -1, TrackCellKind::Straight, TrackOrient::Deg0),
    (-2, 0, TrackCellKind::Straight, TrackOrient::Deg180),
    (0, 0, TrackCellKind::Finish, TrackOrient::Deg0),
    (-2, 1, TrackCellKind::Straight, TrackOrient::Deg180),
    (0, 1, TrackCellKind::Straight, TrackOrient::Deg0),
    (-2, 2, TrackCellKind::Corner, TrackOrient::Deg180),
    (-1, 2, TrackCellKind::Straight, TrackOrient::Deg90),
    (0, 2, TrackCellKind::Corner, TrackOrient::Deg270),
];

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_track_{}_{label}",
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

fn assets_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn load_models() -> ModelLibrary {
    ModelLibrary::load(&assets_root()).expect("all 13 GLB models parse headless")
}

/// Builds a headless game with an isolated lap timer storage directory.
fn headless_game(style: ControllerStyle) -> (Game, TempDir) {
    let dir = TempDir::new("game");
    let tuning = Tuning::default();
    let timer = LapTimer::new(&TRACK_CELLS, "", dir.path());
    let game = Game::with_style(tuning, style, timer);
    (game, dir)
}

fn assert_vec3_close(actual: Vec3, expected: Vec3, tolerance: f32, label: &str) {
    assert!(
        (actual - expected).length() < tolerance,
        "{label}: expected {expected:?}, got {actual:?}"
    );
}

fn assert_rotation_close(actual: Quat, expected: Quat, label: &str) {
    assert!(
        actual.dot(expected).abs() > 0.9999,
        "{label}: expected rotation {expected:?}, got {actual:?}"
    );
}

#[test]
fn default_layout_matches_the_js_track_cells_table() {
    assert_eq!(TRACK_CELLS.len(), 16, "the default layout has 16 cells");
    let actual: Vec<(i32, i32, TrackCellKind, TrackOrient)> = TRACK_CELLS
        .iter()
        .map(|cell| (cell.grid_x, cell.grid_z, cell.kind, cell.orient))
        .collect();
    assert_eq!(
        actual,
        JS_TRACK_CELLS.to_vec(),
        "the default layout is the JS TRACK_CELLS table in order"
    );
}

#[test]
fn cell_kinds_and_orientations_keep_the_source_conventions() {
    // JS `ORIENT_DEG = { 0: 0, 10: 180, 16: 90, 22: 270 }`.
    assert_eq!(TrackOrient::from_code(0), Some(TrackOrient::Deg0));
    assert_eq!(TrackOrient::from_code(10), Some(TrackOrient::Deg180));
    assert_eq!(TrackOrient::from_code(16), Some(TrackOrient::Deg90));
    assert_eq!(TrackOrient::from_code(22), Some(TrackOrient::Deg270));
    assert_eq!(TrackOrient::from_code(1), None);

    assert_eq!(TrackOrient::Deg0.degrees(), 0.0);
    assert_eq!(TrackOrient::Deg90.degrees(), 90.0);
    assert_eq!(TrackOrient::Deg180.degrees(), 180.0);
    assert_eq!(TrackOrient::Deg270.degrees(), 270.0);
    assert!((TrackOrient::Deg90.radians() - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
    assert!((TrackOrient::Deg180.radians() - core::f32::consts::PI).abs() < 1e-6);
    assert!((TrackOrient::Deg270.radians() - 3.0 * core::f32::consts::FRAC_PI_2).abs() < 1e-6);

    assert_eq!(TrackCellKind::Straight.model_name(), "track-straight");
    assert_eq!(TrackCellKind::Corner.model_name(), "track-corner");
    assert_eq!(TrackCellKind::Bump.model_name(), "track-bump");
    assert_eq!(TrackCellKind::Finish.model_name(), "track-finish");

    // JS `buildWallColliders` skips `track-bump`; every other kind carries colliders.
    assert!(!TrackCellKind::Bump.has_colliders());
    assert!(TrackCellKind::Straight.has_colliders());
    assert!(TrackCellKind::Corner.has_colliders());
    assert!(TrackCellKind::Finish.has_colliders());

    let mut counts = [0usize; 4];
    for cell in &TRACK_CELLS {
        counts[match cell.kind {
            TrackCellKind::Straight => 0,
            TrackCellKind::Corner => 1,
            TrackCellKind::Bump => 2,
            TrackCellKind::Finish => 3,
        }] += 1;
    }
    assert_eq!(
        counts,
        [9, 6, 0, 1],
        "the default layout is 9 straights, 6 corners, 0 bumps and 1 finish"
    );
}

#[test]
fn cell_world_placement_uses_gridmap_scale_and_offset() {
    // JS: `CELL_RAW = 9.99`, `GRID_SCALE = 0.75`, piece x/z = `(g + 0.5) * CELL_RAW`, then the
    // track group scales by 0.75 and sits at y = -0.5 with the piece at y = 0.5.
    assert_eq!(CELL_RAW, 9.99);
    assert_eq!(GRID_SCALE, 0.75);
    assert!((CELL_SIZE - 7.4925).abs() < 1e-5);
    assert!((TRACK_VISUAL_Y - (0.5 * 0.75 - 0.5)).abs() < 1e-6);

    let finish = TrackCell::new(0, 0, TrackCellKind::Finish, TrackOrient::Deg0);
    let center = finish.world_center();
    assert!((center.x - 3.74625).abs() < 1e-4, "x = {}", center.x);
    assert!((center.y - -0.125).abs() < 1e-6, "y = {}", center.y);
    assert!((center.z - 3.74625).abs() < 1e-4, "z = {}", center.z);
    assert_eq!(finish.yaw(), 0.0);

    let corner = TrackCell::new(-3, -3, TrackCellKind::Corner, TrackOrient::Deg90);
    let center = corner.world_center();
    assert!((center.x - -18.73125).abs() < 1e-4, "x = {}", center.x);
    assert!((center.z - -18.73125).abs() < 1e-4, "z = {}", center.z);
    assert!((corner.yaw() - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
}

#[test]
fn straight_and_finish_cells_emit_two_side_walls() {
    // JS: hThick = 0.25 * 0.75, hHeight = 1.5 * 0.75, hLen = 4.995 * 0.75, wallY = 1.0,
    // wall offset 4.75 * 0.75 = 3.5625 from the cell centre line, yaw = cell orientation.
    let straight = TrackCell::new(-2, 0, TrackCellKind::Straight, TrackOrient::Deg180);
    let specs = cell_collider_specs(&straight);
    assert_eq!(specs.len(), 2, "a straight emits two side walls");
    let half = Vec3::new(0.1875, 1.125, 3.74625);
    for (index, expected_x) in [-7.67625_f32, -14.80125].into_iter().enumerate() {
        let spec = specs[index];
        assert_vec3_close(spec.half_extents, half, 1e-3, "straight wall half extents");
        assert_vec3_close(
            spec.position,
            Vec3::new(expected_x, 1.0, 3.74625),
            1e-3,
            "straight wall position",
        );
        assert_rotation_close(
            spec.rotation,
            Quat::from_rotation_y(core::f32::consts::PI),
            "straight wall yaw follows the cell orientation",
        );
        assert_eq!(spec.friction, 0.0);
        assert_eq!(spec.restitution, 0.1);
    }
    assert!((WALL_Y - 1.0).abs() < 1e-6);

    let finish = TrackCell::new(0, 0, TrackCellKind::Finish, TrackOrient::Deg0);
    let specs = cell_collider_specs(&finish);
    assert_eq!(
        specs.len(),
        2,
        "a finish emits the same two walls as a straight"
    );
    assert_vec3_close(
        specs[0].position,
        Vec3::new(0.18375, 1.0, 3.74625),
        1e-3,
        "finish wall 0",
    );
    assert_vec3_close(
        specs[1].position,
        Vec3::new(7.30875, 1.0, 3.74625),
        1e-3,
        "finish wall 1",
    );
    assert_rotation_close(
        specs[0].rotation,
        Quat::IDENTITY,
        "unoriented finish keeps identity yaw",
    );

    // Straight at 270°: walls sit along z instead of x.
    let turned = TrackCell::new(-2, -3, TrackCellKind::Straight, TrackOrient::Deg270);
    let specs = cell_collider_specs(&turned);
    assert_eq!(specs.len(), 2);
    assert_vec3_close(
        specs[0].position,
        Vec3::new(-11.23875, 1.0, -22.29375),
        1e-3,
        "270-degree wall 0",
    );
    assert_vec3_close(
        specs[1].position,
        Vec3::new(-11.23875, 1.0, -15.16875),
        1e-3,
        "270-degree wall 1",
    );
    assert_rotation_close(
        specs[0].rotation,
        Quat::from_xyzw(
            0.0,
            core::f32::consts::FRAC_1_SQRT_2,
            0.0,
            -core::f32::consts::FRAC_1_SQRT_2,
        ),
        "270-degree wall yaw",
    );
}

#[test]
fn corner_cell_emits_eight_outer_and_three_inner_arc_segments() {
    let corner = TrackCell::new(-3, -3, TrackCellKind::Corner, TrackOrient::Deg90);
    let specs = cell_collider_specs(&corner);
    assert_eq!(
        specs.len(),
        11,
        "a corner emits 8 outer + 3 inner arc boxes"
    );

    // Golden numbers: outer radius 9.74 × 8 segments, inner radius 0.25 × 3 segments, wallY 1.0,
    // scaled by GRID_SCALE 0.75 around the rotated arc centre.
    let outer: [(f32, f32, [f32; 4]); 8] = [
        (-15.70102, -22.25482, [0.0, 0.740951, 0.0, 0.671559]),
        (-17.10553, -21.97545, [0.0, 0.803208, 0.0, 0.595699]),
        (-18.42855, -21.42744, [0.0, 0.857729, 0.0, 0.514103]),
        (-19.61924, -20.63184, [0.0, 0.903989, 0.0, 0.427555]),
        (-20.63184, -19.61924, [0.0, 0.941544, 0.0, 0.336890]),
        (-21.42744, -18.42855, [0.0, 0.970031, 0.0, 0.242980]),
        (-21.97545, -17.10553, [0.0, 0.989177, 0.0, 0.146730]),
        (-22.25482, -15.70102, [0.0, 0.998795, 0.0, 0.049068]),
    ];
    let inner: [(f32, f32, [f32; 4]); 3] = [
        (-15.03353, -15.16611, [0.0, 0.793353, 0.0, 0.608761]),
        (-15.11758, -15.11758, [0.0, 0.923880, 0.0, 0.382683]),
        (-15.16611, -15.03353, [0.0, 0.991445, 0.0, 0.130526]),
    ];

    for (index, (x, z, quat)) in outer.into_iter().enumerate() {
        let spec = specs[index];
        assert_vec3_close(
            spec.half_extents,
            Vec3::new(0.1875, 1.125, 0.7171667),
            1e-3,
            "outer arc half extents",
        );
        assert_vec3_close(
            spec.position,
            Vec3::new(x, 1.0, z),
            1e-3,
            "outer arc position",
        );
        assert_rotation_close(
            spec.rotation,
            Quat::from_xyzw(quat[0], quat[1], quat[2], quat[3]),
            "outer arc yaw",
        );
    }
    for (index, (x, z, quat)) in inner.into_iter().enumerate() {
        let spec = specs[8 + index];
        assert_vec3_close(
            spec.half_extents,
            Vec3::new(0.1875, 1.125, 0.049087),
            1e-3,
            "inner arc half extents",
        );
        assert_vec3_close(
            spec.position,
            Vec3::new(x, 1.0, z),
            1e-3,
            "inner arc position",
        );
        assert_rotation_close(
            spec.rotation,
            Quat::from_xyzw(quat[0], quat[1], quat[2], quat[3]),
            "inner arc yaw",
        );
    }
}

#[test]
fn bump_cell_emits_no_colliders() {
    let bump = TrackCell::new(0, 0, TrackCellKind::Bump, TrackOrient::Deg0);
    assert!(
        cell_collider_specs(&bump).is_empty(),
        "the JS collider builder skips track-bump"
    );
}

#[test]
fn default_layout_emits_86_collider_specs() {
    let specs = colliders::track_collider_specs(TRACK_CELLS.as_slice());
    assert_eq!(
        specs.len(),
        86,
        "10 straight/finish cells x 2 walls + 6 corner cells x 11 arc boxes"
    );
    assert!(
        specs
            .iter()
            .all(|spec: &StaticBoxSpec| (spec.position.y - 1.0).abs() < 1e-6),
        "every wall box centre sits at y = 1.0"
    );
}

#[test]
fn spawn_track_colliders_places_every_wall_box_in_the_world() {
    let mut physics = PhysicsWorld::new();
    let handles = colliders::spawn_track_colliders(&mut physics, TRACK_CELLS.as_slice());
    assert_eq!(handles.len(), 86, "all 86 wall boxes are spawned");
    let unique: BTreeSet<BodyHandle> = handles.iter().copied().collect();
    assert_eq!(
        unique.len(),
        86,
        "every spawned wall has its own body handle"
    );

    // Probe the world through the physics contract: a downward ray over a wall centre hits the
    // wall top (y = 1.0 + 1.125), while the cell interior only sees the 60×60 ground plane.
    // The contract guarantees scene queries see freshly spawned colliders after one fixed step
    // (the backend initializes them in its sync pass), so step first.
    physics.step(DT);
    let wall_top = physics
        .probe_ray(
            Vec3::new(0.18375, 5.0, 3.74625),
            Vec3::NEG_Y,
            10.0,
            handles[0],
        )
        .expect("the finish wall 0 box is a real collider");
    assert!(
        (wall_top.point.y - 2.125).abs() < 0.05,
        "wall top sits at y = wallY + half height = 2.125, got {}",
        wall_top.point.y
    );
}

#[test]
fn spawn_track_visuals_place_each_cell_with_gridmap_scale_and_yaw() {
    let models = load_models();
    let visuals: Vec<StaticVisual> = spawn_track_visuals(&models, TRACK_CELLS.as_slice());
    assert_eq!(visuals.len(), 16, "one model placement per track cell");
    for (visual, cell) in visuals.iter().zip(TRACK_CELLS.iter()) {
        assert_eq!(
            visual.model,
            cell.kind.model_name(),
            "cell visual uses its cell kind's GLB model"
        );
        assert!(
            models.model(visual.model).is_some(),
            "cell model {} is loaded from the parsed library",
            visual.model
        );
    }

    // TRACK_CELLS[10] is the Finish cell at grid (0, 0): centre (3.74625, -0.125, 3.74625).
    let finish = visuals[10];
    assert_vec3_close(
        finish.transform.translation,
        Vec3::new(3.74625, -0.125, 3.74625),
        1e-3,
        "finish cell centre uses the GridMap placement",
    );
    assert_vec3_close(
        finish.transform.scale,
        Vec3::splat(GRID_SCALE),
        1e-6,
        "cell visual carries the 0.75 GridMap scale",
    );
    assert_rotation_close(finish.transform.rotation, Quat::IDENTITY, "finish cell yaw");

    // TRACK_CELLS[0] is the Corner cell at grid (-3, -3), orientation 90°.
    let corner = visuals[0];
    assert_vec3_close(
        corner.transform.translation,
        Vec3::new(-18.73125, -0.125, -18.73125),
        1e-3,
        "corner cell centre",
    );
    assert_rotation_close(
        corner.transform.rotation,
        Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
        "corner cell yaw is 90 degrees",
    );
}

#[test]
fn three_static_npc_trucks_are_placed_from_the_js_table() {
    let models = load_models();
    let npcs = decor::spawn_npc_trucks(&models);
    assert_eq!(npcs.len(), 3, "3 static NPC trucks are placed");

    for (visual, spec) in npcs.iter().zip(NPC_TRUCKS.iter()) {
        assert_vec3_close(
            visual.transform.translation,
            spec.position,
            1e-4,
            "NPC truck sits at the JS position",
        );
        assert_rotation_close(
            visual.transform.rotation,
            Quat::from_rotation_y((spec.yaw_degrees + 180.0).to_radians()),
            "NPC truck yaw is rotDeg + 180",
        );
        assert_vec3_close(
            visual.transform.scale,
            Vec3::splat(0.5),
            1e-6,
            "NPC truck uses the 0.5 vehicle root scale",
        );
        assert_eq!(visual.model, spec.model);
        assert!(
            models.model(visual.model).is_some(),
            "NPC truck model {} is loaded from the parsed library",
            visual.model
        );
    }

    assert_eq!(NPC_TRUCKS[0].model, "vehicle-truck-green");
    assert_eq!(NPC_TRUCKS[1].model, "vehicle-truck-purple");
    assert_eq!(NPC_TRUCKS[2].model, "vehicle-truck-red");
}

#[test]
fn spawn_track_builds_16_cell_visuals_86_colliders_and_3_npc_trucks() {
    let models = load_models();
    let mut physics = PhysicsWorld::new();
    let TrackSpawn {
        visuals,
        colliders: collider_handles,
        npcs,
    } = spawn_track(&mut physics, TRACK_CELLS.as_slice(), &models);
    assert_eq!(visuals.len(), 16, "16 cell visuals");
    assert_eq!(collider_handles.len(), 86, "86 static wall boxes");
    assert_eq!(npcs.len(), 3, "3 static NPC trucks");
    let unique: BTreeSet<BodyHandle> = collider_handles.iter().copied().collect();
    assert_eq!(unique.len(), 86, "each static wall has its own body handle");
    assert_eq!(
        TRACK_CELLS
            .iter()
            .filter(|cell| cell.kind.has_colliders())
            .count(),
        16,
        "every cell kind in the default layout contributes colliders"
    );
}

#[test]
fn ground_plane_spawns_a_60x60_collider_with_its_top_at_y_zero() {
    assert_eq!(track::GROUND_HALF_EXTENTS, Vec3::new(30.0, 0.5, 30.0));
    assert_eq!(track::GROUND_SURFACE_Y, 0.0);

    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    let ground = track::spawn_ground_plane(&mut game);
    assert_eq!(
        game.track.ground,
        Some(ground),
        "the ground body handle is retained on the track state"
    );

    // Scene queries observe freshly spawned colliders after one fixed step.
    game.physics.step(DT);
    let hit = game
        .physics
        .probe_ray(Vec3::new(0.0, 5.0, 0.0), Vec3::NEG_Y, 10.0, game.body)
        .expect("the ground plane is a real collider");
    assert!(
        (hit.point.y - track::GROUND_SURFACE_Y).abs() < 0.01,
        "ground top face sits at y = 0, got {}",
        hit.point.y
    );

    let edge_hit = game
        .physics
        .probe_ray(Vec3::new(29.9, 5.0, 0.0), Vec3::NEG_Y, 10.0, game.body)
        .expect("the ground plane extends to x = 30");
    assert!((edge_hit.point.y - track::GROUND_SURFACE_Y).abs() < 0.01);

    let off_plane = game
        .physics
        .probe_ray(Vec3::new(31.0, 5.0, 0.0), Vec3::NEG_Y, 10.0, game.body);
    assert!(
        off_plane.is_none(),
        "there is no ground beyond the 60x60 plane: {off_plane:?}"
    );
}

#[test]
fn vehicle_hits_a_track_wall_and_does_not_escape() {
    let (mut game, _dir) = headless_game(ControllerStyle::Arcade);
    track::spawn_ground_plane(&mut game);
    let wall_boxes = colliders::spawn_track_colliders(&mut game.physics, TRACK_CELLS.as_slice());
    assert_eq!(wall_boxes.len(), 86, "the full default track is in place");

    // TRACK_CELLS[9] is the Straight cell at grid (-2, 0), orientation 180°: its corridor runs
    // along z between wall boxes centred at x = -7.67625 and x = -14.80125; the inner face of the
    // near wall is at x = -7.67625 + 0.1875 = -7.86375.
    let cell = TRACK_CELLS[9];
    assert_eq!(
        (cell.grid_x, cell.grid_z, cell.kind, cell.orient),
        (-2, 0, TrackCellKind::Straight, TrackOrient::Deg180)
    );
    let center = cell.world_center();
    let inner_face = center.x + (4.75 - 0.25) * GRID_SCALE;
    assert!(
        (inner_face - -7.86375).abs() < 1e-3,
        "inner face x = {inner_face}"
    );
    let far_inner_face = center.x - (4.75 - 0.25) * GRID_SCALE;

    // Heading π/2 turns the drive axis so the sphere rolls toward +X, straight into the wall.
    game.physics
        .set_body_position(game.body, Vec3::new(center.x, 0.5, center.z));
    game.vehicle_state = VehicleState {
        heading: core::f32::consts::FRAC_PI_2,
        ..Default::default()
    };
    game.input.throttle = 1.0;
    game.input.steer = 0.0;

    for _ in 0..600 {
        arcade::drive(&mut game);
        game.physics.step(DT);
    }

    let position = game.physics.body_transform(game.body).translation;
    let state = game.vehicle_state;

    assert!(
        position.x > center.x + 0.5,
        "the sphere drove from the cell centre toward the +X wall, x = {}",
        position.x
    );
    assert!(
        position.x < inner_face - 0.3,
        "the sphere radius 0.5 stops before the wall inner face ({inner_face}): it must not pass or tunnel through the wall, x = {}",
        position.x
    );
    assert!(
        position.x > inner_face - 0.8,
        "the sphere actually reached the wall (resting contact centre ≈ {}), x = {}",
        inner_face - 0.5,
        position.x
    );
    assert!(
        position.x > far_inner_face + 0.3,
        "the sphere stayed inside the corridor on the far side too, x = {}",
        position.x
    );
    assert!(
        (position.y - 0.5).abs() < 0.1,
        "the sphere stayed on the ground plane, y = {}",
        position.y
    );
    assert!(state.grounded, "the vehicle is grounded against the wall");

    let impacts = game.physics.take_impacts();
    let wall_impact = impacts
        .iter()
        .find(|event| event.body == game.body && event.relative_speed > 0.5)
        .unwrap_or_else(|| {
            panic!("the wall contact produced an impact event for the vehicle: {impacts:?}")
        });
    assert!(
        wall_impact.point.x < inner_face + 0.5,
        "the impact point lies at the wall, x = {}",
        wall_impact.point.x
    );
}
