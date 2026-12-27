//! Follow camera: Godot `view.gd` parity (plan §3.5, §4 R3).
//!
//! The view position eases toward the vehicle model position (`delta * 4`) and the camera
//! distance along the view's `+Z` eases toward the speed remap (`clamp(|speed|, 0, 1)` → `10..20`
//! at `delta * 0.5`). Every number lives in `Tuning` (`src/config.rs`); the macroquad `Camera3D`
//! is rebuilt from the rig each frame.

use macroquad::camera::Camera3D;

use crate::config::Tuning;
use crate::math::{EulerRot, Quat, Transform, Vec3};

/// Camera rig state mirroring Godot's `View` node and its child `Camera.position.z`.
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// Per-frame camera update: Godot `view.gd`'s two lerps. The view position eases toward the
/// vehicle model position (`Tuning::camera_follow_rate`) and the camera distance eases toward the
/// speed remap (`Tuning::camera_zoom_rate`).
pub fn follow(rig: &mut CameraRig, model_position: Vec3, speed: f32, delta: f32, tuning: &Tuning) {
    rig.view_position = follow_position(rig.view_position, model_position, delta, tuning);
    rig.distance = zoom_distance(rig.distance, speed_distance(speed, tuning), delta, tuning);
}

/// Builds the macroquad perspective camera from the rig: position at the camera arm tip, looking
/// at the view origin with the view basis' up axis, fovy 40° and far plane 60.
pub fn camera_3d(rig: &CameraRig, tuning: &Tuning) -> Camera3D {
    let transform = rig_transform(rig, tuning);
    Camera3D {
        position: transform.translation,
        target: rig.view_position,
        up: transform.rotation * Vec3::Y,
        fovy: tuning.camera_fov_deg.to_radians(),
        z_near: tuning.camera_near,
        z_far: tuning.camera_far,
        ..Default::default()
    }
}
