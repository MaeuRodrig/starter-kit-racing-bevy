//! Headless asset and renderer-data tests (plan §4 R3, §5): the pure CPU glTF parse stage decodes
//! all 13 GLBs, asserts node names/bounds/atlas/root scale, decodes the PNG assets, and the pure
//! mesh packing/splitting stage keeps every chunk below macroquad's per-draw-call geometry capacity. No graphics context is
//! touched here; GPU upload is only reached at runtime by `src/main.rs`.

use std::path::{Path, PathBuf};

use starter_kit_racing::config::Tuning;
use starter_kit_racing::gfx::assets::{
    AUDIO_SAMPLES, COLORMAP_PATH, COLORMAP_URI, MODEL_NAMES, ModelLibrary,
    REFERENCE_COLLISION_MODELS, SMOKE_PATH, VEHICLE_ROOT_SCALE, audio_path, decode_png_rgba,
    model_path, reference_collision_path, root_scale_for,
};
use starter_kit_racing::gfx::gltf::TextureSource;
use starter_kit_racing::gfx::mesh::{
    DRAW_CALL_INDEX_CAPACITY, DRAW_CALL_VERTEX_CAPACITY, MeshData, ground_plane_mesh,
    split_mesh_for_draw_calls,
};
use starter_kit_racing::gfx::shader::{
    AMBIENT_COLOR, BACKGROUND_COLOR, LIT_FRAGMENT, LIT_VERTEX, SUN_COLOR, SUN_DIRECTION,
    UNLIT_FRAGMENT, UNLIT_VERTEX,
};
use starter_kit_racing::math::Vec3;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
const GLB_SIGNATURE: [u8; 4] = *b"glTF";
/// Image uri every GLB declares; the loader substitutes the shared atlas for it.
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

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1e-3,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_vec3_close(actual: Vec3, expected: Vec3, what: &str) {
    assert!(
        (actual - expected).length() < 1e-3,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn asset_inventory_keeps_the_godot_layout_and_every_model_shares_the_colormap() {
    assert_eq!(MODEL_NAMES.len(), 13, "all 13 GLB models are listed");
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

#[test]
fn png_assets_decode_without_a_graphics_context() {
    let root = assets_root();
    let (width, height, pixels) =
        decode_png_rgba(&root.join(COLORMAP_PATH)).expect("the colormap atlas decodes");
    assert_eq!((width, height), (512, 512), "colormap.png is 512x512");
    assert_eq!(
        pixels.len(),
        (width * height * 4) as usize,
        "colormap atlas is RGBA8"
    );

    let (smoke_width, smoke_height, smoke_pixels) =
        decode_png_rgba(&root.join(SMOKE_PATH)).expect("the smoke sprite decodes");
    assert!(
        smoke_width > 0 && smoke_height > 0,
        "smoke sprite is a non-empty image: {smoke_width}x{smoke_height}"
    );
    assert_eq!(
        (smoke_width, smoke_height),
        (256, 256),
        "smoke.png is 256x256"
    );
    assert_eq!(
        smoke_pixels.len(),
        (smoke_width * smoke_height * 4) as usize,
        "smoke sprite is RGBA8"
    );
}

#[test]
fn model_library_parses_all_13_glbs_with_node_names_bounds_atlas_and_root_scale() {
    let library = ModelLibrary::load(&assets_root()).expect("all 13 GLBs parse");
    assert_eq!(
        library.len(),
        MODEL_NAMES.len(),
        "one parsed model per copied GLB"
    );
    assert!(!library.is_empty());
    assert!(
        library.model("missing").is_none(),
        "unknown model name has no entry"
    );

    let tuning = Tuning::default();
    // Golden model bounds from the assets (node transforms applied, before root scale).
    let golden_bounds: [(&str, [f32; 3], [f32; 3]); 13] = [
        ("decoration-empty", [-5.1636, 0.0, -5.0], [5.0, 4.9384, 5.0]),
        ("decoration-forest", [-5.0, 0.0, -5.0], [5.0, 5.3294, 5.0]),
        ("decoration-tents", [-5.0, 0.0, -5.0], [5.0, 4.2001, 5.0]),
        ("track-bump", [-1.69, 0.0, -1.69], [1.69, 0.5869, 1.69]),
        ("track-corner", [-5.0, 0.0, -5.0], [5.0562, 4.9384, 5.0]),
        ("track-finish", [-7.0173, 0.0, -5.0], [7.0173, 7.0173, 5.0]),
        ("track-straight", [-5.0, 0.0, -5.0], [5.0, 0.75, 5.0]),
        ("track-tents", [-5.0, 0.0, -5.0], [5.0, 4.2001, 5.0]),
        (
            "vehicle-motorcycle",
            [-0.545, 0.0, -1.1175],
            [0.545, 1.266, 1.3175],
        ),
        (
            "vehicle-truck-green",
            [-0.75, 0.0, -1.4029],
            [0.75, 1.4, 1.5],
        ),
        ("vehicle-truck-purple", [-0.75, 0.0, -1.4], [0.75, 1.3, 1.4]),
        ("vehicle-truck-red", [-0.75, 0.0, -1.4], [0.75, 1.3, 1.4]),
        (
            "vehicle-truck-yellow",
            [-0.75, 0.0, -1.4],
            [0.75, 1.55, 1.4],
        ),
    ];

    for name in MODEL_NAMES {
        let model = library.model(name).expect("model entry exists");
        let gltf = &model.gltf;
        assert_eq!(model.name, name);
        let expected_scale = if name.starts_with("vehicle-") {
            0.5
        } else {
            1.0
        };
        assert_eq!(gltf.root_scale, expected_scale, "{name} root_scale");
        assert_eq!(model.root_scale, expected_scale, "{name} model root_scale");
        assert_eq!(
            root_scale_for(name),
            expected_scale,
            "{name} root_scale helper"
        );
        assert!(
            gltf.uses_shared_colormap(),
            "{name} uses the shared colormap atlas"
        );
        assert_eq!(
            gltf.textures,
            vec![TextureSource::SharedColormap],
            "{name} replaces its per-GLB texture with the shared atlas"
        );

        let expected_names: Vec<&str> = match name {
            "vehicle-truck-green"
            | "vehicle-truck-purple"
            | "vehicle-truck-red"
            | "vehicle-truck-yellow" => vec![
                "underside",
                "wheel-back-left",
                "wheel-back-right",
                "wheel-front-left",
                "wheel-front-right",
                "body",
            ],
            "vehicle-motorcycle" => vec!["motorcycle", "wheel-back", "wheel-front", "body", "fork"],
            other => vec![other],
        };
        let actual_names: Vec<&str> = gltf
            .nodes
            .iter()
            .filter_map(|node| node.name.as_deref())
            .collect();
        assert_eq!(
            actual_names.len(),
            expected_names.len(),
            "{name} node count"
        );
        for expected in &expected_names {
            assert!(
                gltf.node(expected).is_some(),
                "{name} retains GLB node name {expected}"
            );
        }
        for expected in &expected_names {
            let node = gltf.node(expected).expect("node looked up above");
            if node.mesh.is_some() {
                assert!(
                    node.bounds.is_some(),
                    "{name} node {expected} carries mesh bounds"
                );
            } else {
                assert!(
                    node.bounds.is_none(),
                    "{name} hierarchy node {expected} has no own mesh bounds"
                );
            }
        }

        assert!(!gltf.meshes.is_empty(), "{name} has at least one mesh");
        for mesh in &gltf.meshes {
            assert!(!mesh.positions.is_empty(), "{name} mesh has vertices");
            assert_eq!(
                mesh.uvs.len(),
                mesh.positions.len(),
                "{name} UVs align with positions"
            );
            assert_eq!(
                mesh.normals.len(),
                mesh.positions.len(),
                "{name} normals align with positions"
            );
            assert_eq!(
                mesh.colors.len(),
                mesh.positions.len(),
                "{name} colors align with positions"
            );
            assert!(
                mesh.indices.len().is_multiple_of(3),
                "{name} mesh indices are triangles"
            );
            assert!(
                mesh.indices
                    .iter()
                    .all(|&index| (index as usize) < mesh.positions.len()),
                "{name} indices stay in range"
            );
            assert!(
                mesh.positions.len() <= u16::MAX as usize,
                "{name} primitive fits macroquad's u16 index limit: {} vertices",
                mesh.positions.len()
            );
            assert!(
                split_mesh_for_draw_calls(mesh)
                    .expect("mesh splits into draw-call chunks")
                    .iter()
                    .all(|chunk| chunk.vertices.len() < DRAW_CALL_VERTEX_CAPACITY
                        && chunk.indices.len() < DRAW_CALL_INDEX_CAPACITY),
                "{name} chunks stay below macroquad's per-drawcall capacity"
            );
        }

        let (golden_name, min, max) = golden_bounds
            .iter()
            .find(|(model_name, _, _)| *model_name == name)
            .expect("golden bounds entry exists");
        assert_eq!(*golden_name, name);
        let bounds = gltf.bounds();
        assert_vec3_close(
            bounds.min,
            Vec3::from_array(*min),
            &format!("{name} bounds min"),
        );
        assert_vec3_close(
            bounds.max,
            Vec3::from_array(*max),
            &format!("{name} bounds max"),
        );
        let scaled = gltf.scaled_bounds();
        assert_vec3_close(
            scaled.min,
            bounds.min * gltf.root_scale,
            &format!("{name} scaled bounds min"),
        );
        assert_vec3_close(
            scaled.max,
            bounds.max * gltf.root_scale,
            &format!("{name} scaled bounds max"),
        );
    }

    // The truck measurements feed Tuning (§4.2): raw body/wheel bounds x root_scale 0.5.
    let truck = library
        .model("vehicle-truck-yellow")
        .expect("truck model")
        .gltf
        .clone();
    let body = truck
        .node("body")
        .and_then(|node| node.bounds)
        .expect("body node bounds")
        .scaled(VEHICLE_ROOT_SCALE);
    assert_vec3_close(
        body.half_extents(),
        tuning.chassis_half_extents,
        "chassis half extents = measured body bounds x 0.5",
    );
    assert_close(
        body.center().y,
        tuning.chassis_center_y,
        "chassis centre y = measured body centre x 0.5",
    );

    let front = truck
        .node("wheel-front-left")
        .and_then(|node| node.bounds)
        .expect("front wheel bounds")
        .scaled(VEHICLE_ROOT_SCALE);
    assert_vec3_close(
        front.center(),
        tuning.wheel_mount_front,
        "front wheel mount = measured centre x 0.5",
    );
    assert_close(
        front.half_extents().y,
        tuning.wheel_radius,
        "wheel radius = measured wheel bounds x 0.5",
    );

    let back = truck
        .node("wheel-back-left")
        .and_then(|node| node.bounds)
        .expect("back wheel bounds")
        .scaled(VEHICLE_ROOT_SCALE);
    assert_vec3_close(
        back.center(),
        tuning.wheel_mount_back,
        "back wheel mount = measured centre x 0.5",
    );

    // Motorcycle hierarchy: the fork is a child of the body; its world translation adds up.
    let motorcycle = library
        .model("vehicle-motorcycle")
        .expect("motorcycle model")
        .gltf
        .clone();
    let body_idx = motorcycle.node_index("body").expect("body node");
    let fork = motorcycle.node("fork").expect("fork node");
    assert_eq!(
        fork.parent,
        Some(body_idx),
        "fork node is parented to the motorcycle body"
    );
    assert_vec3_close(
        fork.world_transform.translation,
        Vec3::new(0.0, 0.2784, 0.857),
        "fork world position combines body and fork translations",
    );
}

#[test]
fn colormap_substitution_follows_the_shared_atlas_rule() {
    assert_eq!(COLORMAP_URI, "Textures/colormap.png");
    assert_eq!(
        TextureSource::from_uri("Textures/colormap.png"),
        TextureSource::SharedColormap,
        "the JS loader rule substitutes the shared atlas for this exact uri"
    );
    assert_eq!(
        TextureSource::from_uri("Textures/other.png"),
        TextureSource::External("Textures/other.png".to_owned()),
        "any other relative uri stays an external texture"
    );
}

#[test]
fn mesh_split_packs_vertices_and_subdivides_within_draw_call_capacity() {
    let positions: Vec<[f32; 3]> = (0..70_000).map(|index| [index as f32, 0.0, 0.0]).collect();
    let indices: Vec<u32> = (0..69_999).collect();
    let mesh = MeshData {
        name: Some("synthetic".to_owned()),
        uvs: vec![[0.0, 0.0]; positions.len()],
        normals: vec![[0.0, 1.0, 0.0]; positions.len()],
        colors: vec![[1.0, 0.5, 0.0, 0.25]; positions.len()],
        positions,
        indices,
    };

    let chunks = split_mesh_for_draw_calls(&mesh).expect("the mesh splits into draw-call chunks");
    assert!(
        chunks.len() >= 2,
        "a 70k-index mesh exceeds macroquad's 5000-index drawcall capacity and splits"
    );
    let mut total_indices = 0usize;
    for chunk in &chunks {
        assert!(
            !chunk.vertices.is_empty() && chunk.vertices.len() < DRAW_CALL_VERTEX_CAPACITY,
            "chunk vertex count {} stays below the drawcall vertex capacity",
            chunk.vertices.len()
        );
        assert!(
            !chunk.indices.is_empty() && chunk.indices.len() < DRAW_CALL_INDEX_CAPACITY,
            "chunk index count {} stays below the drawcall index capacity",
            chunk.indices.len()
        );
        assert!(
            chunk.indices.len().is_multiple_of(3),
            "chunk keeps whole triangles"
        );
        assert!(
            chunk
                .indices
                .iter()
                .all(|&index| (index as usize) < chunk.vertices.len()),
            "chunk indices stay inside its own vertex list"
        );
        total_indices += chunk.indices.len();
    }
    assert_eq!(total_indices, mesh.indices.len(), "no triangle is dropped");
    assert_eq!(
        chunks[0].vertices[0].position.x, 0.0,
        "first chunk keeps the first vertex"
    );
    assert_eq!(
        chunks[1].vertices[0].position.x,
        chunks[0].vertices.len() as f32,
        "second chunk rewrites vertices starting at the split boundary"
    );
    let color = chunks[0].vertices[0].color;
    assert_eq!(
        color,
        [255, 128, 0, 64],
        "f32 RGBA vertex color packs to macroquad u8 bytes"
    );

    let small = MeshData {
        name: None,
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0]],
        uvs: vec![[0.0; 2]; 2],
        normals: vec![[0.0, 1.0, 0.0]; 2],
        colors: vec![[1.0; 4]; 2],
        indices: vec![0, 1, 9],
    };
    assert!(
        split_mesh_for_draw_calls(&small).is_err(),
        "an out-of-range index is rejected before GPU upload"
    );

    let short_attributes = MeshData {
        name: None,
        positions: vec![[0.0; 3], [1.0, 0.0, 0.0]],
        uvs: vec![[0.0; 2]],
        normals: vec![[0.0, 1.0, 0.0]; 2],
        colors: vec![[1.0; 4]; 2],
        indices: vec![0, 1, 0],
    };
    assert!(
        split_mesh_for_draw_calls(&short_attributes).is_err(),
        "mismatched attribute lengths are rejected"
    );
}

#[test]
fn runtime_effect_meshes_split_below_macroquad_draw_call_capacity() {
    // Worst-case runtime meshes at the Tuning defaults: the drift ribbon has 6 vertices and 6
    // indices per segment (src/effects/drift_marks.rs) up to `drift_mark_max_segments`; the smoke
    // pool has 4 vertices and 6 indices per quad (src/effects/smoke.rs) up to `smoke_pool_size`.
    assert!(
        DRAW_CALL_VERTEX_CAPACITY - 1 <= u16::MAX as usize,
        "chunk vertex counts stay addressable by u16 indices"
    );
    let tuning = Tuning::default();

    let ribbon_vertices = tuning.drift_mark_max_segments * 6;
    let ribbon = MeshData {
        name: Some("drift-marks".to_owned()),
        positions: (0..ribbon_vertices)
            .map(|index| [index as f32, 0.0, 0.0])
            .collect(),
        uvs: vec![[0.0, 0.0]; ribbon_vertices],
        normals: vec![[0.0, 1.0, 0.0]; ribbon_vertices],
        colors: vec![[1.0, 1.0, 1.0, 0.5]; ribbon_vertices],
        indices: (0..ribbon_vertices as u32).collect(),
    };
    let ribbon_chunks =
        split_mesh_for_draw_calls(&ribbon).expect("the drift ribbon mesh splits into chunks");
    assert!(
        ribbon_chunks.len() >= 2,
        "a {} -index ribbon exceeds the {DRAW_CALL_INDEX_CAPACITY}-index drawcall capacity",
        ribbon.indices.len()
    );
    assert_eq!(
        ribbon_chunks
            .iter()
            .map(|chunk| chunk.indices.len())
            .sum::<usize>(),
        ribbon.indices.len(),
        "no ribbon triangle is dropped"
    );
    for chunk in &ribbon_chunks {
        assert!(
            chunk.vertices.len() < DRAW_CALL_VERTEX_CAPACITY
                && chunk.indices.len() < DRAW_CALL_INDEX_CAPACITY,
            "ribbon chunk {} vertices / {} indices stays below macroquad's drawcall capacity",
            chunk.vertices.len(),
            chunk.indices.len()
        );
        assert!(
            chunk.indices.len().is_multiple_of(3),
            "ribbon keeps whole triangles"
        );
        assert!(
            chunk
                .indices
                .iter()
                .all(|&index| (index as usize) < chunk.vertices.len()),
            "ribbon chunk indices stay inside its own vertex list"
        );
    }

    let smoke_vertices = tuning.smoke_pool_size * 4;
    let smoke = MeshData {
        name: Some("smoke".to_owned()),
        positions: (0..smoke_vertices)
            .map(|index| [index as f32, 0.0, 0.0])
            .collect(),
        uvs: vec![[0.0, 0.0]; smoke_vertices],
        normals: vec![[0.0, 1.0, 0.0]; smoke_vertices],
        colors: vec![[1.0, 1.0, 1.0, 0.8]; smoke_vertices],
        indices: (0..tuning.smoke_pool_size as u32)
            .flat_map(|quad| {
                let base = quad * 4;
                [base, base + 1, base + 2, base, base + 2, base + 3]
            })
            .collect(),
    };
    let smoke_chunks =
        split_mesh_for_draw_calls(&smoke).expect("the smoke quad mesh splits into chunks");
    assert!(
        smoke_chunks.len() >= 2,
        "a {} -index smoke mesh exceeds the {DRAW_CALL_INDEX_CAPACITY}-index drawcall capacity",
        smoke.indices.len()
    );
    assert_eq!(
        smoke_chunks
            .iter()
            .map(|chunk| chunk.indices.len())
            .sum::<usize>(),
        smoke.indices.len(),
        "no smoke triangle is dropped"
    );
    for chunk in &smoke_chunks {
        assert!(
            chunk.vertices.len() < DRAW_CALL_VERTEX_CAPACITY
                && chunk.indices.len() < DRAW_CALL_INDEX_CAPACITY,
            "smoke chunk {} vertices / {} indices stays below macroquad's drawcall capacity",
            chunk.vertices.len(),
            chunk.indices.len()
        );
        assert!(
            chunk
                .indices
                .iter()
                .all(|&index| (index as usize) < chunk.vertices.len()),
            "smoke chunk indices stay inside its own vertex list"
        );
    }
}

#[test]
fn ground_plane_mesh_is_a_grey_60x60_box() {
    let half_extents = Vec3::new(30.0, 0.5, 30.0);
    let color = [0.5, 0.5, 0.5, 1.0];
    let mesh = ground_plane_mesh(half_extents, color);
    assert_eq!(mesh.positions.len(), 24, "six quad faces x four vertices");
    assert_eq!(mesh.indices.len(), 36, "six quad faces x two triangles");
    assert_eq!(mesh.uvs.len(), 24);
    assert_eq!(mesh.normals.len(), 24);
    assert_eq!(mesh.colors.len(), 24);
    assert!(mesh.positions.iter().all(|position| {
        position[0].abs() <= half_extents.x
            && position[1].abs() <= half_extents.y
            && position[2].abs() <= half_extents.z
    }));
    let top_vertices: Vec<_> = mesh
        .positions
        .iter()
        .zip(mesh.normals.iter())
        .filter(|(_, normal)| normal[1] > 0.999)
        .collect();
    assert_eq!(top_vertices.len(), 4, "the top face has four vertices");
    assert!(
        top_vertices
            .iter()
            .all(|(position, _)| (position[1] - half_extents.y).abs() < 1e-6),
        "the +Y normal belongs to the top face at +half_extents.y"
    );
    assert!(
        mesh.colors
            .iter()
            .all(|vertex_color| *vertex_color == color),
        "ground vertices carry the grey lit color"
    );
    assert_eq!(
        split_mesh_for_draw_calls(&mesh)
            .expect("ground fits one chunk")
            .len(),
        1
    );
}

#[test]
fn fragment_shaders_declare_default_float_precision() {
    for (name, source) in [
        ("LIT_FRAGMENT", LIT_FRAGMENT),
        ("UNLIT_FRAGMENT", UNLIT_FRAGMENT),
    ] {
        let main_pos = source.find("void main()").expect("shader has a main");
        let precision_pos = source
            .find("precision mediump float;")
            .unwrap_or_else(|| panic!("{name} must declare a default float precision"));
        assert!(
            precision_pos < main_pos,
            "{name} precision declaration must precede main()"
        );
    }
}

#[test]
fn shader_sources_and_godot_environment_constants_are_present() {
    assert!(LIT_VERTEX.contains("attribute vec3 position"));
    assert!(LIT_VERTEX.contains("attribute vec2 texcoord"));
    assert!(LIT_VERTEX.contains("attribute vec4 color0"));
    assert!(LIT_VERTEX.contains("attribute vec4 normal"));
    assert!(LIT_VERTEX.contains("uniform mat4 Model"));
    assert!(LIT_VERTEX.contains("uniform mat4 Projection"));
    assert!(LIT_FRAGMENT.contains("uniform sampler2D Texture"));
    assert!(LIT_FRAGMENT.contains("uniform lowp vec3 light_dir"));
    assert!(LIT_FRAGMENT.contains("uniform lowp vec3 light_color"));
    assert!(LIT_FRAGMENT.contains("uniform lowp vec3 ambient_color"));
    assert!(
        !LIT_FRAGMENT.to_lowercase().contains("shadow"),
        "no shadow-map path exists in the lit shader"
    );

    assert!(UNLIT_VERTEX.contains("uniform mat4 Model"));
    assert!(UNLIT_VERTEX.contains("attribute vec4 color0"));
    assert!(UNLIT_FRAGMENT.contains("color0") || UNLIT_FRAGMENT.contains("vcolor"));
    assert!(UNLIT_FRAGMENT.contains("gl_FragColor"));

    // Godot main-environment.tres ambient/background and main.tscn Sun basis (-Z travel).
    assert_eq!(
        AMBIENT_COLOR,
        Vec3::new(0.6144546, 0.7034585, 0.81702733),
        "ambient light color from the Godot environment"
    );
    assert_eq!(
        BACKGROUND_COLOR,
        [0.6756064, 0.76438403, 0.97408944],
        "background color from the Godot environment"
    );
    assert_eq!(
        SUN_COLOR,
        Vec3::new(1.0, 1.0, 1.0),
        "Godot directional light default color"
    );
    assert_vec3_close(
        SUN_DIRECTION,
        Vec3::new(-0.582564, -0.766044, 0.271654).normalize(),
        "Sun direction from the Godot main.tscn basis",
    );
    assert_close(SUN_DIRECTION.length(), 1.0, "sun direction is unit length");
}
