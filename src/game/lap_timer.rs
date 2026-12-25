//! Lap/best timing with JS parity (`origin/kit-Racing-js/js/LapTimer.js`, plan M8 S6).
//!
//! The JS timer reads/writes `localStorage`; the Bevy port stores the value text in a file named
//! after the same storage key inside a caller-provided directory. No DOM HUD exists in the port
//! (bevy_ui text is outside the enabled feature set).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bevy::prelude::*;

use crate::input::TouchStick;
use crate::track::cells::{CELL_SIZE, TrackCell, TrackCellKind};
use crate::vehicle::{VehicleBody, VehicleInput};

/// Formatting fallback for `formatTime(null)` / no best lap.
pub const DEFAULT_LAP_TIME: &str = "0:00.00";
/// JS `STORAGE_PREFIX`: localStorage key prefix for the persisted best lap.
pub const STORAGE_PREFIX: &str = "racing.bestLap.";
/// JS `hasInput` threshold on `|steer|` and `|throttle|` (`main.js:282`).
const INPUT_THRESHOLD: f32 = 0.05;
/// JS no-teleport guard on the forward projection delta between two updates.
const TELEPORT_LIMIT: f32 = 5.0;

/// Formats a lap time exactly like JS `formatTime`: `m:ss.cc`, or `0:00.00` for `None`.
pub fn format_lap_time(time: Option<f32>) -> String {
    let Some(time) = time else {
        return DEFAULT_LAP_TIME.to_string();
    };
    let minutes = (time / 60.0).floor();
    let seconds = time - minutes * 60.0;
    format!("{minutes}:{seconds:05.2}")
}

/// JS `storageKey`: `racing.bestLap.<trackId>`, with an empty track id mapping to `default`.
pub fn storage_key(track_id: &str) -> String {
    let id = if track_id.is_empty() {
        "default"
    } else {
        track_id
    };
    format!("{STORAGE_PREFIX}{id}")
}

/// Loads the persisted best lap from `<dir>/<storage_key>`; a missing, unparseable or non-finite
/// value yields `None` (JS `loadBest` + `Number.isFinite`).
pub fn load_best(dir: &Path, track_id: &str) -> Option<f32> {
    let text = fs::read_to_string(dir.join(storage_key(track_id))).ok()?;
    let value = text.trim().parse::<f32>().ok()?;
    value.is_finite().then_some(value)
}

/// Persists the best lap as its value text (`value.to_string()`) in `<dir>/<storage_key>`,
/// mirroring JS `localStorage.setItem(key, String(value))`.
pub fn save_best(dir: &Path, track_id: &str, value: f32) -> io::Result<()> {
    write_best(dir, &storage_key(track_id), value)
}

/// Writes `value` to `<dir>/<key>`, the file equivalent of JS `localStorage.setItem`.
fn write_best(dir: &Path, key: &str, value: f32) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join(key), value.to_string())
}

/// Default per-user data directory for lap persistence: `$XDG_DATA_HOME`, else
/// `$HOME/.local/share`, else the system temp directory, joined with `starter_kit_racing`.
pub fn default_storage_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("starter_kit_racing")
}

/// JS `hasInput` rule (`main.js:282`): touch active or either input axis beyond 0.05.
pub fn has_input(input: &VehicleInput, touch_active: bool) -> bool {
    touch_active || input.steer.abs() > INPUT_THRESHOLD || input.throttle.abs() > INPUT_THRESHOLD
}

/// Lap/best timing resource, a port of JS `LapTimer`.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct LapTimer {
    /// Storage key (`racing.bestLap.<trackId>`).
    pub storage_key: String,
    /// Directory the best-lap file is read from and written to.
    pub storage_dir: PathBuf,
    /// Current lap number, starting at 1.
    pub lap: u32,
    /// Persisted best lap time, if any.
    pub best_lap: Option<f32>,
    /// Last completed lap time, if any.
    pub last_lap: Option<f32>,
    /// Running current-lap time in seconds.
    pub current_lap_time: f32,
    /// Whether the timer has started accumulating (first input after construction).
    pub running: bool,
    /// Finish line centre at ground level.
    pub line_center: Vec3,
    /// Finish line forward direction in the track plane.
    pub line_forward: Vec3,
    /// Finish line right direction in the track plane.
    pub line_right: Vec3,
    /// Forward projection of the previous update, `None` before the first update.
    pub prev_forward_proj: Option<f32>,
    /// World distance between neighbouring cell centres.
    pub cell_size: f32,
    /// Grid cells (`grid_x`, `grid_z`) that must be visited before a lap counts.
    pub required_cells: BTreeSet<(i32, i32)>,
    /// Grid cells visited during the current lap.
    pub visited_cells: BTreeSet<(i32, i32)>,
    /// Whether the layout contains a finish cell (only then does the timer run).
    pub enabled: bool,
}

