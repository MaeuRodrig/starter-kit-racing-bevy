//! Vehicle vocabulary: shared state (`vehicle.gd` contract), pure model placement helpers and
//! the controller seam.

use crate::config::Tuning;
use crate::math::{Mat3, Quat, Transform, Vec3};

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
/// presentation need this orientation, so it lives in the shared vehicle vocabulary.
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

/// Model offset below the body centre for a controller style: the arcade sphere keeps the Godot
/// 0.65 offset, the suspension chassis uses its measured equilibrium body-centre height so the
/// GLB root sits on the ground plane.
pub fn model_offset_y_for(style: ControllerStyle, tuning: &Tuning) -> f32 {
    match style {
        ControllerStyle::Arcade => tuning.model_offset_y,
        ControllerStyle::Suspension => tuning.suspension_model_offset_y,
    }
}

/// Model pose from the body pose for a controller style: the same basis and `scale = 1` as
/// [`model_transform`], with the per-style offset ([`model_offset_y_for`]: Arcade 0.65,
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

/// Marker type for the vehicle root.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vehicle;

/// Marker type for the dynamic body owner.
#[derive(Debug, Clone, Copy, Default)]
pub struct VehicleBody;

/// Marker type for the vehicle model container (the GLB scene root whose children carry the
/// `body` and wheel nodes that presentation drives).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VehicleModel;

/// A wheel node of the vehicle model, attached by GLB node name.
///
/// `mount` is the wheel centre in model space (already multiplied by the 0.5 vehicle root
/// scale); `front` and `left` select the steering yaw and the mirrored right-hand mount.
#[derive(Debug, Clone, Copy, PartialEq)]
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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WheelSpin {
    pub angle: f32,
    pub yaw: f32,
}

/// Body child tilt state (`vehicle_body.rotation.x` pitch and `.z` lean/roll).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BodyTilt {
    pub lean: f32,
    pub pitch: f32,
}

/// Ground probe on the vehicle: `origin` is relative to the body centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundRay {
    pub origin: Vec3,
    /// Probe direction, unit length (the old direction type is replaced by a normalized vector).
    pub dir: Vec3,
    pub max: f32,
}
