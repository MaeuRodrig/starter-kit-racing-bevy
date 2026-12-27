//! Custom lit and unlit vertex-color shaders for macroquad's material pipeline, plus the Godot
//! environment lighting constants (directional Sun + ambient, no shadow maps).

use macroquad::color::Color;
use macroquad::material::{Material, MaterialParams, load_material};
use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, Comparison, CullFace, Equation, PipelineParams,
    ShaderSource, UniformDesc, UniformType,
};

use crate::math::Vec3;

/// Lit vertex shader: transforms positions with macroquad's `Model`/`Projection` matrices and
/// rotates the vertex normal into world space.
pub const LIT_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

varying lowp vec2 uv;
varying lowp vec3 vnormal;
varying lowp vec4 vcolor;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
    vnormal = (Model * vec4(normal.xyz, 0.0)).xyz;
    vcolor = color0 / 255.0;
}"#;

/// Lit fragment shader: directional light + ambient color multiplied by the shared colormap
/// texture and vertex color. There is no shadow-map path.
pub const LIT_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
varying lowp vec3 vnormal;
varying lowp vec4 vcolor;

uniform sampler2D Texture;
uniform lowp vec3 light_dir;
uniform lowp vec3 light_color;
uniform lowp vec3 ambient_color;

void main() {
    vec3 n = normalize(vnormal);
    float diffuse = max(dot(n, -light_dir), 0.0);
    vec4 tex = texture2D(Texture, uv);
    vec3 lit = tex.rgb * (ambient_color + light_color * diffuse) * vcolor.rgb;
    gl_FragColor = vec4(lit, tex.a * vcolor.a);
}"#;

/// Unlit vertex-color vertex shader (drift ribbon path, R6).
pub const UNLIT_VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;

varying lowp vec2 uv;
varying lowp vec4 vcolor;

uniform mat4 Model;
uniform mat4 Projection;

void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
    vcolor = color0 / 255.0;
}"#;

/// Unlit vertex-color fragment shader: vertex color multiplied by the bound texture (macroquad's
/// white fallback when the mesh has no texture).
pub const UNLIT_FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
varying lowp vec4 vcolor;

uniform sampler2D Texture;

void main() {
    gl_FragColor = vcolor * texture2D(Texture, uv);
}"#;

/// Direction the Sun light rays travel, from the Godot `main.tscn` `Sun` basis (`-basis.z`).
pub const SUN_DIRECTION: Vec3 = Vec3::new(-0.582564, -0.766044, 0.271654);
/// Sun directional light color (Godot `DirectionalLight3D` default white).
pub const SUN_COLOR: Vec3 = Vec3::new(1.0, 1.0, 1.0);
/// Ambient light color from `main-environment.tres`.
pub const AMBIENT_COLOR: Vec3 = Vec3::new(0.6144546, 0.7034585, 0.81702733);
/// Background clear color from `main-environment.tres`.
pub const BACKGROUND_COLOR: [f32; 3] = [0.6756064, 0.76438403, 0.97408944];

/// Background clear color as a macroquad `Color`.
pub fn background_color() -> Color {
    Color::new(
        BACKGROUND_COLOR[0],
        BACKGROUND_COLOR[1],
        BACKGROUND_COLOR[2],
        1.0,
    )
}

/// The two custom materials: the lit textured shader for scene models and the unlit vertex-color
/// pipeline (alpha blended, no depth write) for the drift ribbon.
pub struct GfxMaterials {
    pub lit: Material,
    pub unlit: Material,
}

impl GfxMaterials {
    /// Loads both shaders into macroquad materials and seeds the lit lighting uniforms.
    pub fn load() -> Result<Self, String> {
        let lit = load_material(
            ShaderSource::Glsl {
                vertex: LIT_VERTEX,
                fragment: LIT_FRAGMENT,
            },
            MaterialParams {
                uniforms: vec![
                    UniformDesc::new("light_dir", UniformType::Float3),
                    UniformDesc::new("light_color", UniformType::Float3),
                    UniformDesc::new("ambient_color", UniformType::Float3),
                ],
                textures: Vec::new(),
                pipeline_params: PipelineParams {
                    depth_test: Comparison::LessOrEqual,
                    depth_write: true,
                    cull_face: CullFace::Nothing,
                    ..Default::default()
                },
            },
        )
        .map_err(|error| format!("lit material load failed: {error:?}"))?;

        let unlit = load_material(
            ShaderSource::Glsl {
                vertex: UNLIT_VERTEX,
                fragment: UNLIT_FRAGMENT,
            },
            MaterialParams {
                uniforms: Vec::new(),
                textures: Vec::new(),
                pipeline_params: PipelineParams {
                    depth_test: Comparison::LessOrEqual,
                    depth_write: false,
                    cull_face: CullFace::Nothing,
                    color_blend: Some(BlendState::new(
                        Equation::Add,
                        BlendFactor::Value(BlendValue::SourceAlpha),
                        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                    )),
                    ..Default::default()
                },
            },
        )
        .map_err(|error| format!("unlit material load failed: {error:?}"))?;

        let materials = Self { lit, unlit };
        materials.apply_lighting();
        Ok(materials)
    }

    /// Writes the directional light and ambient uniforms into the lit material.
    pub fn apply_lighting(&self) {
        self.lit.set_uniform("light_dir", SUN_DIRECTION.to_array());
        self.lit.set_uniform("light_color", SUN_COLOR.to_array());
        self.lit
            .set_uniform("ambient_color", AMBIENT_COLOR.to_array());
    }
}