impl LapTimer {
    /// Builds the timer for `cells` (the JS `cells || TRACK_CELLS` is the caller's slice) and
    /// `track_id`, loading any persisted best lap from `storage_dir`.
    pub fn new(cells: &[TrackCell], track_id: &str, storage_dir: impl Into<PathBuf>) -> Self {
        let storage_dir = storage_dir.into();
        let storage_key = storage_key(track_id);
        let mut timer = Self {
            best_lap: load_best(&storage_dir, track_id),
            storage_key,
            storage_dir,
            lap: 1,
            last_lap: None,
            current_lap_time: 0.0,
            running: false,
            line_center: Vec3::ZERO,
            line_forward: Vec3::new(0.0, 0.0, 1.0),
            line_right: Vec3::new(1.0, 0.0, 0.0),
            prev_forward_proj: None,
            cell_size: CELL_SIZE,
            required_cells: BTreeSet::new(),
            visited_cells: BTreeSet::new(),
            enabled: false,
        };

        timer.enabled = cells.iter().any(|cell| cell.kind == TrackCellKind::Finish);
        if timer.enabled {
            let spawn = cells
                .iter()
                .find(|cell| cell.kind == TrackCellKind::Finish)
                .unwrap_or(&cells[0]);
            let angle = spawn.orient.radians();
            timer.line_center = Vec3::new(
                (spawn.grid_x as f32 + 0.5) * CELL_SIZE,
                0.0,
                (spawn.grid_z as f32 + 0.5) * CELL_SIZE,
            );
            timer.line_forward = Vec3::new(angle.sin(), 0.0, angle.cos());
            timer.line_right = Vec3::new(timer.line_forward.z, 0.0, -timer.line_forward.x);
            for cell in cells {
                if cell.kind != TrackCellKind::Finish {
                    timer.required_cells.insert((cell.grid_x, cell.grid_z));
                }
            }
        }
        timer
    }

    /// Advances the timer by `dt` at `position`; mirrors JS `LapTimer.update`.
    pub fn update(&mut self, dt: f32, position: Vec3, has_input: bool) {
        if !self.enabled {
            return;
        }
        if !self.running && !has_input {
            return;
        }
        self.running = true;
        self.current_lap_time += dt;

        let gx = (position.x / self.cell_size).floor() as i32;
        let gz = (position.z / self.cell_size).floor() as i32;
        if self.required_cells.contains(&(gx, gz)) {
            self.visited_cells.insert((gx, gz));
        }

        let offset = position - self.line_center;
        let forward_proj = offset.dot(self.line_forward);
        let lateral_proj = offset.dot(self.line_right).abs();
        if let Some(prev) = self.prev_forward_proj {
            let on_line = lateral_proj <= self.cell_size * 0.5;
            let no_teleport = (forward_proj - prev).abs() < TELEPORT_LIMIT;
            let crossed_forward = prev < 0.0 && forward_proj >= 0.0;
            if on_line && no_teleport && crossed_forward {
                if self.visited_cells.len() == self.required_cells.len() {
                    self.complete_lap();
                }
                self.visited_cells.clear();
            }
        }
        self.prev_forward_proj = Some(forward_proj);
    }

    /// Completes the current lap: records the last lap, updates/persists a new best, increments
    /// the lap number and resets the current lap time. Save errors are swallowed (JS `saveBest`).
    pub fn complete_lap(&mut self) {
        let value = self.current_lap_time;
        let is_best = self.best_lap.is_none_or(|best| value < best);
        self.last_lap = Some(value);
        if is_best {
            self.best_lap = Some(value);
            let _ = write_best(&self.storage_dir, &self.storage_key, value);
        }
        self.lap += 1;
        self.current_lap_time = 0.0;
    }
}

/// Bevy system: drives the `LapTimer` resource from the first `VehicleBody` transform, `Time`
/// delta, the current `VehicleInput` and the touch stick (JS `main.js:282` includes
/// `touchActive` in `hasInput`).
pub fn update_lap_timer(
    time: Res<Time>,
    input: Res<VehicleInput>,
    touch: Res<TouchStick>,
    body: Query<&Transform, With<VehicleBody>>,
    mut lap_timer: ResMut<LapTimer>,
) {
    let Some(transform) = body.iter().next() else {
        return;
    };
    let active = has_input(&input, touch.active());
    lap_timer.update(time.delta_secs(), transform.translation, active);
}
