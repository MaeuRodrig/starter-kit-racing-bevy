//! Presentation only: vehicle model pose, body-child tilt and wheel spin/yaw derived from the
//! body pose, `VehicleState` and `VehicleInput`.
//!
//! Reads state, never physics: both controller styles write the same `VehicleState`, so this
//! module is controller-agnostic (plan §3.1, §4.2).
//!
//! This is the Godot split where the visual system owns the model children's transforms:
//! [`place_vehicle_model`] mirrors the body pose into [`VehicleVisualTransform`],
//! [`sync_vehicle_model`] copies it onto the [`VehicleModel`] root, [`tilt_body`] drives the GLB
//! `body` node rotation and owns `vehicle_body.position` by writing the [`body_rest_step`] lerp
//! back into `VehicleState::body_offset` each frame (`vehicle.gd:effect_body`), and
//! [`spin_wheels`] drives the GLB wheel children (`vehicle.gd:effect_wheels`).

use bevy::prelude::*;

use crate::config::Tuning;
use crate::physics::VehicleVisualTransform;
use crate::scene_assets::AssetHandles;
use crate::vehicle::variant::{Fork, MotorcycleBody, MotorcycleLean, SingleTrail, VehicleVariant};
use crate::vehicle::{
    BodyTilt, ControllerStyle, VehicleBody, VehicleInput, VehicleModel, VehicleState, Wheel,
    WheelSpin, model_basis,
};

/// Linear interpolation with a clamped `t` (`lerp(a, b, rate * delta)`).
fn lerp_rate(from: f32, to: f32, rate: f32, delta: f32) -> f32 {
    let t = (rate * delta).clamp(0.0, 1.0);
    from + (to - from) * t
}

/// Godot `drift_intensity = abs(linear_speed - acceleration) + abs(calculated_lean) * 2.0`.
///
/// `state.speed` is Godot `linear_speed`, `state.acceleration` is Godot `acceleration` and
/// `lean` is the current body lean (`BodyTilt::lean`).
pub fn drift_intensity(state: &VehicleState, lean: f32, tuning: &Tuning) -> f32 {
    (state.speed - state.acceleration).abs() + lean.abs() * tuning.drift_lean_weight
}

/// Godot `should_emit = drift_intensity > 0.25` (strict threshold).
pub fn should_emit_smoke(intensity: f32, tuning: &Tuning) -> bool {
    intensity > tuning.drift_threshold
}

/// Godot body lean target: `-input.x / 5 * linear_speed`, i.e. `-steer_input * gain * speed`.
pub fn body_lean_target(steer_input: f32, speed: f32, tuning: &Tuning) -> f32 {
    -steer_input * tuning.body_lean_gain * speed
}

/// Godot body lean step: `lerp_angle(lean, target, delta * 5)`.
pub fn body_lean_step(lean: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(lean, target, tuning.body_lean_rate, delta)
}

/// Godot body pitch target: `-(linear_speed - acceleration) / 6`.
pub fn body_pitch_target(speed: f32, acceleration: f32, tuning: &Tuning) -> f32 {
    -(speed - acceleration) / tuning.body_pitch_divisor
}

/// Godot body pitch step: `lerp_angle(pitch, target, delta * 10)`.
pub fn body_pitch_step(pitch: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(pitch, target, tuning.body_pitch_rate, delta)
}

/// Godot body child rest offset: `position.lerp(Vector3(0, 0.2, 0), delta * 5)`.
pub fn body_rest_step(offset: Vec3, delta: f32, tuning: &Tuning) -> Vec3 {
    offset.lerp(
        tuning.body_rest_offset,
        (tuning.body_rest_rate * delta).clamp(0.0, 1.0),
    )
}

/// Godot front wheel yaw target: `-input.x / 1.5`.
pub fn wheel_yaw_target(steer_input: f32, tuning: &Tuning) -> f32 {
    -steer_input / tuning.wheel_yaw_divisor
}

/// Godot front wheel yaw step: `lerp_angle(yaw, target, delta * 10)`.
pub fn wheel_yaw_step(yaw: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(yaw, target, tuning.wheel_yaw_rate, delta)
}

