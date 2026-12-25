//! Asset handles and paths for the first delivery (plan §3.1): the GLB scene set, the shared
//! colour-map atlas, the smoke sprite and the audio samples. No gameplay logic.
//!
//! Every GLB's only image uri is `Textures/colormap.png`; Bevy's glTF loader resolves a relative
//! uri against the glb's folder, so copying the Godot layout (`assets/models/*.glb` next to
//! `assets/models/Textures/colormap.png`) loads one shared atlas and needs no substitution hook.
//! Audio handles load in M7 (`AUDIO_SAMPLES` keyed by name): `bevy_audio` + `vorbis` are enabled
//! for the OGG sample engine/skid/impact players created by `audio::spawn_vehicle_audio` and
//! `audio::spawn_impact_sounds` (plan §5 M7, §7 audio risk).

use std::collections::BTreeMap;

use bevy::asset::AssetPath;
use bevy::audio::AudioSource;
use bevy::gltf::GltfAssetLabel;
use bevy::prelude::*;
use bevy::world_serialization::WorldAsset;

/// The 13 GLB models copied from the Godot project (plan §2 assets inventory).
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
/// Smoke quad sprite (`sprites/smoke.png`).
pub const SMOKE_PATH: &str = "sprites/smoke.png";
/// The four OGG samples (`audio/<name>.ogg`); handles are loaded in M7.
pub const AUDIO_SAMPLES: [&str; 4] = ["engine", "engine-motorcycle", "impact", "skid"];
/// Reference collision FBX files from Godot (collider-shape reference only; not loaded by Bevy).
pub const REFERENCE_COLLISION_MODELS: [&str; 2] =
    ["collision-track-straight", "collision-track-corner"];

/// Vehicle GLB root scale: every `vehicle-*.glb.import` declares `nodes/root_scale = 0.5`, the
/// same convention as the JS reference loader (`plan §2`, `plan §7`).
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

/// Asset path of a model's default glTF scene: `models/<name>.glb#Scene0`.
pub fn scene_path(name: &str) -> AssetPath<'static> {
    GltfAssetLabel::Scene(0).from_asset(model_path(name))
}

/// Handles to the copied scene assets, loaded once at startup.
#[derive(Resource, Debug, Clone, Default)]
pub struct AssetHandles {
    /// GLB scene handles keyed by model name; a `BTreeMap` keeps iteration ordered (determinism L1).
    pub models: BTreeMap<&'static str, Handle<WorldAsset>>,
    /// Shared colour-map atlas image.
    pub colormap: Handle<Image>,
    /// Smoke sprite image.
    pub smoke: Handle<Image>,
    /// OGG sample handles keyed by sample name (`AUDIO_SAMPLES`).
    pub audio: BTreeMap<&'static str, Handle<AudioSource>>,
}

impl AssetHandles {
    /// Loads every model scene, the atlas, the smoke sprite and the audio samples through the
    /// asset server.
    pub fn load(asset_server: &AssetServer) -> Self {
        let mut models = BTreeMap::new();
        for name in MODEL_NAMES {
            let scene: Handle<WorldAsset> = asset_server.load(scene_path(name));
            models.insert(name, scene);
        }
        let mut audio = BTreeMap::new();
        for name in AUDIO_SAMPLES {
            audio.insert(name, asset_server.load::<AudioSource>(audio_path(name)));
        }
        Self {
            models,
            colormap: asset_server.load(COLORMAP_PATH),
            smoke: asset_server.load(SMOKE_PATH),
            audio,
        }
    }

    /// Scene handle of a copied model, or `None` for a name outside [`MODEL_NAMES`].
    pub fn model(&self, name: &str) -> Option<&Handle<WorldAsset>> {
        self.models.get(name)
    }

    /// Audio sample handle of a copied OGG sample, or `None` outside [`AUDIO_SAMPLES`].
    pub fn audio(&self, name: &str) -> Option<&Handle<AudioSource>> {
        self.audio.get(name)
    }
}
