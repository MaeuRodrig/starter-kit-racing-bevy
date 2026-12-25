//! Vehicle vocabulary: shared components (`vehicle.gd` contract) and the controller seam.

use bevy::prelude::*;

pub mod controller;
pub mod respawn;
pub mod state;
pub mod touch;
pub mod variant;
pub mod visuals;

pub use controller::ControllerStyle;
pub use controller::arcade;
pub use controller::suspension;
pub use state::{VehicleInput, VehicleState};

/// Vehicle model basis with `basis.y` aligned to `up`: Godot `align_with_y(xform, new_y)`
/// followed by `Basis::orthonormalized()`.
///
/// Godot sets `basis.y = new_y`, `basis.x = -basis.z.cross(new_y)` and orthonormalizes
/// (x normalised, y made orthogonal to x, z = x × y); `basis.z` is the yaw-rotated forward axis
/// (`Quat::from_rotation_y(heading) * Vec3::Z`). Both the controller (drive axis = `basis.x`) and
/// presentation (`visuals`) need this orientation, so it lives in the shared vehicle vocabulary.
pub fn model_basis(heading: f32, up: Vec3) -> Quat {
    let yaw_forward = Quat::from_rotation_y(heading) * Vec3::Z;
    let y = up.normalize_or_zero();
    let y = if y == Vec3::ZERO { Vec3::Y } else { y };

    let x = -(yaw_forward.cross(y)).normalize_or_zero();
    // Degenerate only when the yaw forward axis is parallel to `up`: pick any orthogonal axis.
    let x = if x == Vec3::ZERO {
        y.cross(Vec3::X).normalize_or_zero()
    } else {
        x
    };
    let x = if x == Vec3::ZERO {
        y.cross(Vec3::Z).normalize_or_zero()
    } else {
        x
    };

    // `orthonormalized()`: x already unit, y made orthogonal to x, then z = x × y.
    let y = (y - x * x.dot(y)).normalize_or_zero();
    let z = x.cross(y);
    Quat::from_mat3(&Mat3::from_cols(x, y, z))
}

/// Marker for the vehicle root entity.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct Vehicle;

/// Marker for the entity carrying the dynamic body.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct VehicleBody;

/// Marker for the vehicle model container entity (the GLB scene root whose children carry the
/// `body` and wheel nodes that `visuals` drives).
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VehicleModel;

/// A wheel node of the vehicle model, attached by GLB node name (`visuals::wheel_from_name`).
///
/// `mount` is the wheel centre in model space (already multiplied by the 0.5 vehicle root
/// scale); `front` and `left` select the steering yaw and the mirrored right-hand mount.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Wheel {
    pub front: bool,
    pub left: bool,
    pub radius: f32,
    pub mount: Vec3,
}

/// Wheel visual state: spin angle (`rotation.x`) and front-wheel steering yaw (`rotation.y`).
///
/// The yaw is stored beyond the plan §3.3 sketch because the front-wheel yaw lerp needs
/// persistent state across frames; back wheels keep it at `0.0`.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct WheelSpin {
    pub angle: f32,
    pub yaw: f32,
}

/// Body child tilt state (`vehicle_body.rotation.x` pitch and `.z` lean/roll).
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct BodyTilt {
    pub lean: f32,
    pub pitch: f32,
}

/// Ground probe on the vehicle: `origin` is relative to the body centre.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct GroundRay {
    pub origin: Vec3,
    pub dir: Dir3,
    pub max: f32,
}
