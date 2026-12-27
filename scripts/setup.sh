#!/usr/bin/env bash
# Bookself - developer setup for macOS / Linux.
#   ./scripts/setup.sh
set -euo pipefail
cd "$(dirname "$0")/.."

say() { echo; echo "== $1"; }

say "Rust toolchain"
if ! command -v cargo >/dev/null 2>&1; then
  echo "   cargo not found."
  echo "   Install Rust with:  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
  echo "   Then restart your shell and run this script again."
  exit 1
fi
echo "   $(cargo --version)"

say "Rust components"
if command -v rustup >/dev/null 2>&1; then
  rustup component add rustfmt clippy
else
  echo "   rustup not found - assuming rustfmt/clippy are provided by your distro."
fi

say "Linux system packages (only needed for the desktop UI in Phase 2)"
if [[ "$(uname)" == "Linux" ]]; then
  missing=""
  command -v pkg-config >/dev/null 2>&1 || missing="$missing pkg-config"
  pkg-config --exists libxkbcommon 2>/dev/null || missing="$missing libxkbcommon-dev"
  if [[ -n "$missing" ]]; then
    echo "   For an egui window you may need:$missing"
    echo "   Debian/Ubuntu: sudo apt install -y build-essential pkg-config libxkbcommon-dev libwayland-dev libxrandr-dev libxi-dev libgl1-mesa-dev"
  else
    echo "   Looks fine."
  fi
else
  echo "   Not Linux - nothing to do (Xcode command line tools are enough on macOS)."
fi

say "Build"
cargo build --workspace

say "Tests"
cargo test --workspace --quiet

echo
echo "Ready. Useful commands:"
echo "   cargo test            # engine tests"
echo "   ./scripts/test.sh     # fmt + clippy + tests (what CI runs)"
echo "   cargo run -p bookself-app   # desktop app (Phase 2)"
