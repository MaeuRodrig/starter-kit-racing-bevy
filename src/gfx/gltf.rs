//! Pure CPU glTF parse stage: decodes GLB files with `gltf` into [`MeshData`] and a node table
//! retaining node names, transforms and bounds. Shared colormap substitution follows the JS
//! loader rule: a texture image uri equal to `Textures/colormap.png` resolves to the shared atlas
//! loaded once, every other uri remains an external texture.

use std::path::Path;

use super::assets::COLORMAP_URI;
use super::mesh::{Bounds, MeshData};
use crate::math::{Quat, Transform, Vec3};

/// Where a GLB texture image comes from after the shared-atlas substitution rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextureSource {
    /// The image uri is `Textures/colormap.png`: use the shared atlas loaded once.
    SharedColormap,
    /// Any other relative uri: separate external image.
    External(String),
    /// Image data embedded in a buffer view of the GLB.
    Embedded,
}

impl TextureSource {
    /// Applies the JS loader shared-colormap rule to one image uri.
    pub fn from_uri(uri: &str) -> Self {
        if uri == COLORMAP_URI {
            Self::SharedColormap
        } else {
            Self::External(uri.to_owned())
        }
    }
}

/// One glTF node in the node table.
#[derive(Debug, Clone)]
pub struct NodeEntry {
    pub name: Option<String>,
    pub mesh: Option<usize>,
    pub parent: Option<usize>,
    pub local_transform: Transform,
    pub world_transform: Transform,
    /// World-space bounds of this node's mesh in model root space (before `root_scale`).
    pub bounds: Option<Bounds>,
}

/// Parsed model data: node table, meshes, bounds and texture sources.
#[derive(Debug, Clone)]
pub struct ParsedGltf {
    /// Vehicle root scale convention (0.5 for `vehicle-*` models, 1.0 otherwise).
    pub root_scale: f32,
    pub nodes: Vec<NodeEntry>,
    pub meshes: Vec<MeshData>,
    pub bounds_min: Vec3,
    pub bounds_max: Vec3,
    pub textures: Vec<TextureSource>,
}

impl ParsedGltf {
    /// Looks up the first node with the exact GLB node name.
    pub fn node(&self, name: &str) -> Option<&NodeEntry> {
        self.nodes
            .iter()
            .find(|node| node.name.as_deref() == Some(name))
    }

    /// Index in the node table of the first node with the exact GLB node name.
    pub fn node_index(&self, name: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.name.as_deref() == Some(name))
    }

    /// Overall model bounds in root space (before `root_scale`).
    pub fn bounds(&self) -> Bounds {
        Bounds::new(self.bounds_min, self.bounds_max)
    }

    /// Overall model bounds after applying the model's `root_scale`.
    pub fn scaled_bounds(&self) -> Bounds {
        self.bounds().scaled(self.root_scale)
    }

    /// True when every texture in the model resolves to the shared colormap atlas.
    pub fn uses_shared_colormap(&self) -> bool {
        !self.textures.is_empty()
            && self
                .textures
                .iter()
                .all(|texture| matches!(texture, TextureSource::SharedColormap))
    }
}

fn visit_node(
    node: gltf::Node<'_>,
    parent: Option<usize>,
    local: &[Transform],
    worlds: &mut [Transform],
    parents: &mut [Option<usize>],
    visited: &mut [bool],
) {
    let index = node.index();
    if visited[index] {
        return;
    }
    visited[index] = true;
    parents[index] = parent;
    worlds[index] = match parent {
        Some(parent_index) => worlds[parent_index].mul_transform(&local[index]),
        None => local[index],
    };
    for child in node.children() {
        visit_node(child, Some(index), local, worlds, parents, visited);
    }
}

