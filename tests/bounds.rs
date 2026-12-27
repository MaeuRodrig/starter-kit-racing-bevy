//! §4.2 measurement pin (plan §5 M1 S7): the `Tuning` chassis and wheel measurements equal the
//! bounds read from `assets/models/vehicle-truck-yellow.glb` times the 0.5 vehicle root scale
//! (`nodes/root_scale = 0.5` in every `vehicle-*.glb.import`). The GLB is parsed here with a small
//! JSON reader so the measurement stays reproducible from the shipped asset.

use std::path::Path;

use starter_kit_racing::config::Tuning;
use starter_kit_racing::gfx::assets::{VEHICLE_ROOT_SCALE, model_path};
use starter_kit_racing::math::Vec3;

/// Minimal JSON value for reading the glTF JSON chunk.
#[derive(Debug, Clone)]
enum Json {
    Null,
    Bool,
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(entries) => entries.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn index(&self, index: usize) -> Option<&Json> {
        match self {
            Json::Arr(items) => items.get(index),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Json::Num(value) => Some(*value),
            _ => None,
        }
    }

    fn text(&self) -> Option<&str> {
        match self {
            Json::Str(value) => Some(value),
            _ => None,
        }
    }
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> JsonReader<'a> {
    fn skip_ws(&mut self) {
        while self.at < self.bytes.len() && self.bytes[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.at).copied()
    }

    fn expect(&mut self, byte: u8) {
        self.skip_ws();
        assert_eq!(
            self.bytes.get(self.at).copied(),
            Some(byte),
            "expected {:?} at byte {}",
            byte as char,
            self.at
        );
        self.at += 1;
    }

    fn value(&mut self) -> Json {
        match self.peek().expect("a JSON value") {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Json::Str(self.string()),
            b't' => {
                self.literal(b"true");
                Json::Bool
            }
            b'f' => {
                self.literal(b"false");
                Json::Bool
            }
            b'n' => {
                self.literal(b"null");
                Json::Null
            }
            _ => Json::Num(self.number()),
        }
    }

    fn literal(&mut self, word: &[u8]) {
        self.skip_ws();
        assert_eq!(&self.bytes[self.at..self.at + word.len()], word);
        self.at += word.len();
    }

    fn string(&mut self) -> String {
        self.expect(b'"');
        let start = self.at;
        while self.bytes[self.at] != b'"' {
            self.at += 1;
        }
        let text = String::from_utf8_lossy(&self.bytes[start..self.at]).into_owned();
        self.at += 1;
        text
    }

    fn number(&mut self) -> f64 {
        self.skip_ws();
        let start = self.at;
        while self.at < self.bytes.len()
            && matches!(
                self.bytes[self.at],
                b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
            )
        {
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).expect("number text");
        text.parse()
            .unwrap_or_else(|_| panic!("invalid number {text:?}"))
    }

    fn object(&mut self) -> Json {
        self.expect(b'{');
        let mut entries = Vec::new();
        loop {
            if self.peek() == Some(b'}') {
                self.at += 1;
                return Json::Obj(entries);
            }
            let key = self.string();
            self.expect(b':');
            let value = self.value();
            entries.push((key, value));
            if self.peek() == Some(b',') {
                self.at += 1;
            }
        }
    }

    fn array(&mut self) -> Json {
        self.expect(b'[');
        let mut items = Vec::new();
        loop {
            if self.peek() == Some(b']') {
                self.at += 1;
                return Json::Arr(items);
            }
            items.push(self.value());
            if self.peek() == Some(b',') {
                self.at += 1;
            }
        }
    }
}

/// glTF JSON chunk of a GLB file (chunk type `JSON`, 0x4E4F534A).
fn glb_json(path: &str) -> Json {
    let asset = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join(path);
    let data = std::fs::read(&asset).unwrap_or_else(|error| panic!("read {asset:?}: {error}"));
    assert_eq!(&data[..4], b"glTF");
    let chunk_len = u32::from_le_bytes([data[12], data[13], data[14], data[15]]) as usize;
    let chunk_type = u32::from_le_bytes([data[16], data[17], data[18], data[19]]);
    assert_eq!(chunk_type, 0x4E4F534A, "first GLB chunk is JSON");
    let json_bytes = &data[20..20 + chunk_len];
    let mut reader = JsonReader {
        bytes: json_bytes,
        at: 0,
    };
    reader.value()
}

