#!/usr/bin/env bash
# Bookself - run everything CI runs (macOS / Linux).
#   ./scripts/test.sh
#   ./scripts/test.sh --quick    # skip clippy (faster inner loop)
set -euo pipefail
cd "$(dirname "$0")/.."

step() {
  echo
  echo "== $1"
  shift
  "$@"
}

if [ "${1:-}" != "--quick" ]; then
  step "cargo fmt --check" cargo fmt --all -- --check
  step "cargo clippy" cargo clippy --all-targets --all-features -- -D warnings
fi

step "cargo test" cargo test --all-features
step "cargo test --doc" cargo test --doc

echo
echo "All checks passed."