/// Parses one GLB file into the CPU mesh/node stage, attributing `root_scale` to the model.
pub fn parse_glb(path: &Path, root_scale: f32) -> Result<ParsedGltf, String> {
    let (document, buffers, _images) =
        gltf::import(path).map_err(|error| format!("import {}: {error}", path.display()))?;

    let mut names: Vec<Option<String>> = Vec::new();
    let mut node_meshes: Vec<Option<usize>> = Vec::new();
    let mut local_transforms: Vec<Transform> = Vec::new();
    for node in document.nodes() {
        names.push(node.name().map(str::to_owned));
        node_meshes.push(node.mesh().map(|mesh| mesh.index()));
        let (translation, rotation, scale) = node.transform().decomposed();
        local_transforms.push(Transform {
            translation: Vec3::new(translation[0], translation[1], translation[2]),
            rotation: Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3]),
            scale: Vec3::new(scale[0], scale[1], scale[2]),
        });
    }

    let node_count = local_transforms.len();
    let mut parents = vec![None; node_count];
    let mut worlds = local_transforms.clone();
    let mut visited = vec![false; node_count];
    if let Some(scene) = document
        .default_scene()
        .or_else(|| document.scenes().next())
    {
        for root in scene.nodes() {
            visit_node(
                root,
                None,
                &local_transforms,
                &mut worlds,
                &mut parents,
                &mut visited,
            );
        }
    }

    let mut meshes = Vec::new();
    for mesh in document.meshes() {
        let mut data = MeshData {
            name: mesh.name().map(str::to_owned),
            positions: Vec::new(),
            uvs: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            indices: Vec::new(),
        };
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                return Err(format!(
                    "{}: mesh {:?} primitive is not a triangle list",
                    path.display(),
                    mesh.name()
                ));
            }
            let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|b| &b.0[..]));
            let positions: Vec<[f32; 3]> = reader
                .read_positions()
                .map(|iter| iter.collect())
                .unwrap_or_default();
            if positions.is_empty() {
                return Err(format!(
                    "{}: mesh {:?} primitive has no positions",
                    path.display(),
                    mesh.name()
                ));
            }
            let uvs: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
                Some(iter) => iter.into_f32().collect(),
                None => vec![[0.0, 0.0]; positions.len()],
            };
            let normals: Vec<[f32; 3]> = match reader.read_normals() {
                Some(iter) => iter.collect(),
                None => vec![[0.0, 1.0, 0.0]; positions.len()],
            };
            let colors: Vec<[f32; 4]> = match reader.read_colors(0) {
                Some(iter) => iter.into_rgba_f32().collect(),
                None => vec![[1.0, 1.0, 1.0, 1.0]; positions.len()],
            };
            let base = data.positions.len() as u32;
            let indices: Vec<u32> = match reader.read_indices() {
                Some(iter) => iter.into_u32().map(|index| index + base).collect(),
                None => (0..positions.len() as u32)
                    .map(|index| index + base)
                    .collect(),
            };
            data.positions.extend(positions);
            data.uvs.extend(uvs);
            data.normals.extend(normals);
            data.colors.extend(colors);
            data.indices.extend(indices);
        }
        if data.positions.is_empty() {
            return Err(format!(
                "{}: mesh {:?} has no geometry",
                path.display(),
                mesh.name()
            ));
        }
        if data.uvs.len() != data.positions.len()
            || data.normals.len() != data.positions.len()
            || data.colors.len() != data.positions.len()
        {
            return Err(format!(
                "{}: mesh {:?} attributes do not align with positions",
                path.display(),
                mesh.name()
            ));
        }
        if !data.indices.len().is_multiple_of(3)
            || data
                .indices
                .iter()
                .any(|&index| index as usize >= data.positions.len())
        {
            return Err(format!(
                "{}: mesh {:?} has invalid triangle indices",
                path.display(),
                mesh.name()
            ));
        }
        meshes.push(data);
    }

    let mut node_bounds: Vec<Option<Bounds>> = vec![None; node_count];
    let mut model_bounds: Option<Bounds> = None;
    for index in 0..node_count {
        let Some(mesh_index) = node_meshes[index] else {
            continue;
        };
        let mesh = &meshes[mesh_index];
        let transform = worlds[index];
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        for position in &mesh.positions {
            let local = Vec3::new(position[0], position[1], position[2]);
            let world = transform.translation + transform.rotation * (local * transform.scale);
            min = min.min(world);
            max = max.max(world);
        }
        let bounds = Bounds::new(min, max);
        node_bounds[index] = Some(bounds);
        model_bounds = Some(match model_bounds {
            Some(current) => current.union(bounds),
            None => bounds,
        });
    }
    let model_bounds =
        model_bounds.ok_or_else(|| format!("{}: model has no mesh geometry", path.display()))?;

    let nodes = (0..node_count)
        .map(|index| NodeEntry {
            name: names[index].take(),
            mesh: node_meshes[index],
            parent: parents[index],
            local_transform: local_transforms[index],
            world_transform: worlds[index],
            bounds: node_bounds[index],
        })
        .collect();

    let textures = document
        .images()
        .map(|image| match image.source() {
            gltf::image::Source::Uri { uri, .. } => TextureSource::from_uri(uri),
            gltf::image::Source::View { .. } => TextureSource::Embedded,
        })
        .collect();

    Ok(ParsedGltf {
        root_scale,
        nodes,
        meshes,
        bounds_min: model_bounds.min,
        bounds_max: model_bounds.max,
        textures,
    })
}
