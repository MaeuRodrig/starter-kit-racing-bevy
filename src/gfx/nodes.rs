//! Pure node-hierarchy resolution for retained GLB node names (plan §3.4): per-node local
//! transform overrides (vehicle body tilt, wheel spin/yaw, fork yaw) are composed through the
//! node table into world transforms before the GPU draw. Headless-testable, no graphics context.

use crate::math::{Quat, Transform, Vec3};

/// Local transform override merged onto a node's retained glTF local transform.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NodeOverride {
    pub translation: Option<Vec3>,
    pub rotation: Option<Quat>,
}

/// Applies an override onto a base local transform, preserving the fields the override leaves
/// unset (scale always stays the glTF node scale).
pub fn apply_node_override(base: Transform, node_override: NodeOverride) -> Transform {
    Transform {
        translation: node_override.translation.unwrap_or(base.translation),
        rotation: node_override.rotation.unwrap_or(base.rotation),
        scale: base.scale,
    }
}

fn resolve_one(
    index: usize,
    parents: &[Option<usize>],
    locals: &[Transform],
    cache: &mut [Option<Transform>],
    visiting: &mut [bool],
) -> Transform {
    if let Some(world) = cache[index] {
        return world;
    }
    if visiting[index] {
        return Transform::IDENTITY;
    }
    visiting[index] = true;
    let local = locals[index];
    let world = match parents.get(index).copied().flatten() {
        Some(parent) if parent < locals.len() => {
            resolve_one(parent, parents, locals, cache, visiting).mul_transform(&local)
        }
        _ => local,
    };
    visiting[index] = false;
    cache[index] = Some(world);
    world
}

/// Resolves node-tree world transforms from per-node local transforms and parent indices
/// (parent index semantics of glTF scenes) using the local composition convention of
/// [`Transform::mul_transform`].
pub fn resolve_world_transforms(parents: &[Option<usize>], locals: &[Transform]) -> Vec<Transform> {
    let mut cache = vec![None; locals.len()];
    let mut visiting = vec![false; locals.len()];
    (0..locals.len())
        .map(|index| resolve_one(index, parents, locals, &mut cache, &mut visiting))
        .collect()
}