fn vec3(value: &Json) -> Vec3 {
    Vec3::new(
        value.index(0).and_then(Json::number).expect("x") as f32,
        value.index(1).and_then(Json::number).expect("y") as f32,
        value.index(2).and_then(Json::number).expect("z") as f32,
    )
}

/// Root-space bounds of the mesh of the named glTF node: accessor min/max plus node translation.
fn node_bounds(json: &Json, node_name: &str) -> (Vec3, Vec3) {
    let nodes = json.get("nodes").expect("nodes");
    let meshes = json.get("meshes").expect("meshes");
    let accessors = json.get("accessors").expect("accessors");

    let mut found = None;
    for index in 0..64 {
        let Some(node) = nodes.index(index) else {
            break;
        };
        if node.get("name").and_then(Json::text) == Some(node_name) {
            found = Some(node);
            break;
        }
    }
    let node = found.unwrap_or_else(|| panic!("node {node_name} exists in the GLB"));
    let mesh_index = node.get("mesh").and_then(Json::number).expect("mesh") as usize;
    let mesh = meshes.index(mesh_index).expect("mesh entry");
    let primitive = mesh
        .get("primitives")
        .and_then(|p| p.index(0))
        .expect("primitive");
    let position = primitive
        .get("attributes")
        .and_then(|a| a.get("POSITION"))
        .and_then(Json::number)
        .expect("POSITION accessor") as usize;
    let accessor = accessors.index(position).expect("accessor entry");
    let translation = node.get("translation").map(vec3).unwrap_or(Vec3::ZERO);
    (
        vec3(accessor.get("min").expect("accessor min")) + translation,
        vec3(accessor.get("max").expect("accessor max")) + translation,
    )
}

#[test]
fn tuning_chassis_and_wheel_values_equal_the_measured_truck_bounds() {
    let tuning = Tuning::default();
    let json = glb_json(&model_path("vehicle-truck-yellow"));

    let (body_min, body_max) = node_bounds(&json, "body");
    let body_center = (body_min + body_max) * 0.5 * VEHICLE_ROOT_SCALE;
    let body_half = (body_max - body_min) * 0.5 * VEHICLE_ROOT_SCALE;
    assert!(
        (tuning.chassis_half_extents - body_half).length() < 1e-3,
        "chassis half extents = measured body bounds x 0.5: expected {body_half:?}, got {:?}",
        tuning.chassis_half_extents
    );
    assert!(
        (tuning.chassis_center_y - body_center.y).abs() < 1e-3,
        "chassis centre y = measured body centre x 0.5: expected {}, got {}",
        body_center.y,
        tuning.chassis_center_y
    );

    let (front_min, front_max) = node_bounds(&json, "wheel-front-left");
    let front_center = (front_min + front_max) * 0.5 * VEHICLE_ROOT_SCALE;
    let front_radius = (front_max.y - front_min.y) * 0.5 * VEHICLE_ROOT_SCALE;
    assert!(
        (tuning.wheel_radius - front_radius).abs() < 1e-3,
        "wheel radius = measured wheel bounds x 0.5: expected {front_radius}, got {}",
        tuning.wheel_radius
    );
    assert!(
        (tuning.wheel_mount_front - front_center).length() < 1e-3,
        "front-left mount = measured wheel centre x 0.5: expected {front_center:?}, got {:?}",
        tuning.wheel_mount_front
    );

    let (back_min, back_max) = node_bounds(&json, "wheel-back-left");
    let back_center = (back_min + back_max) * 0.5 * VEHICLE_ROOT_SCALE;
    assert!(
        (tuning.wheel_mount_back - back_center).length() < 1e-3,
        "back-left mount = measured wheel centre x 0.5: expected {back_center:?}, got {:?}",
        tuning.wheel_mount_back
    );
    let back_radius = (back_max.y - back_min.y) * 0.5 * VEHICLE_ROOT_SCALE;
    assert!(
        (tuning.wheel_radius - back_radius).abs() < 1e-3,
        "front and back wheels share one radius"
    );

    // The measured numbers the plan §4.2 table carries for the M5 suspension controller.
    assert!((tuning.wheel_radius - 0.15).abs() < 1e-3);
    assert!((tuning.chassis_center_y - 0.4875).abs() < 1e-3);
}
