//! Boundary checks (plan §5): no old engine or second-backend names may appear in compiled paths.
//!
//! - `bevy` must not appear anywhere in `src/` (including comments).
//! - Backend crate names (`rapier3d`, `oxijolt`) may appear only in `src/physics/rapier.rs`;
//!   the old `src/physics/avian.rs` backend is deleted and not allowed.

use std::fs;
use std::path::{Path, PathBuf};

const BACKEND_NAMES: [&str; 2] = ["rapier3d", "oxijolt"];
const RAPIER_BACKEND: &str = "physics/rapier.rs";

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read directory") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            files_under(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn relative_path(src: &Path, file: &Path) -> String {
    file.strip_prefix(src)
        .expect("file is under src/")
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn bevy_never_appears_in_src() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    files_under(&src, &mut files);
    assert!(!files.is_empty(), "src/ has no files: {src:?}");

    let mut violations = Vec::new();
    for file in files {
        let relative = relative_path(&src, &file);
        let text = fs::read_to_string(&file).expect("read source file");
        for (index, line) in text.lines().enumerate() {
            if line.contains("bevy") {
                violations.push(format!("src/{relative}:{}: bevy", index + 1));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "bevy leaked into src/: {violations:#?}"
    );
}

#[test]
fn backend_names_stay_inside_the_rapier_backend_file() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    files_under(&src, &mut files);
    assert!(!files.is_empty(), "src/ has no files: {src:?}");

    let mut violations = Vec::new();
    for file in files {
        let relative = relative_path(&src, &file);
        if relative == RAPIER_BACKEND {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source file");
        for (index, line) in text.lines().enumerate() {
            for needle in BACKEND_NAMES {
                if line.contains(needle) {
                    violations.push(format!("src/{relative}:{}: {needle}", index + 1));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "backend engine names leaked outside src/physics/rapier.rs: {violations:#?}"
    );

    let avian = src.join("physics/avian.rs");
    assert!(
        !avian.exists(),
        "src/physics/avian.rs must be deleted: single backend rapier only"
    );
}
