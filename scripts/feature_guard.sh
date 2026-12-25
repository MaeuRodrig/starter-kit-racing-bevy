#!/usr/bin/env bash
# Feature-guard check (plan §5 M0 acceptance, §6): a build with zero or with two physics backends
# must fail, and the failure must carry the contract's compile_error! message.
#
# Usage: scripts/feature_guard.sh
set -euo pipefail

cd "$(dirname "$0")/.."

# Reuses the normal target directory so the shared dependency graph is not rebuilt.
check_fails_with() {
  local label="$1" expected="$2"
  shift 2

  local output status
  set +e
  output=$(cargo check --quiet "$@" 2>&1)
  status=$?
  set -e

  if [ "$status" -eq 0 ]; then
    echo "FAIL ($label): 'cargo check $*' succeeded, expected a compile_error!" >&2
    return 1
  fi
  if ! grep -qF "$expected" <<<"$output"; then
    echo "FAIL ($label): failure does not carry the expected message: $expected" >&2
    echo "$output" >&2
    return 1
  fi
  echo "OK ($label): failed as expected with: $expected"
}

check_fails_with "zero backends" "no physics backend selected" --no-default-features
check_fails_with "two backends" "two physics backends selected" --features avian,rapier
echo "feature guards OK"
