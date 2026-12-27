//! GPU upload and draw stage for macroquad. This is the only module that touches the graphics
//! context; headless tests only exercise the pure CPU parse/mesh modules in [`super::gltf`],
//! [`super::mesh`] and [`super::assets`].

use std::collections::BTreeMap;
use std::path::Path;

use macroquad::models::{Mesh, draw_mesh};
use macroquad::prelude::Texture2D;
use macroquad::window::get_internal_gl;

use super::assets::{COLORMAP_PATH, MODEL_NAMES, ModelLibrary, SMOKE_PATH, decode_png_rgba};
use super::mesh::{Bounds, MeshData, split_mesh_for_draw_calls};
use super::nodes::{NodeOverride, apply_node_override, resolve_world_transforms};
use super::shader::GfxMaterials;
use crate::math::{Mat4, Transform};

/// One drawable GLB node: retained node name, model-space node transform and uploaded mesh
/// chunks (empty for hierarchy-only nodes such as the motorcycle root).
pub struct UploadedNode {
    pub name: Option<String>,
    pub parent: Option<usize>,
    pub local_transform: Transform,
    /// Base world transform from the glTF node table (before any per-frame node override).
    pub transform: Transform,
    pub chunks: Vec<Mesh>,
}

/// One uploaded model: root scale metadata, node list and model bounds.
pub struct UploadedModel {
    pub name: &'static str,
    pub root_scale: f32,
    pub nodes: Vec<UploadedNode>,
    pub bounds: Bounds,
}

/// Every GPU resource loaded once at startup: shared colormap atlas, smoke sprite, uploaded
/// models and the custom materials.
pub struct Assets {
    pub colormap: Texture2D,
    pub smoke: Texture2D,
    pub models: BTreeMap<&'static str, UploadedModel>,
    pub materials: GfxMaterials,
}

fn transform_matrix(transform: &Transform) -> Mat4 {
    Mat4::from_scale_rotation_translation(
        transform.scale,
        transform.rotation,
        transform.translation,
    )
}

fn texture_from_png(path: &Path) -> Result<Texture2D, String> {
    let (width, height, pixels) = decode_png_rgba(path)?;
    let width = u16::try_from(width)
        .map_err(|_| format!("{}: width {width} exceeds Texture2D range", path.display()))?;
    let height = u16::try_from(height).map_err(|_| {
        format!(
            "{}: height {height} exceeds Texture2D range",
            path.display()
        )
    })?;
    Ok(Texture2D::from_rgba8(width, height, &pixels))
}

/// Converts one CPU mesh into one or more macroquad meshes, splitting so each chunk stays below
/// macroquad's per-draw-call geometry capacity (`gfx::mesh::split_mesh_for_draw_calls`).
pub fn upload_mesh_chunks(
    mesh: &MeshData,
    texture: Option<Texture2D>,
) -> Result<Vec<Mesh>, String> {
    let chunks = split_mesh_for_draw_calls(mesh)?;
    Ok(chunks
        .into_iter()
        .map(|chunk| Mesh {
            vertices: chunk.vertices,
            indices: chunk.indices,
            texture: texture.clone(),
        })
        .collect())
}

impl Assets {
    /// Decodes the shared colormap atlas and smoke sprite, uploads every parsed model and loads
    /// the custom materials. Must only be called once a graphics context exists.
    pub fn load(assets_root: &Path, library: &ModelLibrary) -> Result<Self, String> {
        let colormap = texture_from_png(&assets_root.join(COLORMAP_PATH))?;
        let smoke = texture_from_png(&assets_root.join(SMOKE_PATH))?;

        let mut models = BTreeMap::new();
        for name in MODEL_NAMES {
            let asset = match library.model(name) {
                Some(model) => model,
                None => return Err(format!("model {name} is missing from the parsed library")),
            };
            if !asset.gltf.uses_shared_colormap() {
                return Err(format!(
                    "model {name} has a texture outside the shared colormap rule"
                ));
            }
            let mut nodes = Vec::with_capacity(asset.gltf.nodes.len());
            for node in &asset.gltf.nodes {
                let chunks = match node.mesh {
                    Some(mesh_index) => {
                        upload_mesh_chunks(&asset.gltf.meshes[mesh_index], Some(colormap.clone()))?
                    }
                    None => Vec::new(),
                };
                nodes.push(UploadedNode {
                    name: node.name.clone(),
                    parent: node.parent,
                    local_transform: node.local_transform,
                    transform: node.world_transform,
                    chunks,
                });
            }
            models.insert(
                name,
                UploadedModel {
                    name,
                    root_scale: asset.root_scale,
                    nodes,
                    bounds: asset.gltf.bounds(),
                },
            );
        }

        let materials = GfxMaterials::load()?;
        Ok(Self {
            colormap,
            smoke,
            models,
            materials,
        })
    }

