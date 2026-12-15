# Engine Architecture Blueprint (Working Name: TBD)

> **Mission:** Build a **100% original, open-source, AI-Agent-Native 3D Game & MMO Engine** combining the realism and living-world simulation principles of modern open-world engines (ECS crowd routines, PBR dynamic day/night, seamless world streaming, high-FPS optimization) with authoritative multiplayer MMO networking—designed from day one for **fast, structured AI Agent-to-Engine and Agent-to-Agent communication**.

---

## 1. Core Language & Foundation (Recommended: Rust)

**Why Rust is the optimal core language for this engine:**
- **AI-Agent Velocity + Safety:** Compile-time memory safety and thread-safety catch crashes, race conditions, and MMO server security exploits immediately—allowing multiple AI agents to write engine subsystems and netcode rapidly without silent memory bugs.
- **Native Zero-GC Performance:** Predictable frame times (no garbage-collection stutters during 100+ player Castle Sieges or crowded towns).
- **Single Unified Toolchain (`cargo`):** Clean multi-crate workspace across **Windows (DX12/Vulkan)**, **Linux (Vulkan — X11/Wayland)**, and **macOS (Metal)** with automated 3-OS CI builds (`.github/workflows/ci.yml`) and effortless headless testing.
- **Clean Open-Source Ownership:** 100% MIT / Apache-2.0 ecosystem with zero engine royalties or vendor lock-in.

---

## 2. Modular Workspace Architecture (Crate Layout)

```text
engine/
├── crates/
│   ├── core_ecs/          # Cache-friendly Entity Component System (living NPCs, players, props)
│   ├── world_schema/      # Declarative plain-text JSON/TOML schemas (towns, castles, classes, ~1,000 books)
│   ├── sim_kernel/        # Deterministic headless simulation loop (combat, stats, Karma, taxes, housing, AI)
│   ├── physics_3d/        # 3D collision, high-ground raycasts, movement & weighted physics (Rapier3D)
│   ├── renderer_3d/       # PBR 3D renderer on wgpu (DX12/Vulkan/Metal), Day/Night lighting, LOD & HUD
│   ├── audio_engine/      # Seamless adaptive music crossfader (Day/Night/Biome/Stealth/Siege stems) + 3D spatial audio
│   ├── net_mmo/           # Authoritative multi-zone server, spatial interest management & siege culling
│   ├── agent_bus/         # AI-Agent-Native I/O protocol (JSON-RPC / IPC / WebSocket / MCP + Pub/Sub Blackboard)
│   └── client_app/        # Playable 3D client (toggleable 1st/3rd-person camera, UI, input)
└── game_data/             # Proprietary game content (Valenford, 10 castles, 9 races, ~50 classes, 5,000-yr lore)
```

---

## 3. The AI-Agent-Native Layer (`agent_bus`)

Traditional game engines trap worlds inside opaque binary editors. This engine treats **AI Agents as first-class citizens**:

1. **Streamlined Agent ↔ Engine I/O (Structured JSON-RPC + Schemas):**
   - Every engine capability is exposed through auto-generated typed schemas (`serde` + JSON Schema):
     - **Inspect:** Query ECS entities, spatial regions, navmeshes, frame timings, draw calls, memory budgets, or trigger headless viewport PNG captures.
     - **Mutate:** Spawn/move/modify buildings, NPC schedules, quests, books, lighting, or combat rules live with instant hot-reload.
     - **Simulate:** Step the deterministic simulation forward by `N` ticks at 100× wall-clock speed (headless, no GPU window required) to stress-test Castle Sieges, Olympiad 1v1 balance, Stealth Guard Heists, or Castle Tax economies.
2. **Fast Agent ↔ Agent Communication Bus (Pub/Sub + Shared Blackboard):**
   - Built-in low-latency local message bus (Named Pipes / Unix Sockets / WebSockets / MCP bridge) so specialized agents talk directly to each other without human bottlenecks:
     - **Topics / Channels:** e.g., `world.layout`, `lore.books`, `combat.balance`, `perf.telemetry`, `qa.repro`.
     - **Shared Blackboard:** Versioned state store inside the engine session where one agent posts a validated change (e.g., *World Builder Agent* places a house & hidden guard in Durnwick) and another agent (*Stealth QA Agent*) immediately subscribes, runs 50 headless heist simulations, and publishes structured pass/fail metrics back to *Balance Agent*.
