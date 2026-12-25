//! Asset smoke tests for plan milestone M1 (S1, S6): the Godot asset set is copied into `assets/`
//! in the Godot layout, every GLB references the shared colormap atlas, and Bevy's asset pipeline
//! loads every GLB scene and the atlas.

use std::path::{Path, PathBuf};

use bevy::asset::{AssetApp, AssetPlugin, LoadState};
use bevy::audio::AudioSource;
use bevy::gltf::GltfPlugin;
use bevy::image::{CompressedImageFormats, ImageLoader, ImagePlugin};
use bevy::mesh::MeshPlugin;
use bevy::prelude::*;
use bevy::world_serialization::WorldSerializationPlugin;

use starter_kit_racing::scene_assets::{
    AUDIO_SAMPLES, AssetHandles, COLORMAP_PATH, MODEL_NAMES, REFERENCE_COLLISION_MODELS,
    SMOKE_PATH, audio_path, model_path, reference_collision_path,
};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
const GLB_SIGNATURE: [u8; 4] = *b"glTF";
/// Image uri every GLB declares; resolved by Bevy relative to the glb's folder into the atlas.
const SHARED_ATLAS_URI: &[u8] = b"Textures/colormap.png";

fn assets_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn read_asset(relative: &str) -> Vec<u8> {
    let path = assets_root().join(relative);
    let bytes = std::fs::read(&path).unwrap_or_else(|error| {
        panic!("asset {relative} is missing at {path:?}: {error}");
    });
    assert!(!bytes.is_empty(), "asset {relative} is empty");
    bytes
}

#[test]
fn asset_inventory_keeps_the_godot_layout_and_every_model_shares_the_colormap() {
    for name in MODEL_NAMES {
        let relative = model_path(name);
        let bytes = read_asset(&relative);
        assert_eq!(
            bytes[..4],
            GLB_SIGNATURE,
            "{relative} starts with the glTF binary magic"
        );
        assert!(
            bytes
                .windows(SHARED_ATLAS_URI.len())
                .any(|window| window == SHARED_ATLAS_URI),
            "{relative} references the shared atlas {SHARED_ATLAS_URI:?}"
        );
    }

    let colormap = read_asset(COLORMAP_PATH);
    assert_eq!(
        colormap[..8],
        PNG_SIGNATURE,
        "{COLORMAP_PATH} is a PNG atlas"
    );
    let smoke = read_asset(SMOKE_PATH);
    assert_eq!(smoke[..8], PNG_SIGNATURE, "{SMOKE_PATH} is a PNG sprite");

    for name in AUDIO_SAMPLES {
        read_asset(&audio_path(name));
    }
    for name in REFERENCE_COLLISION_MODELS {
        read_asset(&reference_collision_path(name));
    }
}

fn asset_test_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: assets_root().to_string_lossy().into_owned(),
            ..default()
        },
        ImagePlugin::default(),
        // The glTF loader creates `Mesh` and `StandardMaterial` assets; the headless app has no
        // render plugins, so their asset storages are initialized directly.
        MeshPlugin,
        GltfPlugin::default(),
        WorldSerializationPlugin,
    ));
    // `ImagePlugin` only *preregisters* `ImageLoader` (reserving its extensions and blocking
    // matching loads); the real loader is registered by `TexturePlugin::finish` inside
    // `RenderPlugin`. This headless app has no render plugins, so register the loader explicitly,
    // mirroring Bevy's own non-render fallback with no compressed image support.
    app.register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE));
    app.init_asset::<StandardMaterial>();
    app.init_asset::<AudioSource>();
    app.finish();
    app.update();
    app
}

#[test]
fn asset_handles_load_every_glb_scene_and_the_shared_colormap() {
    let mut app = asset_test_app();
    let handles = AssetHandles::load(app.world().resource::<AssetServer>());

    assert_eq!(
        handles.models.len(),
        MODEL_NAMES.len(),
        "one scene handle per copied GLB model"
    );
    assert_eq!(
        handles.audio.len(),
        AUDIO_SAMPLES.len(),
        "one audio handle per copied OGG sample"
    );
    for name in AUDIO_SAMPLES {
        assert!(
            handles.audio(name).is_some(),
            "audio handle for {name} is loaded under its AUDIO_SAMPLES key"
        );
    }
    assert!(
        handles.audio("missing").is_none(),
        "unknown audio sample has no handle"
    );

    let mut pending: Vec<String> = Vec::new();
    for _ in 0..2_000 {
        app.update();
        let asset_server = app.world().resource::<AssetServer>();
        pending = MODEL_NAMES
            .iter()
            .filter(|name| {
                let Some(handle) = handles.model(name) else {
                    return true;
                };
                !matches!(asset_server.load_state(handle.id()), LoadState::Loaded)
            })
            .map(|name| (*name).to_string())
            .collect();
        let colormap_loaded = matches!(
            asset_server.load_state(handles.colormap.id()),
            LoadState::Loaded
        );
        let smoke_loaded = matches!(
            asset_server.load_state(handles.smoke.id()),
            LoadState::Loaded
        );
        if pending.is_empty() && colormap_loaded && smoke_loaded {
            break;
        }
    }

    assert!(
        pending.is_empty(),
        "every GLB scene loads through the asset pipeline, still pending: {pending:?}"
    );

    let asset_server = app.world().resource::<AssetServer>();
    assert!(
        matches!(
            asset_server.load_state(handles.smoke.id()),
            LoadState::Loaded
        ),
        "the smoke sprite loads through the image pipeline: state = {:?}",
        asset_server.load_state(handles.smoke.id())
    );
    assert!(
        matches!(
            asset_server.load_state(handles.colormap.id()),
            LoadState::Loaded
        ),
        "the shared colormap atlas loads through the image pipeline"
    );

    let images = app.world().resource::<Assets<Image>>();
    let colormap = images
        .get(&handles.colormap)
        .expect("the loaded atlas is in Assets<Image>");
    assert!(
        colormap.width() > 0 && colormap.height() > 0,
        "the atlas decodes to a non-empty image: {}x{}",
        colormap.width(),
        colormap.height()
    );
    let smoke = images
        .get(&handles.smoke)
        .expect("the loaded smoke sprite is in Assets<Image>");
    assert!(
        smoke.width() > 0 && smoke.height() > 0,
        "the smoke sprite decodes to a non-empty image: {}x{}",
        smoke.width(),
        smoke.height()
    );
}