    /// Draws one model by name at `root_transform`: one `draw_mesh` per node mesh chunk, with the
    /// root transform composed with the node's model-space transform.
    pub fn draw_model(&self, name: &str, root_transform: &Transform) {
        let Some(model) = self.models.get(name) else {
            return;
        };
        let root_matrix = transform_matrix(root_transform);
        for node in &model.nodes {
            if node.chunks.is_empty() {
                continue;
            }
            let model_matrix = root_matrix * transform_matrix(&node.transform);
            // SAFETY: push/pop pair around a synchronous sequence of macroquad draw calls on the
            // render thread; the borrow ends before each macroquad call.
            unsafe {
                get_internal_gl().quad_gl.push_model_matrix(model_matrix);
            }
            for mesh in &node.chunks {
                draw_mesh(mesh);
            }
            unsafe {
                get_internal_gl().quad_gl.pop_model_matrix();
            }
        }
    }

    /// Draws one model with per-node local transform overrides applied by retained GLB node
    /// name (body tilt, wheel spin/yaw, fork yaw): resolves the node tree into world transforms
    /// from the retained local transforms and draws one `draw_mesh` per node mesh chunk.
    pub fn draw_model_with_overrides(
        &self,
        name: &str,
        root_transform: &Transform,
        overrides: &[(String, NodeOverride)],
    ) {
        let Some(model) = self.models.get(name) else {
            return;
        };
        let parents: Vec<Option<usize>> = model.nodes.iter().map(|node| node.parent).collect();
        let locals: Vec<Transform> = model
            .nodes
            .iter()
            .map(|node| {
                let matched = node.name.as_deref().and_then(|node_name| {
                    overrides
                        .iter()
                        .find(|(name, _)| name == node_name)
                        .map(|(_, value)| *value)
                });
                match matched {
                    Some(value) => apply_node_override(node.local_transform, value),
                    None => node.local_transform,
                }
            })
            .collect();
        let worlds = resolve_world_transforms(&parents, &locals);
        let root_matrix = transform_matrix(root_transform);
        for (node, world) in model.nodes.iter().zip(worlds) {
            if node.chunks.is_empty() {
                continue;
            }
            let model_matrix = root_matrix * transform_matrix(&world);
            // SAFETY: push/pop pair around a synchronous sequence of macroquad draw calls on the
            // render thread; the borrow ends before each macroquad call.
            unsafe {
                get_internal_gl().quad_gl.push_model_matrix(model_matrix);
            }
            for mesh in &node.chunks {
                draw_mesh(mesh);
            }
            unsafe {
                get_internal_gl().quad_gl.pop_model_matrix();
            }
        }
    }
}

/// Draws uploaded mesh chunks with `root_transform` applied through macroquad's model matrix.
pub fn draw_mesh_chunks(chunks: &[Mesh], root_transform: &Transform) {
    if chunks.is_empty() {
        return;
    }
    let matrix = transform_matrix(root_transform);
    // SAFETY: push/pop pair around synchronous macroquad draw calls on the render thread.
    unsafe {
        get_internal_gl().quad_gl.push_model_matrix(matrix);
    }
    for mesh in chunks {
        draw_mesh(mesh);
    }
    unsafe {
        get_internal_gl().quad_gl.pop_model_matrix();
    }
}
