//! Follow camera: Godot `view.gd` parity (plan §5 M4, §4.1).
//!
//! The view position eases toward the vehicle model position (`delta * 4`) and the camera
//! distance along the view's `+Z` eases toward the speed remap (`clamp(|speed|, 0, 1)` → `10..20`
//! at `delta * 0.5`). Reads `VehicleVisualTransform` and `VehicleState` only — no physics
//! knowledge (plan §3.1); every number lives in `Tuning` (`src/config.rs`).

use bevy::math::EulerRot;
use bevy::prelude::*;

use crate::config::Tuning;
use crate::physics::VehicleVisualTransform;
use crate::vehicle::{VehicleBody, VehicleState};

/// Marker for the follow camera entity.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct FollowCamera;

/// Camera rig state mirroring Godot's `View` node and its child `Camera.position.z`.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct CameraRig {
    /// World position of Godot's `View` node: eased toward the vehicle model position.
    pub view_position: Vec3,
    /// Local z of the child camera node: the distance from the view origin along the view
    /// basis' `+Z`, 10..20 by speed (`Tuning::camera_distance_near/far`).
    pub distance: f32,
}

impl CameraRig {
    /// Godot scene placement (`main.tscn`): `View` at `Tuning::camera_view_start`, `Camera`
    /// local z `Tuning::camera_distance_start`.
    pub fn new(tuning: &Tuning) -> Self {
        Self {
            view_position: tuning.camera_view_start,
            distance: tuning.camera_distance_start,
        }
    }
}

/// Godot `remap(clamp(|linear_speed|, 0, 1), 0, 1, 10, 20)`: the camera distance target for a
/// vehicle plan speed.
pub fn speed_distance(speed: f32, tuning: &Tuning) -> f32 {
    let speed_factor = speed.abs().clamp(0.0, 1.0);
    let span = tuning.camera_distance_far - tuning.camera_distance_near;
    tuning.camera_distance_near + speed_factor * span
}

/// Godot `self.position = self.position.lerp(target, delta * 4)`. `Vector3::lerp` does not clamp
/// the weight, so a large delta extrapolates (parity).
pub fn follow_position(current: Vec3, target: Vec3, delta: f32, tuning: &Tuning) -> Vec3 {
    current.lerp(target, delta * tuning.camera_follow_rate)
}

/// Godot `lerp(camera.position.z, target_z, delta * 0.5)`; unclamped weight like Godot `lerp`.
pub fn zoom_distance(current: f32, target: f32, delta: f32, tuning: &Tuning) -> f32 {
    current + (target - current) * (delta * tuning.camera_zoom_rate)
}

/// View basis rotation: 45° azimuth about Y then 35° elevation down about X
/// (`main.tscn` `View` transform = `Ry(45°) * Rx(-35°)`).
pub fn view_basis(tuning: &Tuning) -> Quat {
    Quat::from_euler(
        EulerRot::YXZ,
        tuning.camera_yaw_deg.to_radians(),
        -tuning.camera_elevation_deg.to_radians(),
        0.0,
    )
}

/// World transform of the Godot `Camera` child: the view basis and `distance` metres along the
/// basis' local `+Z` from the view position. The camera looks along its `-Z` at the view origin.
pub fn camera_transform(view_position: Vec3, distance: f32, tuning: &Tuning) -> Transform {
    let basis = view_basis(tuning);
    Transform {
        translation: view_position + basis * Vec3::new(0.0, 0.0, distance),
        rotation: basis,
        scale: Vec3::ONE,
    }
}

/// Camera world transform for the current rig state.
pub fn rig_transform(rig: &CameraRig, tuning: &Tuning) -> Transform {
    camera_transform(rig.view_position, rig.distance, tuning)
}

/// Perspective projection of the Godot camera: fov 40°, far 60 (`main.tscn` `Camera`), near 0.05
/// (Godot `Camera3D` default; the scene sets only fov and far).
pub fn camera_projection(tuning: &Tuning) -> Projection {
    Projection::Perspective(PerspectiveProjection {
        fov: tuning.camera_fov_deg.to_radians(),
        near: tuning.camera_near,
        far: tuning.camera_far,
        ..default()
    })
}

/// Spawns the follow camera at the Godot scene placement: the `Camera3d` entity carrying the
/// projection (fov 40°, near 0.05, far 60), the [`CameraRig`] state and its initial transform.
pub fn spawn_follow_camera(world: &mut World, tuning: &Tuning) -> Entity {
    let rig = CameraRig::new(tuning);
    world
        .spawn((
            Camera3d::default(),
            camera_projection(tuning),
            rig_transform(&rig, tuning),
            rig,
            FollowCamera,
        ))
        .id()
}

/// Per-frame camera update: Godot `view.gd`'s two lerps. The view position eases toward the
/// vehicle model position (`Tuning::camera_follow_rate`) and the camera distance eases toward
/// the speed remap (`Tuning::camera_zoom_rate`), then the camera transform is rebuilt from the
/// rig. Runs in `Update` after `visuals::place_vehicle_model` so it reads the frame's model
/// transform; both controller styles write the same `VehicleState`, so it is controller-agnostic.
pub fn follow_vehicle(
    time: Res<Time>,
    tuning: Res<Tuning>,
    vehicle: Query<(&VehicleVisualTransform, &VehicleState), With<VehicleBody>>,
    mut cameras: Query<(&mut CameraRig, &mut Transform), With<FollowCamera>>,
) {
    let Ok((model, state)) = vehicle.single() else {
        return;
    };
    let delta = time.delta_secs();
    for (mut rig, mut transform) in &mut cameras {
        rig.view_position = follow_position(rig.view_position, model.0.translation, delta, &tuning);
        rig.distance = zoom_distance(
            rig.distance,
            speed_distance(state.speed, &tuning),
            delta,
            &tuning,
        );
        *transform = rig_transform(&rig, &tuning);
    }
}
