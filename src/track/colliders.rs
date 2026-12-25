//! Cell kind → static collider recipe (plan §3.1, §5 M1) and the spawn driver that places the
//! boxes through the physics contract. The numbers and formulas are the JS reference
//! `buildWallColliders` (`origin/kit-Racing-js/js/Physics.js`), which mirrors the Godot GridMap
//! cell mesh library colliders.

use bevy::prelude::*;

use crate::physics;
use crate::track::TrackCollider;
use crate::track::cells::{CELL_RAW, GRID_SCALE, TrackCell, TrackCellKind};

/// Cell half size in raw grid metres (JS `CELL_HALF = CELL_RAW / 2`).
pub const CELL_HALF: f32 = CELL_RAW / 2.0;
/// Wall half thickness in raw grid metres (JS `WALL_HALF_THICK`).
pub const WALL_HALF_THICK: f32 = 0.25;
/// Wall offset from the cell centre line in raw grid metres (JS `WALL_X`).
pub const WALL_X: f32 = 4.75;
/// Wall half height in raw grid metres (JS `WALL_HALF_H`).
pub const WALL_HALF_H: f32 = 1.5;
/// World y of every wall box centre: `(0.5 + WALL_HALF_H) * GRID_SCALE - 0.5` = 1.0.
pub const WALL_Y: f32 = (0.5 + WALL_HALF_H) * GRID_SCALE - 0.5;
/// Wall collision friction (JS `friction: 0.0`).
pub const WALL_FRICTION: f32 = 0.0;
/// Wall restitution (JS `restitution: 0.1`).
pub const WALL_RESTITUTION: f32 = 0.1;

/// Corner arc angular span (JS `ARC_SPAN = -PI / 2`).
const ARC_SPAN: f32 = -core::f32::consts::FRAC_PI_2;
/// Corner arc centre in cell-local raw metres (JS `ARC_CENTER_X/Z = ∓CELL_HALF`).
const ARC_CENTER_X: f32 = -CELL_HALF;
const ARC_CENTER_Z: f32 = CELL_HALF;
/// Outer corner arc radius (JS `OUTER_R = 2 * CELL_HALF - WALL_HALF_THICK`).
pub const OUTER_RADIUS: f32 = 2.0 * CELL_HALF - WALL_HALF_THICK;
/// Outer corner arc segment count (JS `OUTER_SEG`).
pub const OUTER_SEGMENTS: usize = 8;
/// Inner corner arc radius (JS `INNER_R = WALL_HALF_THICK`).
pub const INNER_RADIUS: f32 = WALL_HALF_THICK;
/// Inner corner arc segment count (JS `INNER_SEG`).
pub const INNER_SEGMENTS: usize = 3;

/// Wall box half extents: thickness (x), height (y), straight length (z) = `CELL_HALF * GRID_SCALE`.
pub const STRAIGHT_WALL_HALF_EXTENTS: Vec3 = Vec3::new(
    WALL_HALF_THICK * GRID_SCALE,
    WALL_HALF_H * GRID_SCALE,
    CELL_HALF * GRID_SCALE,
);
/// Outer arc segment half length: `(OUTER_R * (PI / 2) / OUTER_SEG / 2) * GRID_SCALE`.
pub const OUTER_SEGMENT_HALF_LENGTH: f32 =
    (OUTER_RADIUS * core::f32::consts::FRAC_PI_2 / OUTER_SEGMENTS as f32 / 2.0) * GRID_SCALE;
/// Inner arc segment half length: `(INNER_R * (PI / 2) / INNER_SEG / 2) * GRID_SCALE`.
pub const INNER_SEGMENT_HALF_LENGTH: f32 =
    (INNER_RADIUS * core::f32::consts::FRAC_PI_2 / INNER_SEGMENTS as f32 / 2.0) * GRID_SCALE;

/// One static box collider description: plain data, no engine type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StaticBoxSpec {
    pub half_extents: Vec3,
    pub position: Vec3,
    pub rotation: Quat,
    pub friction: f32,
    pub restitution: f32,
}

