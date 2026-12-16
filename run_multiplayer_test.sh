#!/usr/bin/env bash
# Launch a Fate of the Future (Veldris) $0 Local Multi-Zone MMO Test on Linux (Vulkan) or macOS (Metal):
#   1. Authoritative Multi-Zone Server (tcp://127.0.0.1:8000) + AI Agent Bus (:7777)
#   2. Player 1 (Aldric - Fighter) + Player 2 (Vex - Mage)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}/engine"

echo "Starting Fate of the Future (Veldris) Multi-Zone MMO Test (Server :8000, AgentBus :7777)..."
cargo build --workspace
./target/debug/mmo_server &
SERVER_PID=$!
trap 'kill ${SERVER_PID} 2>/dev/null || true' EXIT

sleep 1
./target/debug/client_app --connect 127.0.0.1:8000 --name Aldric --class fighter &
./target/debug/client_app --connect 127.0.0.1:8000 --name Vex --class mage &
wait
