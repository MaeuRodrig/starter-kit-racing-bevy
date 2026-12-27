//! Pooled smoke quads (JS `Particles.js` parity, plan §3.4 R6): the engine-free particle curves,
//! emission sampling, the ring-buffer pool state and the billboard quad mesh builder.

use crate::config::Tuning;
use crate::effects::FxRng;
use crate::gfx::mesh::MeshData;
use crate::math::{Quat, Transform, Vec3, Vec4};
use crate::vehicle::VehicleState;
use crate::vehicle::visuals::{drift_intensity, should_emit_smoke};

/// One emitted particle's sampled jitter, velocity and initial size (JS `emitAt`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmokeEmitSample {
    pub position_jitter: Vec3,
    pub velocity: Vec3,
    pub initial_size: f32,
}

/// JS `t = 1 - p.life * INV_MAX_LIFE`: normalized age of a particle while it is alive.
pub fn smoke_t(life: f32, tuning: &Tuning) -> f32 {
    1.0 - (life / tuning.smoke_max_life)
}

/// JS `this.opacities[i] = (1 - t) * 0.25`.
pub fn smoke_opacity(t: f32, tuning: &Tuning) -> f32 {
    (1.0 - t) * tuning.smoke_opacity_max
}

/// JS `this.sizes[i] = p.initialSize * (0.5 + t * 2.5)`.
pub fn smoke_size(initial_size: f32, t: f32, tuning: &Tuning) -> f32 {
    initial_size * (tuning.smoke_size_start + t * tuning.smoke_size_growth)
}

/// JS `const damping = 1 - dt`: per-step velocity multiplier.
pub fn smoke_damping(dt: f32, tuning: &Tuning) -> f32 {
    (1.0 - dt * tuning.smoke_damping_rate).max(0.0)
}

/// JS `emitAt`: jitter around the wheel contact point, upward-biased velocity, random initial
/// size. Draw order matches the JS source so a seeded run is reproducible (L1).
pub fn smoke_emit_sample(rng: &mut FxRng, tuning: &Tuning) -> SmokeEmitSample {
    let jitter = tuning.smoke_emit_jitter;
    let position_jitter = Vec3::new(
        rng.next_range(jitter),
        rng.next_unit() * jitter,
        rng.next_range(jitter),
    );
    let initial_size = tuning.smoke_base_size * (0.5 + rng.next_unit() * 0.5);
    let spread = tuning.smoke_velocity_xz_spread;
    let velocity = Vec3::new(
        rng.next_range(spread),
        tuning.smoke_velocity_y_min + rng.next_unit() * tuning.smoke_velocity_y_range,
        rng.next_range(spread),
    );
    SmokeEmitSample {
        position_jitter,
        velocity,
        initial_size,
    }
}

/// Per-slot particle state; the default value is a dead slot (`life == 0`, no velocity, no size).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SmokeParticle {
    pub life: f32,
    pub initial_size: f32,
    pub velocity: Vec3,
}

/// One pooled smoke slot: particle state, world transform and the unlit material color (RGB from
/// `Tuning::smoke_color`, alpha from the opacity curve).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmokeSlot {
    pub particle: SmokeParticle,
    pub transform: Transform,
    pub material_color: Vec4,
}

impl Default for SmokeSlot {
    fn default() -> Self {
        Self {
            particle: SmokeParticle::default(),
            transform: Transform::from_scale(Vec3::ZERO),
            material_color: Vec4::ZERO,
        }
    }
}

/// The pooled smoke sprites and their ring-buffer emission state.
#[derive(Debug)]
pub struct SmokePool {
    pub slots: Vec<SmokeSlot>,
    pub next: usize,
    pub rng: FxRng,
}

/// Color helper: `Tuning::smoke_color` with the given alpha.
pub fn smoke_color(tuning: &Tuning, alpha: f32) -> Vec4 {
    Vec4::new(
        tuning.smoke_color.x,
        tuning.smoke_color.y,
        tuning.smoke_color.z,
        alpha,
    )
}

/// Spawns `Tuning::smoke_pool_size` pooled smoke slots (`Particles.js`). Every slot starts dead
/// and invisible: zero scale and an alpha-0 unlit color.
pub fn spawn_smoke_pool(tuning: &Tuning) -> SmokePool {
    let dead_color = smoke_color(tuning, 0.0);
    let slots = (0..tuning.smoke_pool_size)
        .map(|_| SmokeSlot {
            particle: SmokeParticle::default(),
            transform: Transform::from_scale(Vec3::ZERO),
            material_color: dead_color,
        })
        .collect();
    SmokePool {
        slots,
        next: 0,
        rng: FxRng::new(tuning.smoke_seed),
    }
}

