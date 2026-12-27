//! Static scenery (plan §3.1, §4 R3): the 3 static NPC trucks from the Godot main scene, placed
//! as in the JS reference `NPC_TRUCKS` (`origin/kit-Racing-js/js/Track.js`).
//!
//! Decorations (`DECO_CELLS`, the forest/tents/empty instance grid) are deferred; the 3 NPC
//! trucks are spawned here and the `decoration-*`/`track-tents` GLBs are parsed and uploaded so
//! wiring the instance grid later is data only.

use super::StaticVisual;
use crate::gfx::assets::{ModelLibrary, VEHICLE_ROOT_SCALE};
use crate::math::{Quat, Transform, Vec3};

/// One static NPC truck placement: model name, model-root world position, yaw in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NpcTruckSpec {
    pub model: &'static str,
    pub position: Vec3,
    /// Yaw from the source table; the placed truck uses `yaw + 180°` (JS `buildTrack`).
    pub yaw_degrees: f32,
}

/// JS `NPC_TRUCKS` verbatim: `[model, x, y, z, rotDeg]`.
pub const NPC_TRUCKS: [NpcTruckSpec; 3] = [
    NpcTruckSpec {
        model: "vehicle-truck-green",
        position: Vec3::new(-3.51, -0.01, 12.70),
        yaw_degrees: 98.0,
    },
    NpcTruckSpec {
        model: "vehicle-truck-purple",
        position: Vec3::new(-23.78, -0.14, -13.56),
        yaw_degrees: 0.0,
    },
    NpcTruckSpec {
        model: "vehicle-truck-red",
        position: Vec3::new(-1.36, -0.15, -23.80),
        yaw_degrees: 155.9,
    },
];

impl NpcTruckSpec {
    /// World yaw of the placed truck: `rotDeg + 180` degrees, in radians.
    pub fn yaw(&self) -> f32 {
        (self.yaw_degrees + 180.0).to_radians()
    }

    /// Transform of the placed truck: source position and yaw, 0.5 vehicle root scale.
    pub fn transform(&self) -> Transform {
        Transform {
            translation: self.position,
            rotation: Quat::from_rotation_y(self.yaw()),
            scale: Vec3::splat(VEHICLE_ROOT_SCALE),
        }
    }
}

/// Builds the 3 static NPC truck placements as renderable visuals, skipping a truck whose model
/// is missing from `models`; returns the placements in table order.
pub fn spawn_npc_trucks(models: &ModelLibrary) -> Vec<StaticVisual> {
    let mut visuals = Vec::with_capacity(NPC_TRUCKS.len());
    for spec in NPC_TRUCKS {
        if !models.contains(spec.model) {
            continue;
        }
        visuals.push(StaticVisual {
            model: spec.model,
            transform: spec.transform(),
        });
    }
    visuals
}
