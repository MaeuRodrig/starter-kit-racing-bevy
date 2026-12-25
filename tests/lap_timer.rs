//! Lap timer tests for plan milestone M8 (S1, S3, S6).
//!
//! Port of `origin/kit-Racing-js/js/LapTimer.js`: lap progression from visited cells and a finish
//! line crossing, best-lap persistence (`racing.bestLap.<track_id>`, stored as the value text in a
//! caller-provided directory), and the `update_lap_timer` system driven by the vehicle body pose
//! and `VehicleInput`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;

use starter_kit_racing::game::lap_timer::{
    DEFAULT_LAP_TIME, LapTimer, STORAGE_PREFIX, format_lap_time, load_best, save_best, storage_key,
    update_lap_timer,
};
use starter_kit_racing::input::TouchStick;
use starter_kit_racing::track::cells::{
    CELL_SIZE, TRACK_CELLS, TrackCell, TrackCellKind, TrackOrient,
};
use starter_kit_racing::vehicle::{VehicleBody, VehicleInput};

/// Unique temporary directory removed when the test ends (only files this test created).
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "starter_kit_racing_lap_{}_{label}",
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

fn default_timer(dir: &Path) -> LapTimer {
    LapTimer::new(&TRACK_CELLS, "", dir)
}

fn before_line(timer: &LapTimer, lateral: f32, along: f32) -> Vec3 {
    timer.line_center + timer.line_forward * along + timer.line_right * lateral
}

/// Drives the timer through every required cell centre without crossing the finish line (cell
/// centres are `CELL_SIZE` 7.49 apart, above the JS 5-unit teleport guard), then sets the current
/// lap time and crosses the finish line forward on the line.
fn complete_lap_with_time(timer: &mut LapTimer, lap_time: f32, dt: f32) {
    let cells: Vec<(i32, i32)> = timer.required_cells.iter().copied().collect();
    for (gx, gz) in cells {
        let position = Vec3::new(
            (gx as f32 + 0.5) * CELL_SIZE,
            0.5,
            (gz as f32 + 0.5) * CELL_SIZE,
        );
        timer.update(dt, position, true);
    }
    assert_eq!(
        timer.visited_cells.len(),
        timer.required_cells.len(),
        "all required cells were visited before the crossing"
    );
    timer.current_lap_time = lap_time;
    // JS `LapTimer.update` adds dt before the crossing check; zero dt on the crossing updates
    // records the fixture lap time verbatim.
    timer.update(0.0, before_line(timer, 0.0, -1.0), true);
    timer.update(0.0, before_line(timer, 0.0, 1.0), true);
}

#[test]
fn format_lap_time_matches_the_js_format_time() {
    assert_eq!(format_lap_time(None), DEFAULT_LAP_TIME);
    assert_eq!(format_lap_time(None), "0:00.00");
    assert_eq!(format_lap_time(Some(0.0)), "0:00.00");
    assert_eq!(format_lap_time(Some(0.01)), "0:00.01");
    assert_eq!(format_lap_time(Some(5.5)), "0:05.50");
    assert_eq!(format_lap_time(Some(59.5)), "0:59.50");
    assert_eq!(format_lap_time(Some(65.25)), "1:05.25");
    assert_eq!(format_lap_time(Some(125.0)), "2:05.00");
}

#[test]
fn storage_key_uses_the_js_prefix_and_default_track_id() {
    assert_eq!(STORAGE_PREFIX, "racing.bestLap.");
    assert_eq!(storage_key(""), "racing.bestLap.default");
    assert_eq!(storage_key("default"), "racing.bestLap.default");
    assert_eq!(storage_key("my-map"), "racing.bestLap.my-map");
    assert_eq!(
        storage_key("custom"),
        "racing.bestLap.custom",
        "a non-empty track id is appended verbatim"
    );
}

#[test]
fn persistence_round_trips_in_a_temp_dir() {
    let dir = TempDir::new("persistence");
    assert_eq!(
        load_best(dir.path(), ""),
        None,
        "a missing best-lap file loads as no best"
    );

    save_best(dir.path(), "", 65.5).expect("saving the best lap creates and writes the file");
    let file = dir.path().join("racing.bestLap.default");
    assert_eq!(
        fs::read_to_string(&file).expect("the best-lap file exists"),
        "65.5",
        "the file stores the value text like localStorage"
    );
    assert_eq!(load_best(dir.path(), ""), Some(65.5));
    assert_eq!(load_best(dir.path(), "default"), Some(65.5));
    assert_eq!(
        load_best(dir.path(), "other-track"),
        None,
        "each track id gets its own storage key"
    );

    save_best(dir.path(), "other-track", 12.25).expect("a second track id saves separately");
    assert_eq!(load_best(dir.path(), "other-track"), Some(12.25));
    assert_eq!(load_best(dir.path(), ""), Some(65.5));

    fs::write(&file, "not-a-number").expect("write corrupted best-lap text");
    assert_eq!(
        load_best(dir.path(), ""),
        None,
        "unparseable best-lap text loads as no best"
    );
    fs::write(&file, "NaN").expect("write NaN best-lap text");
    assert_eq!(
        load_best(dir.path(), ""),
        None,
        "non-finite best-lap text is rejected (JS Number.isFinite)"
    );
}

