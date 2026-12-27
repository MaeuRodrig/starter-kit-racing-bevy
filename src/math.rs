//! Shared math types for the macroquad port.
//!
//! All vector and rotation types are re-exported from `macroquad::math` (its own `glam`
//! re-export); the crate never adds a second `glam` dependency. The port replaces the old
//! engine's `Dir3` direction type with a **normalized `Vec3`** (for example the ground ray passes
//! `Vec3::NEG_Y`); every contract method documents that its direction arguments are unit length.
//!
//! `Transform` is the port's own plain-data transform. Its composition follows the usual local
//! (parent) convention: a child's translation is scaled by the parent scale and rotated by the
//! parent rotation before being added to the parent translation.

pub use macroquad::math::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

/// A plain-data position/orientation/scale transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Transform {
    /// The identity transform: no translation, identity rotation and unit scale.
    pub const IDENTITY: Self = Self {
        translation: Vec3::ZERO,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    /// Creates a transform with `translation`, identity rotation and unit scale.
    pub fn from_translation(translation: Vec3) -> Self {
        Self {
            translation,
            ..Self::IDENTITY
        }
    }

    /// Creates a transform with `rotation`, zero translation and unit scale.
    pub fn from_rotation(rotation: Quat) -> Self {
        Self {
            rotation,
            ..Self::IDENTITY
        }
    }

    /// Creates a transform with `scale`, zero translation and identity rotation.
    pub fn from_scale(scale: Vec3) -> Self {
        Self {
            scale,
            ..Self::IDENTITY
        }
    }

    /// Creates a translated transform at `(x, y, z)`, otherwise identity.
    pub fn from_xyz(x: f32, y: f32, z: f32) -> Self {
        Self::from_translation(Vec3::new(x, y, z))
    }

    /// Composes `self` (parent) with `child` (local):
    /// `translation + rotation * (child.translation * scale)`, `rotation * child.rotation`,
    /// and component-wise `scale * child.scale`.
    pub fn mul_transform(&self, child: &Transform) -> Transform {
        Transform {
            translation: self.translation + self.rotation * (child.translation * self.scale),
            rotation: self.rotation * child.rotation,
            scale: self.scale * child.scale,
        }
    }

    /// Interpolates between `self` and `other`: translation and scale lerp linearly, rotation
    /// slerps.
    pub fn lerp(&self, other: &Transform, t: f32) -> Transform {
        Transform {
            translation: self.translation.lerp(other.translation, t),
            rotation: self.rotation.slerp(other.rotation, t),
            scale: self.scale.lerp(other.scale, t),
        }
    }

    /// The normalized local +X axis of this transform's rotation.
    pub fn local_x(&self) -> Vec3 {
        (self.rotation * Vec3::X).normalize()
    }

    /// The normalized local +Y axis of this transform's rotation.
    pub fn local_y(&self) -> Vec3 {
        (self.rotation * Vec3::Y).normalize()
    }

    /// The normalized local +Z axis of this transform's rotation.
    pub fn local_z(&self) -> Vec3 {
        (self.rotation * Vec3::Z).normalize()
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self::IDENTITY
    }
}
