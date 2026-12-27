#!/usr/bin/env bash
# Feature-guard check (plan §5, §7): the single `rapier` physics backend is the default; a build
# with zero backends must fail and carry the contract's compile_error! message, while the default
# build and the explicit `rapier` feature must succeed.
#
# Usage: scripts/feature_guard.sh
set -euo pipefail

cd "$(dirname "$0")/.."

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

check_succeeds() {
  local label="$1"
  shift

  if cargo check --quiet "$@"; then
    echo "OK ($label): cargo check --quiet $* succeeded"
  else
    echo "FAIL ($label): cargo check --quiet $* failed" >&2
    return 1
  fi
}

check_fails_with "zero backends" "no physics backend selected" --no-default-features
check_succeeds "default features"
check_succeeds "rapier feature" --features rapier
echo "feature guards OK"