/// Godot wheel spin: `rotation.x += acceleration` (a readout, no delta scaling).
pub fn wheel_spin_step(angle: f32, acceleration: f32, tuning: &Tuning) -> f32 {
    angle + acceleration * tuning.wheel_spin_scale
}

/// Maps a vehicle GLB wheel node name (`wheel-front-left`, `wheel-front-right`,
/// `wheel-back-left`, `wheel-back-right`, and the motorcycle's `wheel-front`/`wheel-back`) to
/// its [`Wheel`]; unknown names return `None`. Left mounts are the measured
/// `wheel_mount_front`/`wheel_mount_back`; right mounts mirror x.
pub fn wheel_from_name(name: &str, tuning: &Tuning) -> Option<Wheel> {
    let (front, left, mount) = match name {
        "wheel-front-left" | "wheel-front" => (true, true, tuning.wheel_mount_front),
        "wheel-front-right" => (true, false, mirror_x(tuning.wheel_mount_front)),
        "wheel-back-left" | "wheel-back" => (false, true, tuning.wheel_mount_back),
        "wheel-back-right" => (false, false, mirror_x(tuning.wheel_mount_back)),
        _ => return None,
    };
    Some(Wheel {
        front,
        left,
        radius: tuning.wheel_radius,
        mount,
    })
}

fn mirror_x(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, v.z)
}

/// Model offset below the body centre for a controller style (M6 per-style visual tuning):
/// the arcade sphere keeps the Godot 0.65 offset, the suspension chassis uses its measured
/// equilibrium body-centre height so the GLB root sits on the ground plane.
pub fn model_offset_y_for(style: ControllerStyle, tuning: &Tuning) -> f32 {
    match style {
        ControllerStyle::Arcade => tuning.model_offset_y,
        ControllerStyle::Suspension => tuning.suspension_model_offset_y,
    }
}

/// Godot `vehicle-motorcycle.gd` lean target: `motorcycle.rotation.z -> input.x * linear_speed`.
pub fn motorcycle_lean_target(steer_input: f32, speed: f32, tuning: &Tuning) -> f32 {
    steer_input * tuning.motorcycle_lean_gain * speed
}

/// Godot `vehicle-motorcycle.gd` lean step: `lerp_angle(lean, target, delta * 3)`.
pub fn motorcycle_lean_step(lean: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(lean, target, tuning.motorcycle_lean_rate, delta)
}

/// Godot `vehicle-motorcycle.gd` fork yaw target: `-input.x / 1.5`.
pub fn fork_yaw_target(steer_input: f32, tuning: &Tuning) -> f32 {
    -steer_input / tuning.motorcycle_fork_yaw_divisor
}

/// Godot `vehicle-motorcycle.gd` fork yaw step: `lerp_angle(yaw, target, delta * 5)`.
pub fn fork_yaw_step(yaw: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    lerp_rate(yaw, target, tuning.motorcycle_fork_yaw_rate, delta)
}

/// Model pose from the body pose for a controller style: the same basis and `scale = 1`
/// as [`model_transform`], with the per-style offset (`model_offset_y_for`: Arcade 0.65,
/// Suspension chassis-centre offset).
pub fn model_transform_for(
    body: Transform,
    state: &VehicleState,
    style: ControllerStyle,
    tuning: &Tuning,
) -> Transform {
    Transform {
        translation: body.translation - Vec3::Y * model_offset_y_for(style, tuning),
        rotation: model_basis(state.heading, state.up),
        scale: Vec3::ONE,
    }
}

/// Model pose from the body pose: Godot `vehicle_model.position = sphere.position -
/// Vector3(0, 0.65, 0)` plus the aligned model basis (`heading` yaw, `up` normal).
///
/// The sphere's own rolling rotation is deliberately not inherited: in Godot the model is a
/// sibling of the rigid body (`Container`), oriented by `rotate_y` and the ground alignment only.
pub fn model_transform(body: Transform, state: &VehicleState, tuning: &Tuning) -> Transform {
    model_transform_for(body, state, ControllerStyle::Arcade, tuning)
}

