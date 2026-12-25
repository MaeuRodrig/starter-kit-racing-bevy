//! Static scenery (plan §3.1, §5 M1): the 3 static NPC trucks from the Godot main scene, placed
//! as in the JS reference `NPC_TRUCKS` (`origin/kit-Racing-js/js/Track.js`).
//!
//! Decorations (`DECO_CELLS`, the forest/tents/empty instance grid) are deferred: the M1
//! acceptance criterion needs the 3 NPC trucks only. The `decoration-*` and `track-tents` GLBs are
//! copied and loaded already (`scene_assets`), so wiring the instance grid later is data only.

use bevy::prelude::*;

use crate::scene_assets::{AssetHandles, VEHICLE_ROOT_SCALE};

/// Marker for a static NPC truck placed by [`spawn_npc_trucks`].
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct StaticNpc;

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

/// Spawns the 3 static NPC trucks as GLB scene roots, skipping a truck whose model handle is
/// missing from `handles`; returns the spawned entities in table order.
pub fn spawn_npc_trucks(world: &mut World, handles: &AssetHandles) -> Vec<Entity> {
    let mut entities = Vec::with_capacity(NPC_TRUCKS.len());
    for spec in NPC_TRUCKS {
        let Some(scene) = handles.model(spec.model) else {
            continue;
        };
        entities.push(
            world
                .spawn((WorldAssetRoot(scene.clone()), spec.transform(), StaticNpc))
                .id(),
        );
    }
    entities
}
