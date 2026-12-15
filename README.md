# Project Mythos & Forge Engine

An **open-source, AI-Agent-Native 3D Engine** (`engine/`, MIT Licensed) paired with a **high-fantasy open-world PvP MMORPG** (`game_data/` & design docs, All Rights Reserved).

## Ownership & Licensing Split
- **Engine (`engine/`):** Open-source under [LICENSE-ENGINE-MIT.txt](LICENSE-ENGINE-MIT.txt).
- **Game Content (`game_data/`, `DESIGN.md`, lore, books, world maps, classes, art):** Proprietary — All Rights Reserved under [game_data/PROPRIETARY_LICENSE.txt](game_data/PROPRIETARY_LICENSE.txt).

## Key Design & Architecture Documents
- [DESIGN.md](DESIGN.md) — Master MMORPG design blueprint (10 Castles & Cities, 9 Races, ~50 Race-Named Classes, L2 Flag/Karma, Last Kingdom Uniforms/Mining, 3-Day Stat Reset Quest, Physical Safes & Stealth Heists, 5,000-Year Lore & ~1,000 Books, 3 Tavern Multiplayer Mini-Games, Zero Pay-to-Win).
- [ENGINE_ARCHITECTURE.md](ENGINE_ARCHITECTURE.md) — Custom Rust 3D Engine & AI-Agent-Native Bus architecture.

## Running Milestone 1 (Windows, Linux & macOS)

All 6 crates run natively on **Windows (DX12/Vulkan)**, **Linux (Vulkan — X11/Wayland)**, and **macOS (Metal)**:

* **Windows (PowerShell):**
  ```powershell
  .\run_milestone1.ps1
  ```
* **Linux & macOS (Bash):**
  ```bash
  chmod +x run_milestone1.sh
  ./run_milestone1.sh
  ```
  *(On Ubuntu/Debian Linux, install windowing/Vulkan dev headers once: `sudo apt-get install -y pkg-config libx11-dev libxkbcommon-dev libwayland-dev libvulkan-dev libasound2-dev`)*
* **Automated 3-OS CI:** Pushing this repository to GitHub triggers [.github/workflows/ci.yml](.github/workflows/ci.yml) to compile and test every crate automatically on **Windows, Ubuntu Linux, and macOS**.

### Controls
| Key | Action |
|---|---|
| `W / A / S / D` | Move character |
| `Arrow Keys` | Rotate 3D camera (yaw / pitch) |
| `V` | Toggle **Third-Person ↔ First-Person** view |
| `M` | Equip / unequip **Miner's Outfit** |
| `E` | Mine ore *(requires Miner's Outfit)* |
| `T` | Advance world clock +2 hours *(test dynamic Day/Night & NPC schedules)* |
| `G` | Deposit 250,000g into the **Guild Treasury Physical Safe** *(watch its 3D footprint expand)* |

### Connecting AI Agents to the Live Engine (`tcp://127.0.0.1:7777`)
Send newline-delimited JSON requests over TCP to inspect telemetry, spawn entities, step headless simulations, publish Pub/Sub messages to peer agents, or read/write the Shared Blackboard:

```json
{"request_id":"1","agent_id":"world_builder","command":{"op":"GetTelemetry"}}
{"request_id":"2","agent_id":"world_builder","command":{"op":"SetTimeOfDay","args":{"hour":22.5}}}
{"request_id":"3","agent_id":"world_builder","command":{"op":"PublishTopic","args":{"topic":"world.layout","payload":{"status":"tavern_ready"}}}}
```
