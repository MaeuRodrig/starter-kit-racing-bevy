//! Renderer support (`gfx`): pure CPU glTF/mesh stage, asset inventory, custom shaders and the
//! macroquad GPU upload/draw adapter (plan §3.4, §4 R3).

pub mod assets;
pub mod gltf;
pub mod gpu;
pub mod mesh;
pub mod nodes;
pub mod shader;