/// Static collider recipe for one cell, in the order the JS reference emits them: a straight or
/// finish gives two side walls (side −1 then +1), a corner gives the 8 outer then 3 inner arc
/// segments, and a bump gives none (`track-bump` is skipped).
pub fn cell_collider_specs(cell: &TrackCell) -> Vec<StaticBoxSpec> {
    if !cell.kind.has_colliders() {
        return Vec::new();
    }
    let center = cell.world_center();
    let (cx, cz) = (center.x, center.z);
    let rad = cell.yaw();
    let (sr, cr) = rad.sin_cos();

    match cell.kind {
        TrackCellKind::Straight | TrackCellKind::Finish => {
            let rotation = Quat::from_rotation_y(rad);
            [-1.0_f32, 1.0]
                .into_iter()
                .map(|side| {
                    let lx = side * WALL_X;
                    let wx = cx + (lx * cr) * GRID_SCALE;
                    let wz = cz + (-lx * sr) * GRID_SCALE;
                    StaticBoxSpec {
                        half_extents: STRAIGHT_WALL_HALF_EXTENTS,
                        position: Vec3::new(wx, WALL_Y, wz),
                        rotation,
                        friction: WALL_FRICTION,
                        restitution: WALL_RESTITUTION,
                    }
                })
                .collect()
        }
        TrackCellKind::Corner => {
            let wcx = cx + (ARC_CENTER_X * cr + ARC_CENTER_Z * sr) * GRID_SCALE;
            let wcz = cz + (-ARC_CENTER_X * sr + ARC_CENTER_Z * cr) * GRID_SCALE;
            let arc_start = -rad;
            let mut specs = Vec::with_capacity(OUTER_SEGMENTS + INNER_SEGMENTS);
            push_arc(
                &mut specs,
                wcx,
                wcz,
                arc_start,
                OUTER_RADIUS,
                OUTER_SEGMENTS,
                OUTER_SEGMENT_HALF_LENGTH,
            );
            push_arc(
                &mut specs,
                wcx,
                wcz,
                arc_start,
                INNER_RADIUS,
                INNER_SEGMENTS,
                INNER_SEGMENT_HALF_LENGTH,
            );
            specs
        }
        TrackCellKind::Bump => Vec::new(),
    }
}

/// Emits `segments` boxes along a circular arc: `aMid = arcStart + ((i + 0.5) / numSeg) * ARC_SPAN`.
fn push_arc(
    specs: &mut Vec<StaticBoxSpec>,
    wcx: f32,
    wcz: f32,
    arc_start: f32,
    radius: f32,
    segments: usize,
    segment_half_length: f32,
) {
    for index in 0..segments {
        let a_mid = arc_start + ((index as f32 + 0.5) / segments as f32) * ARC_SPAN;
        specs.push(StaticBoxSpec {
            half_extents: Vec3::new(
                WALL_HALF_THICK * GRID_SCALE,
                WALL_HALF_H * GRID_SCALE,
                segment_half_length,
            ),
            position: Vec3::new(
                wcx + radius * a_mid.cos() * GRID_SCALE,
                WALL_Y,
                wcz + radius * a_mid.sin() * GRID_SCALE,
            ),
            rotation: Quat::from_rotation_y(-a_mid),
            friction: WALL_FRICTION,
            restitution: WALL_RESTITUTION,
        });
    }
}

/// Collider specs for a whole layout, in cell order (deterministic).
pub fn track_collider_specs(cells: &[TrackCell]) -> Vec<StaticBoxSpec> {
    cells.iter().flat_map(cell_collider_specs).collect()
}

/// Spawns every static track collider through the physics contract corresponding to each cell
/// kind, marking them with [`TrackCollider`]; returns the entities in recipe order.
pub fn spawn_track_colliders(world: &mut World, cells: &[TrackCell]) -> Vec<Entity> {
    let specs = track_collider_specs(cells);
    let mut entities = Vec::with_capacity(specs.len());
    for spec in specs {
        let entity =
            physics::spawn_static_cuboid(world, spec.half_extents, spec.friction, spec.restitution);
        physics::set_body_position(world, entity, spec.position);
        physics::set_body_rotation(world, entity, spec.rotation);
        world.entity_mut(entity).insert(TrackCollider);
        entities.push(entity);
    }
    entities
}