/// Writes the model pose into the vehicle's [`VehicleVisualTransform`] (the transform
/// presentation systems read). Runs in `Update`, after the fixed-step simulation. The offset is
/// selected per [`ControllerStyle`]; a missing style resource defaults to `Arcade` so headless
/// tests that never insert it keep the Godot 0.65 offset.
pub fn place_vehicle_model(
    tuning: Res<Tuning>,
    style: Option<Res<ControllerStyle>>,
    mut vehicles: Query<
        (&Transform, &VehicleState, &mut VehicleVisualTransform),
        With<VehicleBody>,
    >,
) {
    let style = style.map(|style| *style).unwrap_or_default();
    for (body, state, mut visual) in &mut vehicles {
        visual.0 = model_transform_for(*body, state, style, &tuning);
    }
}

/// Copies the body's [`VehicleVisualTransform`] translation and rotation onto every
/// [`VehicleModel`] root, preserving the root's transform scale (`VEHICLE_ROOT_SCALE` from the
/// spawner). No body -> no-op.
pub fn sync_vehicle_model(
    bodies: Query<&VehicleVisualTransform, With<VehicleBody>>,
    mut models: Query<&mut Transform, With<VehicleModel>>,
) {
    let Ok(visual) = bodies.single() else {
        return;
    };
    for mut transform in &mut models {
        transform.translation = visual.0.translation;
        transform.rotation = visual.0.rotation;
    }
}

/// [`VehicleModel`] roots with their optional motorcycle markers.
type MarkerRoots<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static SingleTrail>,
        Option<&'static MotorcycleLean>,
    ),
    With<VehicleModel>,
>;

/// GLB descendant nodes and any markers already attached to them.
type MarkerNodes<'w, 's> = Query<
    'w,
    's,
    (
        &'static Name,
        Option<&'static BodyTilt>,
        Option<&'static Wheel>,
        Option<&'static Fork>,
        Option<&'static MotorcycleBody>,
    ),
>;

/// Walks the descendants of every [`VehicleModel`] root and attaches the GLB child markers by
/// node name: `BodyTilt::default()` on `body` (plus [`MotorcycleBody`] when the root carries
/// [`SingleTrail`]), `(Wheel, WheelSpin::default())` on the wheel nodes and `Fork` on the
/// motorcycle `fork` node. A [`SingleTrail`] root also gets [`MotorcycleLean::default()`] when
/// the stored lean state is missing. Idempotent: existing markers are left untouched. Runs every
/// `Update` because GLB scenes spawn their children asynchronously.
pub fn attach_vehicle_markers(
    mut commands: Commands,
    tuning: Res<Tuning>,
    roots: MarkerRoots<'_, '_>,
    children: Query<&Children>,
    nodes: MarkerNodes<'_, '_>,
) {
    for (root, single_trail, lean) in &roots {
        let motorcycle = single_trail.is_some();
        if motorcycle && lean.is_none() {
            commands.entity(root).insert(MotorcycleLean::default());
        }
        let mut stack: Vec<Entity> = Vec::new();
        if let Ok(root_children) = children.get(root) {
            stack.extend(root_children.into_iter().copied());
        }
        while let Some(entity) = stack.pop() {
            if let Ok(entity_children) = children.get(entity) {
                stack.extend(entity_children.into_iter().copied());
            }
            let Ok((name, body_tilt, wheel, fork, motorcycle_body)) = nodes.get(entity) else {
                continue;
            };
            if name.as_str() == "body" {
                if body_tilt.is_none() {
                    commands.entity(entity).insert(BodyTilt::default());
                }
                if motorcycle && motorcycle_body.is_none() {
                    commands.entity(entity).insert(MotorcycleBody);
                }
            } else if name.as_str() == "fork" {
                if fork.is_none() {
                    commands.entity(entity).insert(Fork { yaw: 0.0 });
                }
            } else if wheel.is_none()
                && let Some(wheel) = wheel_from_name(name.as_str(), &tuning)
            {
                commands
                    .entity(entity)
                    .insert((wheel, WheelSpin::default()));
            }
        }
    }
}

