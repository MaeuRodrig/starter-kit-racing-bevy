#!/usr/bin/env bash
# CI matrix (plan §6): both physics backends run the shared suite, plus clippy, fmt, the boundary
# check and the feature guards. Every step must pass; the script stops at the first failure.
#
# Usage: scripts/ci_matrix.sh
set -euo pipefail

cd "$(dirname "$0")/.."

echo "== cargo test (avian, default features)"
cargo test

echo "== cargo test --no-default-features --features rapier"
cargo test --no-default-features --features rapier

echo "== cargo clippy (avian)"
cargo clippy --all-targets -- -D warnings

echo "== cargo clippy (rapier)"
cargo clippy --all-targets --no-default-features --features rapier -- -D warnings

echo "== cargo fmt --check"
cargo fmt --check

echo "== boundary grep (engine crate names only in src/physics/<backend>.rs)"
if grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs" >/dev/null; then
  echo "FAIL: an engine crate name leaked outside src/physics/<backend>.rs" >&2
  grep -rnE "avian3d|bevy_rapier3d" src | grep -vE "^src/physics/(avian|rapier)\.rs" >&2
  exit 1
fi
echo "OK: no engine crate name outside src/physics/<backend>.rs"

echo "== feature guards"
bash scripts/feature_guard.sh

echo "ci matrix OK"