#[test]
fn timer_loads_best_lap_from_disk_and_disables_without_a_finish_cell() {
    let dir = TempDir::new("load");
    save_best(dir.path(), "", 10.0).expect("pre-seed a best lap");

    let timer = default_timer(dir.path());
    assert!(timer.enabled, "the default layout has a finish cell");
    assert_eq!(timer.lap, 1, "a fresh timer starts on lap 1");
    assert_eq!(
        timer.best_lap,
        Some(10.0),
        "the best lap loads at construction"
    );
    assert_eq!(timer.last_lap, None);
    assert_eq!(timer.current_lap_time, 0.0);
    assert!(!timer.running, "the timer is not running before any input");
    assert_eq!(
        timer.required_cells.len(),
        15,
        "every non-finish cell of the 16-cell default layout is required"
    );
    assert!(timer.visited_cells.is_empty());
    assert_eq!(
        timer.line_forward,
        Vec3::new(0.0, 0.0, 1.0),
        "the finish cell at (0, 0, 0 degrees) gives a +Z forward line"
    );
    assert_eq!(timer.line_right, Vec3::new(1.0, 0.0, 0.0));
    assert!((timer.line_center.x - 3.74625).abs() < 1e-4);
    assert!((timer.line_center.z - 3.74625).abs() < 1e-4);
    assert_eq!(timer.line_center.y, 0.0, "the line sits at ground level");
    assert_eq!(timer.cell_size, CELL_SIZE);

    let no_finish = [
        TrackCell::new(0, 0, TrackCellKind::Straight, TrackOrient::Deg0),
        TrackCell::new(1, 0, TrackCellKind::Corner, TrackOrient::Deg90),
    ];
    let mut disabled = LapTimer::new(&no_finish, "nofinish", dir.path());
    assert!(
        !disabled.enabled,
        "a layout without a finish cell has no lap timing"
    );
    disabled.update(0.1, Vec3::ZERO, true);
    assert!(!disabled.running, "a disabled timer never runs");
    assert_eq!(disabled.current_lap_time, 0.0);
}

#[test]
fn timer_runs_only_after_input_and_accumulates_lap_time() {
    let dir = TempDir::new("running");
    let mut timer = default_timer(dir.path());
    let position = Vec3::new(-10.0, 0.5, -10.0);

    timer.update(0.1, position, false);
    assert!(!timer.running, "no input means the timer stays idle");
    assert_eq!(timer.current_lap_time, 0.0);

    timer.update(0.1, position, true);
    assert!(timer.running, "input starts the timer");
    assert!((timer.current_lap_time - 0.1).abs() < 1e-6);

    timer.update(0.25, position, false);
    assert!(
        (timer.current_lap_time - 0.35).abs() < 1e-6,
        "once started the timer keeps accumulating without further input"
    );
    assert_eq!(timer.lap, 1);
}

#[test]
fn complete_loop_crossing_increments_lap_sets_best_and_persists() {
    let dir = TempDir::new("complete");
    let mut timer = default_timer(dir.path());
    timer.update(0.0, Vec3::new(-10.0, 0.5, -10.0), true);

    complete_lap_with_time(&mut timer, 12.5, 0.01);

    assert_eq!(timer.lap, 2, "a completed loop increments the lap counter");
    assert_eq!(timer.last_lap, Some(12.5));
    assert_eq!(timer.best_lap, Some(12.5), "the first lap is the best lap");
    assert!(
        timer.current_lap_time < 1e-4,
        "the current lap time resets after completing a lap"
    );
    assert!(
        timer.visited_cells.is_empty(),
        "visited cells clear after the line crossing"
    );
    assert_eq!(
        load_best(dir.path(), ""),
        Some(12.5),
        "the new best lap is persisted to the storage directory"
    );

    // Restart: a fresh timer on the same storage directory loads the persisted best.
    let restarted = default_timer(dir.path());
    assert_eq!(
        restarted.best_lap,
        Some(12.5),
        "the best lap survives a restart"
    );
    assert_eq!(restarted.lap, 1, "the lap counter itself does not persist");
}

#[test]
fn crossing_without_all_required_cells_does_not_complete_a_lap() {
    let dir = TempDir::new("incomplete");
    let mut timer = default_timer(dir.path());
    timer.update(0.0, Vec3::new(-10.0, 0.5, -10.0), true);

    // Visit only one required cell, then cross the line.
    let cell = *timer
        .required_cells
        .iter()
        .next()
        .expect("required cells exist");
    let cell_position = Vec3::new(
        (cell.0 as f32 + 0.5) * CELL_SIZE,
        0.5,
        (cell.1 as f32 + 0.5) * CELL_SIZE,
    );
    timer.update(0.0, cell_position, true);
    timer.update(0.0, before_line(&timer, 0.0, -1.0), true);
    timer.update(0.0, before_line(&timer, 0.0, 1.0), true);

    assert_eq!(timer.lap, 1, "an incomplete loop never increments the lap");
    assert_eq!(timer.last_lap, None);
    assert_eq!(timer.best_lap, None);
    assert!(
        timer.visited_cells.is_empty(),
        "the JS timer clears visited cells on any valid line crossing"
    );
    assert_eq!(load_best(dir.path(), ""), None, "nothing is persisted");
}

