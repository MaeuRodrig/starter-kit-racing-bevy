//! Scene asset inventory and the pure CPU model library (plan §3.4, §4 R3).
//!
//! The 13 GLB models, shared colormap atlas, smoke sprite, OGG samples and reference collision
//! FBX files are copied in the Godot layout under `assets/`. This module keeps the path helpers
//! and the pure parse stage; GPU mesh/texture upload lives in [`super::gpu`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::gltf::{ParsedGltf, parse_glb};

/// The 13 GLB models copied from the Godot project.
pub const MODEL_NAMES: [&str; 13] = [
    "track-straight",
    "track-corner",
    "track-bump",
    "track-finish",
    "track-tents",
    "vehicle-truck-yellow",
    "vehicle-truck-green",
    "vehicle-truck-purple",
    "vehicle-truck-red",
    "vehicle-motorcycle",
    "decoration-empty",
    "decoration-forest",
    "decoration-tents",
];

/// Shared colour-map atlas managed by every model (`models/Textures/colormap.png`).
pub const COLORMAP_PATH: &str = "models/Textures/colormap.png";
/// The image uri every GLB declares; the loader substitutes the shared atlas for it.
pub const COLORMAP_URI: &str = "Textures/colormap.png";
/// Smoke quad sprite (`sprites/smoke.png`).
pub const SMOKE_PATH: &str = "sprites/smoke.png";
/// The four OGG samples (`audio/<name>.ogg`); decoded by the audio slice.
pub const AUDIO_SAMPLES: [&str; 4] = ["engine", "engine-motorcycle", "impact", "skid"];
/// Reference collision FBX files from the Godot project (collider shape reference only).
pub const REFERENCE_COLLISION_MODELS: [&str; 2] =
    ["collision-track-straight", "collision-track-corner"];

/// Vehicle GLB root scale: every `vehicle-*.glb` uses the 0.5 vehicle convention.
pub const VEHICLE_ROOT_SCALE: f32 = 0.5;

/// Asset-relative path of a copied model.
pub fn model_path(name: &str) -> String {
    format!("models/{name}.glb")
}

/// Asset-relative path of a copied audio sample.
pub fn audio_path(name: &str) -> String {
    format!("audio/{name}.ogg")
}

/// Asset-relative path of a reference collision file.
pub fn reference_collision_path(name: &str) -> String {
    format!("models/{name}.fbx")
}

/// Root scale applied to a model's parsed root: 0.5 for `vehicle-*` models, 1.0 otherwise.
pub fn root_scale_for(name: &str) -> f32 {
    if name.starts_with("vehicle-") {
        VEHICLE_ROOT_SCALE
    } else {
        1.0
    }
}

/// Directory with the game assets: `assets/` relative to the working directory, falling back to
/// the crate manifest directory when launched elsewhere.
pub fn assets_dir() -> PathBuf {
    let local = PathBuf::from("assets");
    if local.is_dir() {
        local
    } else {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
    }
}

/// Decodes a PNG file into `(width, height, RGBA8 bytes)` without any graphics context.
pub fn decode_png_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|error| format!("decode png {}: {error}", path.display()))?
        .to_rgba8();
    Ok((image.width(), image.height(), image.into_raw()))
}

/// One parsed model: its name, root scale and CPU-stage glTF data.
#[derive(Debug, Clone)]
pub struct ModelAsset {
    pub name: &'static str,
    pub root_scale: f32,
    pub gltf: ParsedGltf,
}

/// Pure CPU library of every copied GLB, parsed once at startup.
#[derive(Debug, Clone)]
pub struct ModelLibrary {
    models: BTreeMap<&'static str, ModelAsset>,
}

impl ModelLibrary {
    /// Parses all 13 copied GLBs under `assets_root`, applying each model's root scale.
    pub fn load(assets_root: &Path) -> Result<Self, String> {
        let mut models = BTreeMap::new();
        for name in MODEL_NAMES {
            let root_scale = root_scale_for(name);
            let path = assets_root.join(model_path(name));
            let gltf = parse_glb(&path, root_scale)
                .map_err(|error| format!("parse model {name}: {error}"))?;
            models.insert(
                name,
                ModelAsset {
                    name,
                    root_scale,
                    gltf,
                },
            );
        }
        Ok(Self { models })
    }

    /// Parsed entry for a model name, or `None` for a name outside [`MODEL_NAMES`].
    pub fn model(&self, name: &str) -> Option<&ModelAsset> {
        self.models.get(name)
    }

    /// Whether the library holds a parsed model under `name`.
    pub fn contains(&self, name: &str) -> bool {
        self.models.contains_key(name)
    }

    /// Number of parsed models.
    pub fn len(&self) -> usize {
        self.models.len()
    }

    /// True when no model is present.
    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }
}
