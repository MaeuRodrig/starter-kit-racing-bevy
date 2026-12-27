#!/usr/bin/env bash
# CI matrix (plan §5, §7): single physics backend (`rapier`, default) shared suite, clippy, fmt,
# the boundary grep and the feature guards. Every step must pass; the script stops at the first
# failure.
#
# Usage: scripts/ci_matrix.sh
set -euo pipefail

cd "$(dirname "$0")/.."

echo "== cargo test"
cargo test

echo "== cargo clippy --all-targets -- -D warnings"
cargo clippy --all-targets -- -D warnings

echo "== L1 repeatability (scripted scenario run twice in one process, state bits equal)"
cargo test --test repeatability

echo "== cargo fmt --check"
cargo fmt --check

echo "== boundary grep (no old engine in src; backend names only in src/physics/rapier.rs)"
if grep -rnE "bevy" src; then
  echo "FAIL: an old engine name appears in src/" >&2
  exit 1
fi
echo "OK: no old engine name in src/"

if grep -rnE "rapier3d|oxijolt" src | grep -vE "^src/physics/rapier\.rs"; then
  echo "FAIL: a backend engine name leaked outside src/physics/rapier.rs" >&2
  exit 1
fi
echo "OK: no backend engine name outside src/physics/rapier.rs"

echo "== feature guards"
bash scripts/feature_guard.sh

echo "ci matrix OK"