/// Godot `vehicle.gd:effect_body` (`vehicle-motorcycle.gd:effect_body`): eases each
/// [`BodyTilt`] node's lean and pitch from `VehicleState`/`VehicleInput`, writes the body node
/// rotation and owns `vehicle_body.position` by rest-lerping `VehicleState::body_offset` toward
/// `Tuning::body_rest_offset` each frame and writing the lerped value back into the state.
///
/// The body rotation is marker-gated: truck bodies apply `Rx(pitch) * Rz(lean)` (the Godot Euler
/// YXZ split with roll = lean), while [`MotorcycleBody`] nodes keep the shared lean state (for
/// drift intensity) but apply the motorcycle pitch-only `Rx(pitch)` rotation.
pub fn tilt_body(
    time: Res<Time>,
    tuning: Res<Tuning>,
    input: Res<VehicleInput>,
    mut bodies: Query<&mut VehicleState, With<VehicleBody>>,
    mut truck_tilts: Query<(&mut BodyTilt, &mut Transform), Without<MotorcycleBody>>,
    mut motorcycle_tilts: Query<(&mut BodyTilt, &mut Transform), With<MotorcycleBody>>,
) {
    let Ok(mut state) = bodies.single_mut() else {
        return;
    };
    let delta = time.delta_secs();
    state.body_offset = body_rest_step(state.body_offset, delta, &tuning);
    let body_offset = state.body_offset;
    let lean_target = body_lean_target(input.steer, state.speed, &tuning);
    let pitch_target = body_pitch_target(state.speed, state.acceleration, &tuning);
    for (mut tilt, mut transform) in &mut truck_tilts {
        let lean = body_lean_step(tilt.lean, lean_target, delta, &tuning);
        let pitch = body_pitch_step(tilt.pitch, pitch_target, delta, &tuning);
        tilt.lean = lean;
        tilt.pitch = pitch;
        transform.rotation = Quat::from_rotation_x(pitch) * Quat::from_rotation_z(lean);
        transform.translation = body_offset;
    }
    for (mut tilt, mut transform) in &mut motorcycle_tilts {
        let lean = body_lean_step(tilt.lean, lean_target, delta, &tuning);
        let pitch = body_pitch_step(tilt.pitch, pitch_target, delta, &tuning);
        tilt.lean = lean;
        tilt.pitch = pitch;
        transform.rotation = Quat::from_rotation_x(pitch);
        transform.translation = body_offset;
    }
}

/// Godot `vehicle.gd:effect_wheels`: every wheel spins `rotation.x += acceleration` (no delta
/// scaling); front wheels additionally ease their steering yaw toward `-input.x / 1.5` with
/// `wheel_yaw_step`. Rotation is `Ry(yaw) * Rx(angle)`.
pub fn spin_wheels(
    time: Res<Time>,
    tuning: Res<Tuning>,
    input: Res<VehicleInput>,
    bodies: Query<&VehicleState, With<VehicleBody>>,
    mut wheels: Query<(&Wheel, &mut WheelSpin, &mut Transform)>,
) {
    let Ok(state) = bodies.single() else {
        return;
    };
    let delta = time.delta_secs();
    let yaw_target = wheel_yaw_target(input.steer, &tuning);
    for (wheel, mut spin, mut transform) in &mut wheels {
        let angle = wheel_spin_step(spin.angle, state.acceleration, &tuning);
        let yaw = if wheel.front {
            wheel_yaw_step(spin.yaw, yaw_target, delta, &tuning)
        } else {
            spin.yaw
        };
        spin.angle = angle;
        spin.yaw = yaw;
        transform.rotation = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(angle);
    }
}

/// Spawns the truck GLB scene root ([`VehicleModel`]) at scale `VEHICLE_ROOT_SCALE`, or
/// returns `None` when `handles` has no truck model handle.
///
/// The Godot vehicle scene instances `vehicle-truck-yellow.glb`, and `AssetHandles::load` keys
/// the models by GLB file stem. Delegates to [`variant::spawn_vehicle_model`](crate::vehicle::variant::spawn_vehicle_model)
/// so there is one spawner for every variant; kept as the truck-default convenience entry point.
pub fn spawn_vehicle_model(world: &mut World, handles: &AssetHandles) -> Option<Entity> {
    crate::vehicle::variant::spawn_vehicle_model(world, handles, VehicleVariant::Truck)
}
