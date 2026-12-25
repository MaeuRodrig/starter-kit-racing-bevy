//! Persistent drift-marks ribbon (JS `DriftMarks.js` parity, plan §3.1): the engine-free
//! segment rules plus the ring-buffer trail system that accumulates ribbon segments on the
//! ground plane into one `Mesh3d` + `StandardMaterial` asset.

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::config::Tuning;
use crate::vehicle::visuals::drift_intensity;
use crate::vehicle::{BodyTilt, VehicleBody, VehicleState, Wheel};

/// Ground surface plane height in the app (plan §4.1: the ground top face sits at y = 0.0);
/// the marks float `Y_OFFSET` above it via [`ground_mark_y`].
const GROUND_SURFACE_Y: f32 = 0.0;

/// One ribbon quad: two triangles (six vertices) with per-vertex alpha.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkSegment {
    pub vertices: [Vec3; 6],
    pub alpha: [f32; 6],
}

/// JS `const emit = vehicle.driftIntensity > 0.5 && Math.abs(vehicle.linearSpeed) > 0.15`.
pub fn should_emit_marks(intensity: f32, speed: f32, tuning: &Tuning) -> bool {
    intensity > tuning.drift_mark_threshold && speed.abs() > tuning.drift_mark_emit_speed_min
}

/// JS per-vertex alpha: `clamp((intensity - INTENSITY_MIN) / (MAX - MIN), 0, 1)`.
pub fn mark_alpha(intensity: f32, tuning: &Tuning) -> f32 {
    let range = tuning.drift_mark_intensity_max - tuning.drift_mark_threshold;
    ((intensity - tuning.drift_mark_threshold) / range).clamp(0.0, 1.0)
}

/// JS `groundY = vehicle.container.position.y + Y_OFFSET`.
pub fn ground_mark_y(ground_y: f32, tuning: &Tuning) -> f32 {
    ground_y + tuning.drift_mark_y_offset
}

/// Ring-buffer advance: `(index + 1) % MAX_SEGMENTS`.
pub fn next_ring_index(index: usize, tuning: &Tuning) -> usize {
    (index + 1) % tuning.drift_mark_max_segments
}

/// Builds the ribbon quad from `prev` to `current`.
///
/// Returns `None` for segments shorter than `MIN_SEGMENT_LENGTH` (JS skips them) and for
/// degenerate zero-length segments. The side vector is JS `(dir.z, 0, -dir.x) * WIDTH`, so the
/// ribbon lies flat at the ground height both endpoints carry.
pub fn ribbon_segment(
    prev: Vec3,
    current: Vec3,
    intensity: f32,
    tuning: &Tuning,
) -> Option<MarkSegment> {
    let delta = current - prev;
    let length = delta.length();
    if length < tuning.drift_mark_min_segment_length || length <= f32::EPSILON {
        return None;
    }
    let dir = delta / length;
    let side = Vec3::new(dir.z, 0.0, -dir.x) * tuning.drift_mark_width;
    let prev_left = prev + side;
    let prev_right = prev - side;
    let current_left = current + side;
    let current_right = current - side;
    let alpha = mark_alpha(intensity, tuning);
    Some(MarkSegment {
        vertices: [
            prev_left,
            prev_right,
            current_right,
            prev_left,
            current_right,
            current_left,
        ],
        alpha: [alpha; 6],
    })
}

/// One rear-wheel trail's persistent state, keyed by its wheel entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailState {
    /// Ground point of the previous frame (`this.prev` in JS `DriftTrail::track`).
    pub prev: Vec3,
    /// Whether the previous frame emitted (`this.active`): a stroke only continues while the
    /// previous frame also emitted, so a fresh drift starts with no connector segment.
    pub active: bool,
}

/// The persistent ribbon state: one ring buffer of segments (`MAX_SEGMENTS`), the next slot to
/// write, per-rear-wheel trail state and the single ribbon mesh/material pair.
#[derive(Resource, Debug)]
pub struct DriftMarks {
    /// Ring buffer of ribbon segments: `Some` slots are live, `None` slots are unused.
    pub segments: Vec<Option<MarkSegment>>,
    /// Next ring slot to write (`(index + 1) % MAX_SEGMENTS` after each written segment).
    pub ring_index: usize,
    /// Per-rear-wheel trail state (one entry per rear wheel entity, sorted deterministically).
    pub trails: BTreeMap<Entity, TrailState>,
    /// The single ribbon mesh asset rebuilt from `segments`.
    pub mesh: Handle<Mesh>,
    /// The shared ribbon material asset (`0x111111`, opacity 0.5, blended, double-sided).
    pub material: Handle<StandardMaterial>,
    /// The ribbon entity carrying `Mesh3d` + `MeshMaterial3d<StandardMaterial>`.
    pub entity: Entity,
    /// Set when a segment was written; the system then rebuilds the mesh asset from the ring.
    pub dirty: bool,
}

impl DriftMarks {
    /// Number of live segments currently stored in the ring buffer.
    pub fn segment_count(&self) -> usize {
        self.segments.iter().flatten().count()
    }
}