/// Smoothed drift smoke: emits `smoke_particles_per_emit` sprites per rear wheel while
/// `should_emit_smoke` holds (threshold 0.25), then integrates every alive slot with the
/// `Particles.js` lifetime, damping, opacity and size curves. Emission runs before integration,
/// matching `Particles.js:update`.
pub fn update(
    pool: &mut SmokePool,
    state: &VehicleState,
    lean: f32,
    rear_wheels: &[Vec3],
    delta: f32,
    tuning: &Tuning,
) {
    let intensity = drift_intensity(state, lean, tuning);
    let pool_len = pool.slots.len();
    if pool_len == 0 {
        return;
    }

    if should_emit_smoke(intensity, tuning) {
        for &wheel_world in rear_wheels {
            for _ in 0..tuning.smoke_particles_per_emit {
                let slot_index = pool.next;
                pool.next = (pool.next + 1) % pool_len;
                let sample = smoke_emit_sample(&mut pool.rng, tuning);
                let position = Vec3::new(
                    wheel_world.x + sample.position_jitter.x,
                    tuning.smoke_road_y_offset + sample.position_jitter.y,
                    wheel_world.z + sample.position_jitter.z,
                );
                let slot = &mut pool.slots[slot_index];
                slot.particle = SmokeParticle {
                    life: tuning.smoke_max_life,
                    initial_size: sample.initial_size,
                    velocity: sample.velocity,
                };
                slot.transform.translation = position;
                slot.transform.scale = Vec3::splat(smoke_size(sample.initial_size, 0.0, tuning));
                slot.material_color = smoke_color(tuning, smoke_opacity(0.0, tuning));
            }
        }
    }

    for slot in &mut pool.slots {
        let SmokeSlot {
            particle,
            transform,
            material_color,
        } = slot;
        if particle.life <= 0.0 {
            continue;
        }
        particle.life -= delta;
        if particle.life <= 0.0 {
            particle.life = 0.0;
            particle.velocity = Vec3::ZERO;
            transform.scale = Vec3::ZERO;
            *material_color = smoke_color(tuning, 0.0);
            continue;
        }
        let t = smoke_t(particle.life, tuning);
        particle.velocity *= smoke_damping(delta, tuning);
        transform.translation += particle.velocity * delta;
        transform.scale = Vec3::splat(smoke_size(particle.initial_size, t, tuning));
        *material_color = smoke_color(tuning, smoke_opacity(t, tuning));
    }
}

/// Builds one camera-facing batch quad mesh for every alive smoke slot (bounded by the pool
/// size, no per-slot draw call). The quads face the camera rotation and carry the slot's
/// unlit material color/alpha in the vertex color attribute.
pub fn smoke_quad_mesh(pool: &SmokePool, camera_rotation: Quat) -> Option<MeshData> {
    let mut mesh = MeshData {
        name: Some("smoke".to_owned()),
        positions: Vec::new(),
        uvs: Vec::new(),
        normals: Vec::new(),
        colors: Vec::new(),
        indices: Vec::new(),
    };
    for slot in &pool.slots {
        if slot.particle.life <= 0.0 {
            continue;
        }
        let center = slot.transform.translation;
        let half = slot.transform.scale.x * 0.5;
        let right = camera_rotation * Vec3::X * half;
        let up = camera_rotation * Vec3::Y * half;
        let corners = [
            center - right - up,
            center + right - up,
            center + right + up,
            center - right + up,
        ];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let normal = (camera_rotation * Vec3::NEG_Z).to_array();
        let color = [
            slot.material_color.x,
            slot.material_color.y,
            slot.material_color.z,
            slot.material_color.w,
        ];
        let base = mesh.positions.len() as u32;
        for (corner, uv) in corners.into_iter().zip(uvs) {
            mesh.positions.push(corner.to_array());
            mesh.uvs.push(uv);
            mesh.normals.push(normal);
            mesh.colors.push(color);
        }
        mesh.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    if mesh.positions.is_empty() {
        None
    } else {
        Some(mesh)
    }
}
