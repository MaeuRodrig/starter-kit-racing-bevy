//! Track module (plan §3.1, §4 R3): cell layout data, static collider recipe, decorations/NPC
//! trucks and the grid spawn driver.

use crate::config::Tuning;
use crate::game::Game;
use crate::gfx::assets::ModelLibrary;
use crate::math::{Quat, Transform, Vec3};
use crate::physics::{BodyHandle, PhysicsWorld};

pub mod cells;
pub mod codec;
pub mod colliders;
pub mod decor;

pub use cells::{TrackCell, TrackCellKind, TrackOrient};
pub use colliders::{StaticBoxSpec, cell_collider_specs, spawn_track_colliders};

/// Vehicle body spawn centre: Godot `main.tscn` places the `vehicle.tscn` instance at
/// `(3.5, 0, 5)` and its sphere sits at local `(0, 0.5, 0)`, so the body centre is `(3.5, 0.5, 5)`
/// (JS `Physics.js` fallback spawn `[3.5, 0.5, 5]`).
pub const VEHICLE_SPAWN: Vec3 = Vec3::new(3.5, 0.5, 5.0);

/// 60×60 ground plane half extents (box 60 x 1 x 60, top face at [`GROUND_SURFACE_Y`]).
pub const GROUND_HALF_EXTENTS: Vec3 = Vec3::new(30.0, 0.5, 30.0);
/// World y of the ground top face.
pub const GROUND_SURFACE_Y: f32 = 0.0;

/// One renderable static model placement: parsed model name and model-root transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticVisual {
    pub model: &'static str,
    pub transform: Transform,
}

/// Track state owned by `Game`: layout cells, placed cell visuals, collider body handles and the
/// ground plane body handle.
#[derive(Debug, Clone, Default)]
pub struct Track {
    pub cells: Vec<TrackCell>,
    pub visuals: Vec<StaticVisual>,
    pub colliders: Vec<BodyHandle>,
    pub ground: Option<BodyHandle>,
}

impl Track {
    /// Creates track state for a cell layout with no visuals/colliders spawned yet.
    pub fn new(cells: &[TrackCell]) -> Self {
        Self {
            cells: cells.to_vec(),
            ..Self::default()
        }
    }
}

/// Values the track spawn driver placed.
#[derive(Debug, Clone)]
pub struct TrackSpawn {
    /// Cell visual placements, one per cell.
    pub visuals: Vec<StaticVisual>,
    /// Static wall body handles, one per collider recipe entry.
    pub colliders: Vec<BodyHandle>,
    /// Static NPC truck placements.
    pub npcs: Vec<StaticVisual>,
}

/// Transform of a placed cell visual: GridMap placement centre, cell yaw and the uniform
/// `GRID_SCALE` scale (JS places the piece at `(g + 0.5) * CELL_RAW` inside a group scaled 0.75
/// and offset y −0.5).
pub fn cell_visual_transform(cell: &TrackCell) -> Transform {
    Transform {
        translation: cell.world_center(),
        rotation: Quat::from_rotation_y(cell.yaw()),
        scale: Vec3::splat(cells::GRID_SCALE),
    }
}

/// Builds one visual placement per track cell, skipping a cell whose model is missing from
/// `models`; returns the placements in layout order.
pub fn spawn_track_visuals(models: &ModelLibrary, cells: &[TrackCell]) -> Vec<StaticVisual> {
    let mut visuals = Vec::with_capacity(cells.len());
    for cell in cells {
        let model = cell.kind.model_name();
        if !models.contains(model) {
            continue;
        }
        visuals.push(StaticVisual {
            model,
            transform: cell_visual_transform(cell),
        });
    }
    visuals
}

/// Spawns the default track: cell visuals, static colliders from cell kinds and the 3 static NPC
/// trucks.
pub fn spawn_track(
    physics: &mut PhysicsWorld,
    cells: &[TrackCell],
    models: &ModelLibrary,
) -> TrackSpawn {
    let visuals = spawn_track_visuals(models, cells);
    let colliders = spawn_track_colliders(physics, cells);
    let npcs = decor::spawn_npc_trucks(models);
    TrackSpawn {
        visuals,
        colliders,
        npcs,
    }
}

/// Spawns the 60×60 ground box collider with its top face at [`GROUND_SURFACE_Y`] and returns its
/// body handle.
pub fn spawn_ground_collider(physics: &mut PhysicsWorld, tuning: &Tuning) -> BodyHandle {
    let ground = physics.spawn_static_cuboid(
        GROUND_HALF_EXTENTS,
        tuning.ground_friction,
        tuning.ground_restitution,
    );
    physics.set_body_position(
        ground,
        Vec3::new(0.0, GROUND_SURFACE_Y - GROUND_HALF_EXTENTS.y, 0.0),
    );
    ground
}

/// Spawns the ground plane collider into `game` and records its handle on the track state.
pub fn spawn_ground_plane(game: &mut Game) -> BodyHandle {
    let tuning = game.tuning;
    let ground = spawn_ground_collider(&mut game.physics, &tuning);
    game.track.ground = Some(ground);
    ground
}

/// Spawns the default track cells, colliders and NPC trucks into `game` and records the placed
/// visuals/handles on the owned game state.
pub fn setup_track(game: &mut Game, models: &ModelLibrary) -> TrackSpawn {
    let cells = game.track.cells.clone();
    let spawn = spawn_track(&mut game.physics, &cells, models);
    game.track.visuals = spawn.visuals.clone();
    game.track.colliders = spawn.colliders.clone();
    game.npc_trucks = spawn.npcs.clone();
    spawn
}
