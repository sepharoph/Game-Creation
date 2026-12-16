# Fate of the Future & Forge Engine

**Fate of the Future** -- a **high-fantasy open-world PvP MMORPG** set in the mythic world of **Veldris** (`game_data/` & design docs, All Rights Reserved) -- paired with an **open-source, AI-Agent-Native 3D Engine** (`engine/`, MIT Licensed).

## Ownership & Licensing Split
- **Engine (`engine/`):** Open-source under [LICENSE-ENGINE-MIT.txt](LICENSE-ENGINE-MIT.txt).
- **Game Content -- Fate of the Future (`game_data/`, `DESIGN.md`, lore, books, world maps, classes, art):** Proprietary -- All Rights Reserved under [game_data/PROPRIETARY_LICENSE.txt](game_data/PROPRIETARY_LICENSE.txt).

## Key Design, Lore & Architecture Documents
- [DESIGN.md](DESIGN.md) -- Master MMORPG design blueprint for **Fate of the Future** (10 Castles & Cities, 9 Races, 50 Race-Named Classes, L2 Flag/Karma, Last Kingdom Uniforms/Mining, 3-Day Stat Reset Quest, Physical Safes & Stealth Heists, 5,000-Year Lore & ~1,000 Books, 3 Tavern Multiplayer Mini-Games, Zero Pay-to-Win).
- [CLASSES.md](CLASSES.md) -- Complete **50 Unique Race-Named Classes & Asymmetric Party Buff Bible** (50 Olympiad Heroes).
- [LORE.md](LORE.md) -- The **5,000-Year Chronicle of Veldris** (the mythic world of *Fate of the Future* -- 5 Ages, 10 Castles, Expansion hooks, Statues & Landmarks).
- [game_data/books/starter_lore_books.json](game_data/books/starter_lore_books.json) -- Starter Skyrim-style collectible Lore Books database.
- [ENGINE_ARCHITECTURE.md](ENGINE_ARCHITECTURE.md) -- Hybrid Unreal Engine 5 Photorealistic Client + Custom Rust MMO & AI-Agent-Native Bus architecture.
- [ue5_client/UE5_QUICKSTART.md](ue5_client/UE5_QUICKSTART.md) -- Unreal Engine 5 photorealistic client quickstart for **Fate of the Future**.

## Running Milestone 2 ($0 Local Multi-Zone Multiplayer + 1,000-Bot Stress Test)

All 7 crates run natively on **Windows (DX12/Vulkan)**, **Linux (Vulkan — X11/Wayland)**, and **macOS (Metal)**:

* **Live 2-Player Local Multi-Zone MMO Test ($0 — Server + Fighter Window + Mage Window):**
  * Windows: `.\run_multiplayer_test.ps1`
  * Linux / macOS: `chmod +x run_multiplayer_test.sh && ./run_multiplayer_test.sh`
* **Standalone Single-Player + Live AI Agent Bus (`:7777`):**
  * Windows: `.\run_milestone1.ps1`
  * Linux / macOS: `chmod +x run_milestone1.sh && ./run_milestone1.sh`
* **$0 Local Headless Bot-Swarm Stress Benchmark (Test 1,000+ Simulated Players):**
  ```powershell
  cd engine
  cargo run --release -p net_mmo --bin bot_stress -- 1000 60
  ```
  *(On Ubuntu/Debian Linux, install windowing/Vulkan dev headers once: `sudo apt-get install -y pkg-config libx11-dev libxkbcommon-dev libwayland-dev libvulkan-dev libasound2-dev`)*
* **Automated 3-OS CI:** Pushing this repository to GitHub triggers [.github/workflows/ci.yml](.github/workflows/ci.yml) to compile and test every crate automatically on **Windows, Ubuntu Linux, and macOS**.

### Controls
| Input | Action |
|---|---|
| `W / A / S / D` | Move across rolling 3D highland terrain |
| `Right-Click Drag` *(or Arrow Keys)* | Smooth 3D Mouse-Look |
| `Mouse Wheel` *(or `V`)* | Smooth zoom / toggle **Third-Person ↔ First-Person** |
| `1` | Cast Starter Skill (**Basic Fighter Strike** or **Basic Mage Bolt**) — blocked in Valenford Safe Town; triggers **Purple Flag / Red PK Karma** outside the red Zone Border pillars |
| `M` | Equip / unequip **Miner's Outfit** *(+35% PvP vulnerability while out of Combat Armor!)* |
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
