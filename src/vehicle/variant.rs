//! Vehicle variant deltas (plan §3.2): the truck and motorcycle share the presentation update in
//! [`super::visuals`]; the variant is carried by plain flags/state resolved at model setup.

/// Vehicle variant selected when the model is spawned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VehicleVariant {
    /// Default truck (`vehicle-truck-yellow.glb`).
    #[default]
    Truck,
    /// Motorcycle (`vehicle-motorcycle.glb`): fork steering, model lean, one smoke trail.
    Motorcycle,
}

impl VehicleVariant {
    /// GLB model stem used as the asset library key.
    pub fn model_name(self) -> &'static str {
        match self {
            Self::Truck => "vehicle-truck-yellow",
            Self::Motorcycle => "vehicle-motorcycle",
        }
    }
}

/// Fork node state carrying the fork steering yaw (`fork.rotation.y`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Fork {
    pub yaw: f32,
}

/// Stored motorcycle model lean angle (`motorcycle.rotation.z`), eased toward
/// `input.x * linear_speed` at `delta * 3`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MotorcycleLean {
    pub angle: f32,
}
