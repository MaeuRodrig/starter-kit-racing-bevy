//! Track layout data only (plan §3.1): cell kinds, orientations and the default 16-cell layout
//! copied from the JS reference (`origin/kit-Racing-js/js/Track.js` `TRACK_CELLS`). No logic
//! beyond the pure placement math the Godot `GridMap` (cell 9.99 m, scale 0.75, y −0.5) applies.

use serde::{Deserialize, Serialize};

use crate::math::Vec3;

/// Raw Godot `GridMap` cell size in metres (JS `CELL_RAW` 9.99).
pub const CELL_RAW: f32 = 9.99;
/// Godot `GridMap` scale and JS `GRID_SCALE` 0.75.
pub const GRID_SCALE: f32 = 0.75;
/// World distance between neighbouring cell centres: `CELL_RAW * GRID_SCALE` = 7.4925 m.
pub const CELL_SIZE: f32 = CELL_RAW * GRID_SCALE;
/// World y where a placed cell origin lands: the track group sits at y −0.5 and each piece at
/// local y 0.5, both scaled by [`GRID_SCALE`] (`0.5 * 0.75 - 0.5` = −0.125).
pub const TRACK_VISUAL_Y: f32 = 0.5 * GRID_SCALE - 0.5;

/// Track cell kind (plan §2: cell types are data; `track-bump` stays optional).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackCellKind {
    /// `track-straight`.
    Straight,
    /// `track-corner`.
    Corner,
    /// `track-bump` (optional; the JS collider builder skips it).
    Bump,
    /// `track-finish` (same colliders as a straight).
    Finish,
}

impl TrackCellKind {
    /// GLB model name (and asset key) of this cell kind.
    pub fn model_name(self) -> &'static str {
        match self {
            Self::Straight => "track-straight",
            Self::Corner => "track-corner",
            Self::Bump => "track-bump",
            Self::Finish => "track-finish",
        }
    }

    /// Whether this kind produces static track colliders (JS skips `track-bump`).
    pub fn has_colliders(self) -> bool {
        !matches!(self, Self::Bump)
    }
}

/// Cell orientation in 90° steps; numeric Godot `GridMap` orientation codes map through
/// [`TrackOrient::from_code`] (JS `ORIENT_DEG = { 0: 0, 10: 180, 16: 90, 22: 270 }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackOrient {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl TrackOrient {
    /// Godot orientation code → orientation, or `None` for a code the source does not use.
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Deg0),
            16 => Some(Self::Deg90),
            10 => Some(Self::Deg180),
            22 => Some(Self::Deg270),
            _ => None,
        }
    }

    /// Orientation in degrees.
    pub fn degrees(self) -> f32 {
        match self {
            Self::Deg0 => 0.0,
            Self::Deg90 => 90.0,
            Self::Deg180 => 180.0,
            Self::Deg270 => 270.0,
        }
    }

    /// Orientation in radians (the yaw applied to the visual piece and its colliders).
    pub fn radians(self) -> f32 {
        self.degrees().to_radians()
    }
}

/// One placed track cell: grid coordinates, kind and orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackCell {
    pub grid_x: i32,
    pub grid_z: i32,
    pub kind: TrackCellKind,
    pub orient: TrackOrient,
}

impl TrackCell {
    /// Const constructor so the default layout can be a const table.
    pub const fn new(grid_x: i32, grid_z: i32, kind: TrackCellKind, orient: TrackOrient) -> Self {
        Self {
            grid_x,
            grid_z,
            kind,
            orient,
        }
    }

    /// World yaw of the cell piece and its colliders.
    pub fn yaw(&self) -> f32 {
        self.orient.radians()
    }

    /// World centre of the cell visual (`(g + 0.5) * CELL_SIZE` on x/z, [`TRACK_VISUAL_Y`] on y).
    pub fn world_center(&self) -> Vec3 {
        Vec3::new(
            (self.grid_x as f32 + 0.5) * CELL_SIZE,
            TRACK_VISUAL_Y,
            (self.grid_z as f32 + 0.5) * CELL_SIZE,
        )
    }
}

/// The default 16-cell layout, verbatim from JS `TRACK_CELLS` (first layout, plan §5 M1).
pub const TRACK_CELLS: [TrackCell; 16] = [
    TrackCell::new(-3, -3, TrackCellKind::Corner, TrackOrient::Deg90),
    TrackCell::new(-2, -3, TrackCellKind::Straight, TrackOrient::Deg270),
    TrackCell::new(-1, -3, TrackCellKind::Straight, TrackOrient::Deg270),
    TrackCell::new(0, -3, TrackCellKind::Corner, TrackOrient::Deg0),
    TrackCell::new(-3, -2, TrackCellKind::Straight, TrackOrient::Deg0),
    TrackCell::new(0, -2, TrackCellKind::Straight, TrackOrient::Deg0),
    TrackCell::new(-3, -1, TrackCellKind::Corner, TrackOrient::Deg180),
    TrackCell::new(-2, -1, TrackCellKind::Corner, TrackOrient::Deg0),
    TrackCell::new(0, -1, TrackCellKind::Straight, TrackOrient::Deg0),
    TrackCell::new(-2, 0, TrackCellKind::Straight, TrackOrient::Deg180),
    TrackCell::new(0, 0, TrackCellKind::Finish, TrackOrient::Deg0),
    TrackCell::new(-2, 1, TrackCellKind::Straight, TrackOrient::Deg180),
    TrackCell::new(0, 1, TrackCellKind::Straight, TrackOrient::Deg0),
    TrackCell::new(-2, 2, TrackCellKind::Corner, TrackOrient::Deg180),
    TrackCell::new(-1, 2, TrackCellKind::Straight, TrackOrient::Deg90),
    TrackCell::new(0, 2, TrackCellKind::Corner, TrackOrient::Deg270),
];

/// The default layout as a slice (spawn drivers take any layout slice).
pub fn default_track() -> &'static [TrackCell] {
    &TRACK_CELLS
}
