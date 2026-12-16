#!/usr/bin/env bash
# Launch Fate of the Future (Veldris) - Forge Engine Milestone 1 on Linux (Vulkan) or macOS (Metal)
# Starts the native 3D Client + Live AI Agent Bus on tcp://127.0.0.1:7777
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if ! command -v cargo >/dev/null 2>&1; then
  echo "Rust/cargo not found. Install from https://rustup.rs/ then re-run this script." >&2
  exit 1
fi

OS_NAME="$(uname -s)"
echo "Launching Fate of the Future (Veldris) - Forge Engine Milestone 1 on ${OS_NAME}..."
cd "${SCRIPT_DIR}/engine"
cargo run -p client_app
