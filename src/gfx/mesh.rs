//! Pure CPU mesh stage: `MeshData`, attribute packing, triangle-preserving splitting into chunks
//! that fit one macroquad draw call's geometry buffer, and the generated ground box. No graphics
//! context is touched here; GPU upload lives in [`super::gpu`].

use std::collections::HashMap;

use macroquad::models::Vertex;

use crate::math::{Vec2, Vec3, Vec4};

/// Discrete axis-aligned bounds in model space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    /// Creates bounds from a minimum and maximum corner.
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }

    /// Union of two bounds: the smallest box containing both.
    pub fn union(self, other: Bounds) -> Bounds {
        Bounds {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Centre of the box.
    pub fn center(self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// Half extents of the box.
    pub fn half_extents(self) -> Vec3 {
        (self.max - self.min) * 0.5
    }

    /// Scales both corners by `factor`.
    pub fn scaled(self, factor: f32) -> Bounds {
        Bounds {
            min: self.min * factor,
            max: self.max * factor,
        }
    }
}

/// CPU-side mesh data of one glTF mesh (all primitives merged, attributes per-vertex aligned).
#[derive(Debug, Clone, PartialEq)]
pub struct MeshData {
    pub name: Option<String>,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub normals: Vec<[f32; 3]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl MeshData {
    /// Local-space bounds of the mesh positions, or `None` for an empty mesh.
    pub fn bounds(&self) -> Option<Bounds> {
        let mut iter = self.positions.iter().map(|p| Vec3::from_array(*p));
        let first = iter.next()?;
        let (mut min, mut max) = (first, first);
        for point in iter {
            min = min.min(point);
            max = max.max(point);
        }
        Some(Bounds::new(min, max))
    }
}

/// Macroquad's per-`geometry()` draw-call capacity defaults (`Conf::default()` in macroquad
/// 0.4.16: `draw_call_vertex_capacity` 10000, `draw_call_index_capacity` 5000).
/// `main()` pins the runtime capacities to these same constants with
/// `macroquad::window::gl_set_drawcall_buffer_capacity`. `QuadGl::geometry` warns and clamps once
/// one `draw_mesh` call reaches either capacity, silently dropping triangles, so chunks must stay
/// strictly below both numbers.
pub const DRAW_CALL_VERTEX_CAPACITY: usize = 10_000;
/// See [`DRAW_CALL_VERTEX_CAPACITY`]: macroquad's per-draw-call index capacity.
pub const DRAW_CALL_INDEX_CAPACITY: usize = 5_000;

/// Chunk limits are one below the capacities because whole chunks must satisfy `len < capacity`.
const MAX_CHUNK_VERTICES: usize = DRAW_CALL_VERTEX_CAPACITY - 1;
const MAX_CHUNK_INDICES: usize = DRAW_CALL_INDEX_CAPACITY - 1;

/// One macroquad-ready chunk: u16 indices and packed vertex attributes.
pub struct MeshChunk {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}

fn color_bytes(color: [f32; 4]) -> [u8; 4] {
    color.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn vertex_at(mesh: &MeshData, index: usize) -> Vertex {
    let position = mesh.positions[index];
    let uv = mesh.uvs[index];
    let normal = mesh.normals[index];
    Vertex {
        position: Vec3::new(position[0], position[1], position[2]),
        uv: Vec2::new(uv[0], uv[1]),
        color: color_bytes(mesh.colors[index]),
        normal: Vec4::new(normal[0], normal[1], normal[2], 0.0),
    }
}

/// Validates attribute alignment/indices and splits a mesh into chunks that fit one macroquad
/// draw call (`< DRAW_CALL_VERTEX_CAPACITY` vertices and `< DRAW_CALL_INDEX_CAPACITY` indices per
/// chunk; triangles are never split and vertices are remapped per chunk into the u16 range).
pub fn split_mesh_for_draw_calls(mesh: &MeshData) -> Result<Vec<MeshChunk>, String> {
    let vertex_count = mesh.positions.len();
    if vertex_count == 0 {
        return Err("mesh has no vertices".to_owned());
    }
    if mesh.uvs.len() != vertex_count {
        return Err(format!(
            "mesh UV count {} does not match vertex count {vertex_count}",
            mesh.uvs.len()
        ));
    }
    if mesh.normals.len() != vertex_count {
        return Err(format!(
            "mesh normal count {} does not match vertex count {vertex_count}",
            mesh.normals.len()
        ));
    }
    if mesh.colors.len() != vertex_count {
        return Err(format!(
            "mesh color count {} does not match vertex count {vertex_count}",
            mesh.colors.len()
        ));
    }
    if !mesh.indices.len().is_multiple_of(3) {
        return Err(format!(
            "mesh index count {} is not a triangle list",
            mesh.indices.len()
        ));
    }
    for &index in &mesh.indices {
        if index as usize >= vertex_count {
            return Err(format!(
                "mesh index {index} out of range for {vertex_count} vertices"
            ));
        }
    }
    if mesh.indices.is_empty() {
        return Err("mesh has no triangles".to_owned());
    }

    let mut chunks: Vec<MeshChunk> = Vec::new();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    let mut remap: HashMap<u32, u16> = HashMap::new();

    for triangle in mesh.indices.as_chunks::<3>().0 {
        let new_vertices = triangle
            .iter()
            .filter(|index| !remap.contains_key(index))
            .count();
        if !vertices.is_empty()
            && (vertices.len() + new_vertices > MAX_CHUNK_VERTICES
                || indices.len() + 3 > MAX_CHUNK_INDICES)
        {
            chunks.push(MeshChunk {
                vertices: std::mem::take(&mut vertices),
                indices: std::mem::take(&mut indices),
            });
            remap.clear();
        }
        for &index in triangle {
            let mapped = if let Some(&mapped) = remap.get(&index) {
                mapped
            } else {
                let mapped = u16::try_from(vertices.len())
                    .map_err(|_| "mesh vertex count exceeds u16 index range".to_owned())?;
                remap.insert(index, mapped);
                vertices.push(vertex_at(mesh, index as usize));
                mapped
            };
            indices.push(mapped);
        }
    }
    if !vertices.is_empty() {
        chunks.push(MeshChunk { vertices, indices });
    }
    Ok(chunks)
}

fn push_quad(mesh: &mut MeshData, corners: [Vec3; 4], normal: Vec3, color: [f32; 4]) {
    let base = mesh.positions.len() as u32;
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for (position, uv) in corners.into_iter().zip(uvs) {
        mesh.positions.push(position.to_array());
        mesh.uvs.push(uv);
        mesh.normals.push(normal.to_array());
        mesh.colors.push(color);
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Builds the 60×60 ground box mesh (centred at the origin, top face at `+half_extents.y`).
///
/// The mesh carries the grey lit vertex color and no texture; the lit shader samples macroquad's
/// white fallback texture, so the ground renders as a grey box like the source scene.
pub fn ground_plane_mesh(half_extents: Vec3, color: [f32; 4]) -> MeshData {
    let h = half_extents;
    let mut mesh = MeshData {
        name: Some("ground".to_owned()),
        positions: Vec::with_capacity(24),
        uvs: Vec::with_capacity(24),
        normals: Vec::with_capacity(24),
        colors: Vec::with_capacity(24),
        indices: Vec::with_capacity(36),
    };

    // Top face (+Y) and bottom face (-Y).
    push_quad(
        &mut mesh,
        [
            Vec3::new(-h.x, h.y, -h.z),
            Vec3::new(-h.x, h.y, h.z),
            Vec3::new(h.x, h.y, h.z),
            Vec3::new(h.x, h.y, -h.z),
        ],
        Vec3::Y,
        color,
    );
    push_quad(
        &mut mesh,
        [
            Vec3::new(-h.x, -h.y, -h.z),
            Vec3::new(h.x, -h.y, -h.z),
            Vec3::new(h.x, -h.y, h.z),
            Vec3::new(-h.x, -h.y, h.z),
        ],
        Vec3::NEG_Y,
        color,
    );
    // Front (+Z) and back (-Z) faces.
    push_quad(
        &mut mesh,
        [
            Vec3::new(-h.x, -h.y, h.z),
            Vec3::new(h.x, -h.y, h.z),
            Vec3::new(h.x, h.y, h.z),
            Vec3::new(-h.x, h.y, h.z),
        ],
        Vec3::Z,
        color,
    );
    push_quad(
        &mut mesh,
        [
            Vec3::new(h.x, -h.y, -h.z),
            Vec3::new(-h.x, -h.y, -h.z),
            Vec3::new(-h.x, h.y, -h.z),
            Vec3::new(h.x, h.y, -h.z),
        ],
        Vec3::NEG_Z,
        color,
    );
    // Right (+X) and left (-X) faces.
    push_quad(
        &mut mesh,
        [
            Vec3::new(h.x, -h.y, h.z),
            Vec3::new(h.x, -h.y, -h.z),
            Vec3::new(h.x, h.y, -h.z),
            Vec3::new(h.x, h.y, h.z),
        ],
        Vec3::X,
        color,
    );
    push_quad(
        &mut mesh,
        [
            Vec3::new(-h.x, -h.y, -h.z),
            Vec3::new(-h.x, -h.y, h.z),
            Vec3::new(-h.x, h.y, h.z),
            Vec3::new(-h.x, h.y, -h.z),
        ],
        Vec3::NEG_X,
        color,
    );
    mesh
}
