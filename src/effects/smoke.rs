//! Pooled smoke sprites (JS `Particles.js` parity, plan §3.1): the engine-free particle curves,
//! emission sampling and the pooled `Mesh3d` + `StandardMaterial` sprite system.

use bevy::prelude::*;

use crate::config::Tuning;
use crate::effects::FxRng;
use crate::vehicle::visuals::{drift_intensity, should_emit_smoke};
use crate::vehicle::{BodyTilt, VehicleBody, VehicleState, Wheel};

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

/// Marker on every pooled smoke sprite entity.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SmokeSprite;

/// Per-slot particle state; the default value is a dead slot (`life == 0`, no velocity, no size).
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct SmokeParticle {
    pub life: f32,
    pub initial_size: f32,
    pub velocity: Vec3,
}

/// The pooled smoke sprites and their ring-buffer emission state.
#[derive(Resource, Debug)]
pub struct SmokePool {
    pub slots: Vec<Entity>,
    pub materials: Vec<Handle<StandardMaterial>>,
    pub mesh: Handle<Mesh>,
    pub next: usize,
    pub rng: FxRng,
}

fn smoke_color(tuning: &Tuning, alpha: f32) -> Color {
    Color::srgba(
        tuning.smoke_color.x,
        tuning.smoke_color.y,
        tuning.smoke_color.z,
        alpha,
    )
}

/// Spawns `Tuning::smoke_pool_size` pooled smoke sprites sharing one flat quad mesh and the
/// `smoke.png` texture (JS `Particles.js`). Every slot starts dead and invisible: zero scale and
/// an alpha-0 blended material. Reads `Tuning` without consuming it and inserts [`SmokePool`].
pub fn spawn_smoke_pool(world: &mut World, smoke_texture: Handle<Image>) {
    let tuning = *world.resource::<Tuning>();
    let mesh = world
        .resource_mut::<Assets<Mesh>>()
        .add(Mesh::from(Rectangle::new(1.0, 1.0)));
    let base_material = StandardMaterial {
        base_color: smoke_color(&tuning, 0.0),
        base_color_texture: Some(smoke_texture),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    };

    let mut slots = Vec::with_capacity(tuning.smoke_pool_size);
    let mut materials = Vec::with_capacity(tuning.smoke_pool_size);
    for _ in 0..tuning.smoke_pool_size {
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(base_material.clone());
        let slot = world
            .spawn((
                SmokeSprite,
                SmokeParticle::default(),
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_scale(Vec3::splat(0.0)),
            ))
            .id();
        slots.push(slot);
        materials.push(material);
    }
    world.insert_resource(SmokePool {
        slots,
        materials,
        mesh,
        next: 0,
        rng: FxRng::new(tuning.smoke_seed),
    });
}

/// Smoothed drift smoke: emits `smoke_particles_per_emit` sprites per rear wheel while
/// `should_emit_smoke` holds (Godot threshold 0.25), then integrates every alive slot with the
/// `Particles.js` lifetime, damping, opacity and size curves.
///
/// Emission runs before integration, matching `Particles.js:update`. Rear wheel world positions
/// come from their `GlobalTransform` (one `PostUpdate` propagation behind). Query iteration is
/// ordered by entity so the seeded jitter sequence is deterministic (L1).
pub fn update_smoke(
    (time, tuning): (Res<Time>, Res<Tuning>),
    mut pool: ResMut<SmokePool>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    bodies: Query<&VehicleState, With<VehicleBody>>,
    tilts: Query<&BodyTilt>,
    wheels: Query<(Entity, &Wheel, &GlobalTransform)>,
    mut sprites: Query<
        (
            &mut Transform,
            &mut SmokeParticle,
            &MeshMaterial3d<StandardMaterial>,
        ),
        With<SmokeSprite>,
    >,
) {
    let Ok(state) = bodies.single() else {
        return;
    };
    let lean = tilts.iter().next().map(|tilt| tilt.lean).unwrap_or(0.0);
    let intensity = drift_intensity(state, lean, &tuning);
    let dt = time.delta_secs();
    let pool_len = pool.slots.len();
    if pool_len == 0 {
        return;
    }

    if should_emit_smoke(intensity, &tuning) {
        let mut rear_wheels: Vec<(Entity, Vec3)> = wheels
            .iter()
            .filter(|(_, wheel, _)| !wheel.front)
            .map(|(entity, _, world)| (entity, world.translation()))
            .collect();
        rear_wheels.sort_unstable_by_key(|(entity, _)| *entity);
        for (_, wheel_world) in rear_wheels {
            for _ in 0..tuning.smoke_particles_per_emit {
                let slot_index = pool.next;
                pool.next = (pool.next + 1) % pool_len;
                let entity = pool.slots[slot_index];
                let sample = smoke_emit_sample(&mut pool.rng, &tuning);
                let position = Vec3::new(
                    wheel_world.x + sample.position_jitter.x,
                    tuning.smoke_road_y_offset + sample.position_jitter.y,
                    wheel_world.z + sample.position_jitter.z,
                );
                if let Ok((mut transform, mut particle, material_handle)) = sprites.get_mut(entity)
                {
                    particle.life = tuning.smoke_max_life;
                    particle.initial_size = sample.initial_size;
                    particle.velocity = sample.velocity;
                    transform.translation = position;
                    transform.scale = Vec3::splat(smoke_size(sample.initial_size, 0.0, &tuning));
                    if let Some(mut material) = materials.get_mut(&material_handle.0) {
                        material.base_color = smoke_color(&tuning, smoke_opacity(0.0, &tuning));
                    }
                }
            }
        }
    }

    for &entity in &pool.slots {
        let Ok((mut transform, mut particle, material_handle)) = sprites.get_mut(entity) else {
            continue;
        };
        if particle.life <= 0.0 {
            continue;
        }
        particle.life -= dt;
        if particle.life <= 0.0 {
            particle.life = 0.0;
            particle.velocity = Vec3::ZERO;
            transform.scale = Vec3::ZERO;
            if let Some(mut material) = materials.get_mut(&material_handle.0) {
                material.base_color = smoke_color(&tuning, 0.0);
            }
            continue;
        }
        let t = smoke_t(particle.life, &tuning);
        particle.velocity *= smoke_damping(dt, &tuning);
        transform.translation += particle.velocity * dt;
        transform.scale = Vec3::splat(smoke_size(particle.initial_size, t, &tuning));
        if let Some(mut material) = materials.get_mut(&material_handle.0) {
            material.base_color = smoke_color(&tuning, smoke_opacity(t, &tuning));
        }
    }
}