#[test]
fn teleport_backward_and_off_line_crossings_are_ignored() {
    let dir = TempDir::new("guards");

    // Teleport forward across the line in one jump >= 5 units: ignored.
    let mut teleport = default_timer(dir.path());
    teleport.update(0.0, before_line(&teleport, 0.0, -3.0), true);
    teleport.visited_cells = teleport.required_cells.clone();
    teleport.update(0.0, before_line(&teleport, 0.0, 3.0), true);
    assert_eq!(
        teleport.lap, 1,
        "a jump of 6 units fails the no-teleport guard"
    );
    assert_eq!(
        teleport.visited_cells.len(),
        15,
        "an invalid crossing does not clear visited cells"
    );

    // Backward crossing: prev >= 0 and current < 0 never triggers completeLap.
    let mut backward = default_timer(dir.path());
    backward.update(0.0, before_line(&backward, 0.0, 1.0), true);
    backward.visited_cells = backward.required_cells.clone();
    backward.update(0.0, before_line(&backward, 0.0, -1.0), true);
    assert_eq!(backward.lap, 1, "a backward crossing is ignored");
    assert_eq!(backward.visited_cells.len(), 15);

    // Off the line: |lateral| > cellSize * 0.5 (3.74625) is ignored.
    let off_line = CELL_SIZE * 0.5 + 0.1;
    let mut sideways = default_timer(dir.path());
    sideways.update(0.0, before_line(&sideways, off_line, -1.0), true);
    sideways.visited_cells = sideways.required_cells.clone();
    sideways.update(0.0, before_line(&sideways, off_line, 1.0), true);
    assert_eq!(sideways.lap, 1, "a crossing off the line band is ignored");
    assert_eq!(sideways.visited_cells.len(), 15);
}

#[test]
fn slower_lap_keeps_best_and_faster_lap_updates_the_persisted_best() {
    let dir = TempDir::new("best");
    save_best(dir.path(), "", 10.0).expect("pre-seed best 10.0");
    let mut timer = default_timer(dir.path());
    timer.update(0.0, Vec3::new(-10.0, 0.5, -10.0), true);

    complete_lap_with_time(&mut timer, 12.0, 0.0);
    assert_eq!(timer.lap, 2);
    assert_eq!(timer.last_lap, Some(12.0), "last lap is always recorded");
    assert_eq!(
        timer.best_lap,
        Some(10.0),
        "a slower lap keeps the old best"
    );
    assert_eq!(load_best(dir.path(), ""), Some(10.0));

    complete_lap_with_time(&mut timer, 6.5, 0.0);
    assert_eq!(timer.lap, 3);
    assert_eq!(timer.last_lap, Some(6.5));
    assert_eq!(timer.best_lap, Some(6.5), "a faster lap becomes the best");
    assert_eq!(
        load_best(dir.path(), ""),
        Some(6.5),
        "the new best is persisted"
    );
}

#[test]
fn update_lap_timer_system_tracks_the_vehicle_body_and_persists() {
    let dir = TempDir::new("system");
    let mut timer = default_timer(dir.path());
    let before = before_line(&timer, 0.0, -1.0);
    let after = before_line(&timer, 0.0, 1.0);
    // Pre-visit every required cell (the pure crossing rules are covered above); the system test
    // pins the body Transform / VehicleInput / Time / LapTimer resource wiring.
    timer.visited_cells = timer.required_cells.clone();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
        1.0 / 60.0,
    )));
    app.insert_resource(VehicleInput {
        throttle: 1.0,
        steer: 0.0,
    });
    app.insert_resource(TouchStick::default());
    app.insert_resource(timer);
    app.add_systems(Update, update_lap_timer);
    app.finish();
    app.update();

    let body = app
        .world_mut()
        .spawn((VehicleBody, Transform::from_translation(before)))
        .id();
    app.update();
    {
        let timer = app.world().resource::<LapTimer>();
        assert!(timer.running, "non-zero VehicleInput starts the timer");
        assert!(
            timer.prev_forward_proj.is_some(),
            "the first system tick records the forward projection"
        );
    }
    app.world_mut()
        .get_mut::<Transform>(body)
        .expect("body transform")
        .translation = after;
    app.update();

    let timer = app.world().resource::<LapTimer>();
    assert_eq!(
        timer.lap, 2,
        "the system completed a lap on the forward crossing"
    );
    assert_eq!(timer.last_lap, timer.best_lap);
    assert!(
        timer.best_lap.is_some_and(|best| best > 0.0),
        "the fixed-step delta accumulated a positive lap time"
    );
    assert!(timer.visited_cells.is_empty());
    assert_eq!(
        load_best(dir.path(), ""),
        timer.best_lap,
        "the system persisted the completed lap best through the resource"
    );
}
