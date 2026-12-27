//! R9 cleanup/validation locks: the removed Bevy-era sources and stale dependency stay gone, the
//! CI matrix keeps its L1 repeatability step, and the docs keep matching the code constants.

use std::fs;
use std::path::Path;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn readme_touch_controls_match_code_constants() {
    let readme = fs::read_to_string(root().join("README.md")).expect("README.md exists");
    let controls = readme
        .split("## Controls")
        .nth(1)
        .expect("README has a Controls section")
        .split("## Physics")
        .next()
        .expect("README has a Physics section");
    assert!(controls.contains("deadzone 0.15"), "{controls}");
    assert!(!controls.contains("deadzone 0.5, 40 px"), "{controls}");
    assert!(controls.contains("40 px"));
    assert!(controls.contains("Two-finger tap"));
    assert!(readme.contains("**No shadow maps**"));
    assert!(readme.contains("scripts/ci_matrix.sh"));
}

#[test]
fn removed_dependency_and_lint_allowance_stay_gone() {
    let cargo = fs::read_to_string(root().join("Cargo.toml")).expect("Cargo.toml exists");
    assert!(!cargo.contains("\nsymphonia ="));
    assert!(!cargo.contains("unused_dependencies"));
    assert!(!cargo.contains("[lints"));
    let lock = fs::read_to_string(root().join("Cargo.lock")).expect("Cargo.lock exists");
    assert!(!lock.contains("name = \"symphonia"));
    assert!(!lock.contains("name = \"bevy"));
    assert!(!lock.contains("name = \"avian3d"));
    assert!(!lock.contains("name = \"oxijolt"));
}

#[test]
fn legacy_trees_are_gone_and_ci_runs_repeatability_step() {
    assert!(!root().join("legacy").exists());
    assert!(!root().join("tests/legacy").exists());
    let ci = fs::read_to_string(root().join("scripts/ci_matrix.sh"))
        .expect("scripts/ci_matrix.sh exists");
    assert!(ci.contains("cargo test --test repeatability"));
}

#[test]
fn superseded_and_status_markers_are_present() {
    let bevy = fs::read_to_string(root().join("docs/bevy-port-plan.md"))
        .expect("docs/bevy-port-plan.md exists");
    assert!(bevy.contains("Superseded by"));
    let plan = fs::read_to_string(root().join("docs/macroquad-port-plan.md"))
        .expect("docs/macroquad-port-plan.md exists");
    assert!(!plan.contains("Status: plan only"));
    assert!(plan.contains("Status: implemented through"));
}
