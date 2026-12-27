//! Persistent drift-marks ribbon (JS `DriftMarks.js` parity, plan §3.4 R6): the engine-free
//! segment rules, the ring-buffer trail state and the ribbon mesh data rebuilt from the ring.

use std::collections::BTreeMap;

use crate::config::Tuning;
use crate::gfx::mesh::MeshData;
use crate::math::Vec3;
use crate::vehicle::VehicleState;
use crate::vehicle::visuals::drift_intensity;

/// Ground surface plane height in the app (the ground top face sits at y = 0.0); the marks float
/// `Y_OFFSET` above it via [`ground_mark_y`].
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

/// One rear-wheel trail's persistent state, keyed by its wheel node name.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailState {
    /// Ground point of the previous frame (`this.prev` in JS `DriftTrail::track`).
    pub prev: Vec3,
    /// Whether the previous frame emitted (`this.active`): a stroke only continues while the
    /// previous frame also emitted, so a fresh drift starts with no connector segment.
    pub active: bool,
}

/// The persistent ribbon state: one ring buffer of segments (`MAX_SEGMENTS`), the next slot to
/// write, per-rear-wheel trail state and the dirty flag for the ribbon mesh rebuild.
#[derive(Debug)]
pub struct DriftMarks {
    /// Ring buffer of ribbon segments: `Some` slots are live, `None` slots are unused.
    pub segments: Vec<Option<MarkSegment>>,
    /// Next ring slot to write (`(index + 1) % MAX_SEGMENTS` after each written segment).
    pub ring_index: usize,
    /// Per-rear-wheel trail state keyed by wheel node name.
    pub trails: BTreeMap<String, TrailState>,
    /// Set when a segment was written; the renderer rebuilds the mesh from the ring.
    pub dirty: bool,
}

impl DriftMarks {
    /// Number of live segments currently stored in the ring buffer.
    pub fn segment_count(&self) -> usize {
        self.segments.iter().flatten().count()
    }

    /// Returns and clears the dirty flag set when a segment was written.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::replace(&mut self.dirty, false)
    }

    /// Rebuilds the ribbon mesh data from the live ring-buffer slots: six vertices per segment,
    /// per-vertex color `[1, 1, 1, alpha]` and an upward normal for the flat ground ribbon.
    pub fn mesh_data(&self) -> MeshData {
        let count = self.segment_count() * 6;
        let mut mesh = MeshData {
            name: Some("drift-marks".to_owned()),
            positions: Vec::with_capacity(count),
            uvs: vec![[0.0, 0.0]; count],
            normals: Vec::with_capacity(count),
            colors: Vec::with_capacity(count),
            indices: Vec::with_capacity(count),
        };
        for segment in self.segments.iter().flatten() {
            let base = mesh.positions.len() as u32;
            for (vertex, alpha) in segment.vertices.iter().zip(segment.alpha.iter()) {
                mesh.positions.push(vertex.to_array());
                mesh.normals.push([0.0, 1.0, 0.0]);
                mesh.colors.push([1.0, 1.0, 1.0, *alpha]);
            }
            mesh.indices
                .extend([base, base + 1, base + 2, base + 3, base + 4, base + 5]);
        }
        mesh
    }
}

/// Spawns the ribbon state with its ring buffer sized from `Tuning::drift_mark_max_segments` and
/// no segments written yet.
pub fn spawn_drift_marks(tuning: &Tuning) -> DriftMarks {
    DriftMarks {
        segments: vec![None; tuning.drift_mark_max_segments],
        ring_index: 0,
        trails: BTreeMap::new(),
        dirty: false,
    }
}

/// Tracks every rear wheel's trail and writes ribbon segments into the ring buffer while
/// `should_emit_marks` holds (`drift_intensity > 0.5 && |speed| > 0.15`).
///
/// Mirrors JS `DriftTrail::track`: a segment is only written when the trail was already active,
/// so the first emitting frame records the stroke origin and stopping emission resets `active`
/// (no connector across a gap). `prev` is updated every frame; short segments are skipped by
/// [`ribbon_segment`] without breaking the stroke.
pub fn update(
    marks: &mut DriftMarks,
    state: &VehicleState,
    lean: f32,
    rear_wheels: &[(String, Vec3)],
    tuning: &Tuning,
) {
    let intensity = drift_intensity(state, lean, tuning);
    let emit = should_emit_marks(intensity, state.speed, tuning);
    let ground_y = ground_mark_y(GROUND_SURFACE_Y, tuning);
    let mut ordered: Vec<(String, Vec3)> = rear_wheels.to_vec();
    ordered.sort_by(|a, b| a.0.cmp(&b.0));

    let DriftMarks {
        segments,
        ring_index,
        trails,
        dirty,
    } = marks;
    for (name, wheel_world) in ordered {
        let current = Vec3::new(wheel_world.x, ground_y, wheel_world.z);
        let trail = trails.entry(name).or_insert(TrailState {
            prev: current,
            active: false,
        });
        if emit
            && trail.active
            && let Some(segment) = ribbon_segment(trail.prev, current, intensity, tuning)
        {
            let slot = *ring_index;
            segments[slot] = Some(segment);
            *ring_index = next_ring_index(slot, tuning);
            *dirty = true;
        }
        trail.prev = current;
        trail.active = emit;
    }
}
