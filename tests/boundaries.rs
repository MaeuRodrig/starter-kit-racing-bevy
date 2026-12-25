//! Boundary check (plan §6): no engine crate name may appear in `src/` outside its backend file.
//!
//! Rust equivalent of the CI grep check
//! `grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs"`.

use std::fs;
use std::path::{Path, PathBuf};

const FORBIDDEN: [&str; 2] = ["avian3d", "bevy_rapier3d"];
const ALLOWED_FILES: [&str; 2] = ["physics/avian.rs", "physics/rapier.rs"];

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src directory") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn engine_crate_names_stay_inside_backend_files() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_sources(&src, &mut files);
    assert!(!files.is_empty(), "src/ has no Rust sources: {src:?}");

    let mut violations = Vec::new();
    for file in files {
        let relative = file
            .strip_prefix(&src)
            .expect("file is under src/")
            .to_string_lossy()
            .replace('\\', "/");
        if ALLOWED_FILES.contains(&relative.as_str()) {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source file");
        for (index, line) in text.lines().enumerate() {
            for needle in FORBIDDEN {
                if line.contains(needle) {
                    violations.push(format!("src/{relative}:{}: {needle}", index + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "engine crate names leaked outside src/physics/<backend>.rs: {violations:#?}"
    );
}