3. **Plain-Text, Git-Native World & Content:**
   - Every village, castle zone, NPC routine, class tree, stat formula, and lore book is stored in clean, human- and AI-readable text files with schema validation on load.

---

## 4. RAGE-Inspired Realism & MMO Optimization Pillars

- **Living Town Simulation (`core_ecs`):** Data-oriented ECS simulating hundreds/thousands of NPCs with time-of-day routines (forges, taverns, markets, town guards reacting to Red/PK players) using tiered simulation LODs (full animation/AI nearby, lightweight schedule ticks at distance).
- **Seamless World Partitioning (`renderer_3d` + `net_mmo`):** Grid-based world chunks streaming terrain, static meshes, and HLOD castle silhouettes smoothly without loading screens.
- **High-Scale MMO & Siege Architecture (Target: 25,000+ Concurrent Players Per Realm + Multi-Realm Scaling):**
  - **Seamless Multi-Zone Server Mesh (Zero Loading Screens):** A single 25,000-player realm distributes the continent across dedicated Rust Zone Servers (each owning specific castles, cities, villages, and wilderness sectors) behind stateless UDP/QUIC Edge Gateways that seamlessly hand players across region borders.
  - **Isolated Match / Arena Fleet:** Separate worker pools handle **5v5 Lane Battles**, **6v6 Medieval Skirmishes**, **16-Player Card Tournaments**, and **Olympiad 1v1 Matches**, keeping competitive instances completely isolated from open-world Castle Sieges.
  - **Spatial Interest Management & Tiered Tick Rates:** Clients only receive delta-compressed updates for nearby entities (20 Hz close, 5 Hz mid, 1–2 Hz distant battlements), solving the $O(N^2)$ Castle Siege bottleneck.
  - **Dynamic Crowd LODs:** Smooth animation & VFX throttling when 500+ players clash at a Castle Siege gate so FPS stays locked.
  - **Shared Persistent Layer:** PostgreSQL (accounts, permanent stats, 3-day reset timers, guilds, 10-city Castle Taxes, Capped Bankers, Physical Safes, ~1,000 Books) + Redis/NATS (Top 10% Global Chat, Auction House, Guild Wars, zone handoffs).
  - **Horizontal Realm Expansion:** Entire 25,000-player realms deploy as reproducible cluster templates (Agones/Kubernetes or bare-metal) so adding new servers/regions on growth spikes requires zero code changes.
- **Authoritative Server Security (Zero P2W & Anti-Cheat):** All combat, permanent stat locks, Karma item-drop rolls, stealth detection against hidden henchmen, Skyrim-style lockpicking validation, Castle Taxes, and Olympiad rankings run strictly server-side.

---

## 5. Phased Engine + Game Roadmap (Dogfooding Approach)

We build the engine **by shipping real playable slices of the game** at every milestone—never years of invisible engine plumbing:

- **Milestone 1 — Kernel, Agent Bus & First 3D Window:**
  - Rust workspace + `core_ecs` + `agent_bus` (JSON-RPC + Agent-to-Agent Pub/Sub Blackboard + headless tick runner) + `renderer_3d` (DX12/Vulkan PBR test scene, dynamic Day/Night lighting, toggleable **1st/3rd-person camera**).
  - *Proof:* Live AI agents connect over `agent_bus`, spawn structures/NPCs in the 3D scene, exchange messages, and query real-time FPS/telemetry.
- **Milestone 2 — Authoritative Multiplayer & Core Gameplay Slice:**
  - `net_mmo` dedicated server + 2-player local multiplayer + Basic Fighter/Mage combat + 6-Stat system + **Miner's Outfit** swap & mining + **L2 Flag/Karma** state prototype.
- **Milestone 3 — First Living Racial Village & Tavern:**
  - Chunk streaming + living NPC routines + GTA-style narrative town quest + readable collectible Lore Books + first Tavern mini-game hook.
- **Milestone 4 — Housing, Physical Safes & Stealth Heist Slice:**
  - Open-world house placement + hidden-tier hired henchmen + expanding physical safe + Skyrim-style lockpicking prototype.
- **Milestone 5 — Castle Siege & Regional Economy Stress Test:**
  - Headless 100-bot siege simulation + town taxation + spatial culling optimization pass.
