//! Track module (plan §3.1): cell layout data, static collider recipe, decorations/NPC trucks and
//! the grid spawn driver.

use bevy::prelude::*;

use crate::scene_assets::AssetHandles;

pub mod cells;
pub mod codec;
pub mod colliders;
pub mod decor;

pub use cells::{TrackCell, TrackCellKind, TrackOrient};
pub use colliders::{StaticBoxSpec, cell_collider_specs, spawn_track_colliders};

/// Marker for every static track collider box spawned from a cell kind (plan §3.3).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct TrackCollider;

/// Marker for a placed track cell visual (a GLB scene root).
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct TrackCellVisual;

/// Vehicle body spawn centre: Godot `main.tscn` places the `vehicle.tscn` instance at
/// `(3.5, 0, 5)` and its sphere sits at local `(0, 0.5, 0)`, so the body centre is `(3.5, 0.5, 5)`
/// (JS `Physics.js` fallback spawn `[3.5, 0.5, 5]`).
pub const VEHICLE_SPAWN: Vec3 = Vec3::new(3.5, 0.5, 5.0);

/// Entities the track spawn driver placed.
#[derive(Debug, Clone, Default)]
pub struct TrackSpawn {
    /// Cell visual scene roots, one per cell.
    pub visuals: Vec<Entity>,
    /// Static wall boxes, one per collider recipe entry.
    pub colliders: Vec<Entity>,
    /// Static NPC trucks.
    pub npcs: Vec<Entity>,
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

/// Spawns one GLB scene root per track cell, skipping a cell whose model handle is missing from
/// `handles`; returns the spawned entities in layout order.
pub fn spawn_track_visuals(
    world: &mut World,
    handles: &AssetHandles,
    cells: &[TrackCell],
) -> Vec<Entity> {
    let mut entities = Vec::with_capacity(cells.len());
    for cell in cells {
        let Some(scene) = handles.model(cell.kind.model_name()) else {
            continue;
        };
        entities.push(
            world
                .spawn((
                    WorldAssetRoot(scene.clone()),
                    cell_visual_transform(cell),
                    TrackCellVisual,
                ))
                .id(),
        );
    }
    entities
}

/// Spawns the default track: cell visuals, static colliders from cell kind and the 3 static NPC
/// trucks.
pub fn spawn_track(world: &mut World, handles: &AssetHandles) -> TrackSpawn {
    let cells = cells::default_track();
    let visuals = spawn_track_visuals(world, handles, cells);
    let colliders = spawn_track_colliders(world, cells);
    let npcs = decor::spawn_npc_trucks(world, handles);
    TrackSpawn {
        visuals,
        colliders,
        npcs,
    }
}