/// Material for the ribbon: JS `MeshBasicMaterial` (`color 0x111111`, `opacity 0.5`,
/// `transparent: true`, `side: DoubleSide`) equivalent.
///
/// Per-vertex alpha comes from `Mesh::ATTRIBUTE_COLOR`: `StandardMaterial` multiplies the vertex
/// color into `base_color` (`pbr_fragment.wesl`), so vertex RGB stays 1 and only alpha carries
/// the JS per-segment `clamp((intensity - 0.5) / 1.5, 0, 1)`. `AlphaMode::Blend` makes Bevy's
/// mesh pipeline disable depth writes (`depth_write_enabled = false` in the alpha-blend pass),
/// matching JS `depthWrite: false`; `StandardMaterial` has no explicit depth-write field.
/// `unlit` matches JS `MeshBasicMaterial`, and `cull_mode: None` + `double_sided` match
/// `DoubleSide`.
fn drift_mark_material(tuning: &Tuning) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(
            tuning.drift_mark_color.x,
            tuning.drift_mark_color.y,
            tuning.drift_mark_color.z,
            tuning.drift_mark_opacity,
        ),
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        double_sided: true,
        unlit: true,
        ..default()
    }
}

/// Spawns the ribbon entity with its mesh and material assets and inserts [`DriftMarks`].
/// The mesh starts empty (no segments written yet) with the three vertex attributes the rebuild
/// writes every frame a segment changes.
pub fn spawn_drift_marks(world: &mut World) {
    let tuning = *world.resource::<Tuning>();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, Vec::<[f32; 4]>::new());
    let mesh_handle = world.resource_mut::<Assets<Mesh>>().add(mesh);
    let material_handle = world
        .resource_mut::<Assets<StandardMaterial>>()
        .add(drift_mark_material(&tuning));
    let entity = world
        .spawn((
            Mesh3d(mesh_handle.clone()),
            MeshMaterial3d(material_handle.clone()),
            Transform::default(),
        ))
        .id();
    world.insert_resource(DriftMarks {
        segments: vec![None; tuning.drift_mark_max_segments],
        ring_index: 0,
        trails: BTreeMap::new(),
        mesh: mesh_handle,
        material: material_handle,
        entity,
        dirty: false,
    });
}

/// Rebuilds the ribbon mesh asset from the live ring-buffer slots: six vertices per segment,
/// per-vertex color `[1, 1, 1, alpha]` and an upward normal for the flat ground ribbon.
fn rebuild_ribbon_mesh(mesh: &mut Mesh, segments: &[Option<MarkSegment>]) {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut normals: Vec<[f32; 3]> = Vec::new();
    let mut colors: Vec<[f32; 4]> = Vec::new();
    for segment in segments.iter().flatten() {
        for (vertex, alpha) in segment.vertices.iter().zip(segment.alpha.iter()) {
            positions.push([vertex.x, vertex.y, vertex.z]);
            normals.push([0.0, 1.0, 0.0]);
            colors.push([1.0, 1.0, 1.0, *alpha]);
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
}

/// Tracks every rear wheel's trail and writes ribbon segments into the ring buffer while
/// `should_emit_marks` holds (`drift_intensity > 0.5 && |speed| > 0.15`, JS `DriftMarks.js:269`).
///
/// Mirrors JS `DriftTrail::track`: a segment is only written when the trail was already active,
/// so the first emitting frame records the stroke origin and stopping emission resets `active`
/// (no connector across a gap). `prev` is updated every frame; short segments are skipped by
/// [`ribbon_segment`] without breaking the stroke. Reading `VehicleState` on the body and
/// `BodyTilt` on the GLB body child follows the same split as the smoke system; rear wheels are
/// the `Wheel { front: false }` entities (one trail per rear wheel, no variant check).
pub fn update_drift_marks(
    tuning: Res<Tuning>,
    mut marks: ResMut<DriftMarks>,
    mut meshes: ResMut<Assets<Mesh>>,
    bodies: Query<&VehicleState, With<VehicleBody>>,
    tilts: Query<&BodyTilt>,
    wheels: Query<(Entity, &Wheel, &GlobalTransform)>,
) {
    let Ok(state) = bodies.single() else {
        return;
    };
    let lean = tilts.iter().next().map(|tilt| tilt.lean).unwrap_or(0.0);
    let intensity = drift_intensity(state, lean, &tuning);
    let emit = should_emit_marks(intensity, state.speed, &tuning);
    let ground_y = ground_mark_y(GROUND_SURFACE_Y, &tuning);

    let mut rear_wheels: Vec<(Entity, Vec3)> = wheels
        .iter()
        .filter(|(_, wheel, _)| !wheel.front)
        .map(|(entity, _, world)| (entity, world.translation()))
        .collect();
    rear_wheels.sort_unstable_by_key(|(entity, _)| *entity);

    let marks = &mut *marks;
    for (entity, wheel_world) in rear_wheels {
        let current = Vec3::new(wheel_world.x, ground_y, wheel_world.z);
        let trail = marks.trails.entry(entity).or_insert(TrailState {
            prev: current,
            active: false,
        });
        if emit
            && trail.active
            && let Some(segment) = ribbon_segment(trail.prev, current, intensity, &tuning)
        {
            let slot = marks.ring_index;
            marks.segments[slot] = Some(segment);
            marks.ring_index = next_ring_index(slot, &tuning);
            marks.dirty = true;
        }
        trail.prev = current;
        trail.active = emit;
    }

    if marks.dirty {
        if let Some(mut mesh) = meshes.get_mut(&marks.mesh) {
            rebuild_ribbon_mesh(&mut mesh, &marks.segments);
        }
        marks.dirty = false;
    }
}
