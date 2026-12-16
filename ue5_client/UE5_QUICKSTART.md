# Fate of the Future - Unreal Engine 5 Photorealistic Client Quickstart

This Unreal Engine 5 client (`ue5_client/`) for **Fate of the Future** (set in the mythic world of **Veldris**) connects directly to the **100% open-source MIT Rust MMO & AI-Agent Backend** (`engine/`):

| Service | Default Endpoint | Binary / Crate | Purpose |
| :--- | :--- | :--- | :--- |
| **Authoritative Multi-Zone MMO Server** | `tcp://127.0.0.1:8000` | `mmo_server` (`net_mmo`) | Player join, movement, seamless zone handoff, L2 PvP Flag/Karma, mining, safe vaults |
| **AI-Agent-Native Bus** | `tcp://127.0.0.1:7777` | Embedded in `mmo_server` (`agent_bus`) | Live NDJSON JSON-RPC, Shared Blackboard, Agent-to-Agent Pub/Sub, UE5 Editor sync |
| **Declarative Region Manifests** | `game_data/regions/*.json` | `valenford_outskirts.json`, `durnwick_ironhollow.json` | Plain-text town layouts, zones, NPC routines, and region books |
| **Multi-Page Lore Library** | `game_data/books/starter_lore_books.json` | `UForgeLoreLibrary` | 25+ multi-page (10–12 page) Skyrim-style lore books |

> **Honest Out-of-the-Box Status:** Out of the box, `ue5_client/` ships with the full C++ `ForgeBridge` plugin (`UForgeMmoSubsystem`, `AForgePlayerCharacter`, `UForgeSettingsLibrary`, `UForgeLoreLibrary`), UE 5.5 Lumen/Nanite/VSM/TSR renderer configs, and the Python `forge_agent_bridge.py` world syncer using built-in `/Engine/BasicShapes/*` blockout meshes. Because photorealistic Quixel Megascans / Fab packs and MetaHumans are multi-gigabyte third-party assets, you import those free packs in **Step 2** below and drop them into `ue5_client/Content/`.

---

## Step 1 — Prerequisites (Windows)

1. **Unreal Engine 5.5** (Free via Epic Games Launcher):
   - Open **Epic Games Launcher** → **Unreal Engine** → **Library** → click **`+`** → install **Unreal Engine 5.5**.
   - *Disk-space tip:* Click **Options** before downloading and uncheck **Android**, **iOS**, and **Linux** target platforms (unless you plan to cross-compile for Linux) to save ~25 GB.
   - If you install UE 5.5 to a non-default folder, set `$env:UE5_ROOT = "D:\YourPath\UE_5.5"` before running `.\run_ue5_demo.ps1`.
2. **Visual Studio 2022 Community** (Free):
   - Install from [visualstudio.microsoft.com/downloads](https://visualstudio.microsoft.com/downloads/).
   - In Visual Studio Installer, check the **"Game development with C++"** workload.
   - Verify these Individual Components are selected (usually checked by default with that workload):
     - **MSVC v143 - VS 2022 C++ x64/x86 build tools**
     - **Windows 10 SDK** or **Windows 11 SDK**
     - **.NET Desktop Build Tools** (required by `UnrealBuildTool.exe`)
3. **Rust Toolchain** (if rebuilding `mmo_server` from source):
   - Installed via [rustup.rs](https://rustup.rs/) (`cargo.exe` in `%USERPROFILE%\.cargo\bin`). `run_ue5_demo.ps1` automatically prepends Cargo and WinLibs MinGW (if installed) to `PATH`.

You can verify your machine anytime without launching anything:
```powershell
.\run_ue5_demo.ps1 -CheckOnly
```

---

## Step 2 — Import FREE Photorealistic Fab / Quixel Megascans Assets

Inside **UE 5.5 Editor** (`Window → Fab` or the **Fab** plugin / Epic Games Launcher **Fab** library), add these **free** photorealistic packs and organize them under `ue5_client/Content/Veldris/` so `forge_agent_bridge.py` and your Blueprints stay clean:

| Category | Recommended FREE Fab / Quixel Megascans Packs | Recommended Drop Folder (`ue5_client/Content/...`) |
| :--- | :--- | :--- |
| **Medieval Castle & Village Architecture** | Quixel Megascans **Medieval Game Environment** (modular half-timber houses, tavern beams, slate roofs, blacksmith props), **Medieval Village**, **Dark Ruins**, and **European Castle Stone** (Highspire Citadel & Ironhollow Keep stonework) | `ue5_client/Content/Veldris/Environment/Medieval/`<br>`ue5_client/Content/Veldris/Environment/Castle/` |
| **Temperate / Conifer Forests (Lumberjack Zones)** | Quixel Megascans **Nordic Conifer Biome** / **Temperate Conifer Forest**, **European Black Alder**, **European Beech**, and **Meadow Grass & Woodland Ferns** (Nanite foliage ready for UE 5.5) | `ue5_client/Content/Veldris/Foliage/ConiferForest/`<br>`ue5_client/Content/Veldris/Foliage/GroundCover/` |
| **Cliffs, Boulders & Ore Veins** | Quixel Megascans **Nordic Coastal Cliffs**, **Alpine Granite Boulders**, and **Icelandic Basalt Rocks** (ideal for Redridge Iron Outcrop & Durgan's Shaft) | `ue5_client/Content/Veldris/Environment/Rocks/` |
| **Photorealistic Rigged Characters** | **MetaHuman Creator** (free via Fab / Quixel Bridge in UE 5.5) for `AForgePlayerCharacter`, Town NPCs (`Blacksmith Torin`, `Master Smith Borin`), and Town Guards (`Captain Elara`, `Warden Korin`); plus free medieval armor/cloak meshes from Fab | `ue5_client/Content/Veldris/Characters/MetaHumans/`<br>`ue5_client/Content/Veldris/Characters/Uniforms/` |
| **Starter Levels / Maps** | Save your main Valenford map here to match `DefaultEngine.ini` (`EditorStartupMap=/Game/Maps/Valenford.Valenford`) | `ue5_client/Content/Maps/Valenford.umap` |

> **Tip — Swapping Blockouts for Megascans Automatically:** Once your meshes are imported into `ue5_client/Content/Veldris/...`, copy any asset's UE reference path (*Right-click asset → Copy Reference*) and update `DEFAULT_MESH_MAP` in `ue5_client/Scripts/forge_agent_bridge.py` (or pass a custom `mesh_map` dict to `sync_region_into_ue5`). Every `EntityVisualKind` is supported:
> `CastleSpire`, `BuildingTavern`, `BuildingStoneHouse`, `TreePine`, `AncientStatue`, `OreVein`, `PhysicalSafe`, `TownNpc`, `TownGuard`, and `PlayerCharacter`.

---

## Step 3 — One-Command Build & Launch (`run_ue5_demo.ps1`)

From PowerShell in the repo root (`c:\Users\Jonat\Desktop\Gemini`):

```powershell
.\run_ue5_demo.ps1
```

What this script does automatically (Windows PowerShell 5.1 compatible):
1. Detects **Unreal Engine 5.5** (`$env:UE5_ROOT`, Windows Registry `HKLM:\SOFTWARE\EpicGames\Unreal Engine\5.5`, and `C:` / `D:` / `E:` Epic Games folders) and **Visual Studio 2022 C++** via `vswhere.exe`.
2. Builds (`cargo build --release -p net_mmo --bin mmo_server`) and launches the Rust **Authoritative MMO Server** (`tcp://127.0.0.1:8000`) + embedded **AI Agent Bus** (`tcp://127.0.0.1:7777`) in a dedicated PowerShell window.
3. Compiles `VeldrisClientEditor Win64 Development` (including the `ForgeBridge` C++ plugin) via `UnrealBuildTool.exe`.
4. Opens `ue5_client\VeldrisClient.uproject` in `UnrealEditor.exe`.

Useful optional switches:
- `.\run_ue5_demo.ps1 -CheckOnly` — Verify UE 5.5 and VS 2022 C++ detection without building or launching.
- `.\run_ue5_demo.ps1 -SkipBuild` — Skip C++ compilation and open UE 5.5 Editor immediately (after first build).
- `.\run_ue5_demo.ps1 -SkipServer` — Launch UE 5.5 without starting a new `mmo_server` window.
- `.\run_ue5_demo.ps1 -LaunchAgentSwarmDemo` — Also launch `run_agent_swarm_demo.ps1` against the live `agent_bus` (`:7777`).

---

## Step 4 — Sync Regions into UE 5.5 Editor via `forge_agent_bridge.py`

`VeldrisClient.uproject` already enables `PythonScriptPlugin` and `EditorScriptingUtilities`. Inside **UE 5.5 Editor**:

1. Create or open a level (e.g. `File → New Level → Open World` or `Basic`, saved as `/Game/Maps/Valenford`).
2. Run **Tools → Execute Python Script…** and select:
   ```text
   ue5_client/Scripts/forge_agent_bridge.py
   ```
   This spawns all 26 entities from `game_data/regions/valenford_outskirts.json` via the modern UE 5.5 `EditorActorSubsystem` (no deprecated `EditorLevelLibrary`), organizes them under World Outliner folders (`Veldris/valenford_outskirts/<VisualKind>`), writes `ue5.active_region` to the Rust `agent_bus` Blackboard, and publishes `ue5.scene_synced` over Pub/Sub on `tcp://127.0.0.1:7777`.
3. To sync **Durnwick & Ironhollow Keep** or pull live entities directly from the running Rust server, open **Window → Output Log**, switch the bottom input dropdown from `Cmd` to **`Python`**, and run:
   ```python
   import sys
   sys.path.append(r"c:\Users\Jonat\Desktop\Gemini\ue5_client\Scripts")
   import forge_agent_bridge as bridge

   # Option A: Load Ironhollow Keep & Durnwick manifest (idempotent — clears prior Durnwick sync first)
   bridge.sync_region_into_ue5("durnwick_ironhollow.json")

   # Option B: Pull live entities directly from Rust agent_bus (SnapshotEntities on :7777)
   bridge.sync_live_world_into_ue5()
   ```
4. **Offline Dry-Run & Self-Test (outside UE5 with Python 3.9+):**
   ```powershell
   python ue5_client/Scripts/forge_agent_bridge.py --self-test
   python ue5_client/Scripts/forge_agent_bridge.py --region valenford_outskirts.json
   python ue5_client/Scripts/forge_agent_bridge.py --ping-bus
   ```

---

## Step 5 — Verify Live Rust MMO Server Connectivity & Gameplay Systems

1. **Player Character & MetaHuman Setup (`AForgePlayerCharacter`):**
   - In the Content Drawer, right-click → **Blueprint Class** → pick **`ForgePlayerCharacter`** (`BP_VeldrisPlayer`).
   - Add your **MetaHuman** components (Body, Face, Hair) or a rigged medieval knight SkeletalMesh, and call **`RegisterMetaHumanMeshes(Body, Face, Hair)`** on `BeginPlay` so the head/face/hair automatically hide when zooming into **First-Person**.
   - Built-in controls: **WASD** movement, **Spacebar** native jump, **Mouse Wheel** smooth Third-Person ↔ First-Person zoom (with instant toggle support).
2. **Connect to Live Rust MMO Server (`UForgeMmoSubsystem`):**
   - In `BP_VeldrisPlayer` (or your GameMode / HUD Blueprint), call:
     1. `GetGameInstance` → `GetSubsystem (ForgeMmoSubsystem)`
     2. `ConnectToServer(Host="127.0.0.1", Port=8000)`
     3. Bind **`OnConnectionChanged`** → when `bConnected == true`, call **`SendJoin(PlayerName="Aldric", Archetype=Fighter)`**.
     4. Bind **`OnWelcome`**, **`OnWorldDelta`**, **`OnZoneHandoff`**, and **`OnCombatEvent`**.
   - Press **Play (PIE)** and walk around: `AForgePlayerCharacter` automatically syncs Unreal cm (Z-up) → Rust meters (Y-up) at 20 Hz (`MmoSyncIntervalSeconds = 0.05`) using `UForgeMmoSubsystem::UnrealCmToRustMeters`.
   - **Verify live connectivity:** Watch the dedicated **Fate of the Future (Veldris) Rust MMO Server** PowerShell window -- you will immediately see the TCP connection, `Join` acceptance, authoritative `EntityId` assignment, and zone handoff logs as you cross `X = +2800 cm` (+28 m) out of Valenford Safe Town!
3. **Settings, 1–6 WoW Skill Bars & 25+ Lore Books (UMG HUD Blueprints):**
   - **Graphics Quality & Skill Bars (`UForgeSettingsLibrary`):** Call `ApplyGraphicsQualityPreset` (`Low / Medium / High / Epic / Cinematic`), `SetVSyncEnabled`, `GetLiveFps`, and `GetVisibleSkillBarCount` / `SetVisibleSkillBarCount(1..6)` (persisted to `ue5_client/Saved/Config/ForgeUserPrefs.json`).
   - **Skyrim-Style Multi-Page Lore Books (`UForgeLoreLibrary`):** Call `LoadAllLoreBooks` (auto-resolves `game_data/books/starter_lore_books.json`) and `GetTwoPageSpread(Book, SpreadIndex)` to populate left/right UMG parchment pages.

---

## Cross-Platform Build & Rendering Notes

`ue5_client/Config/DefaultEngine.ini` preconfigures SM6 targets across Windows, Linux, and macOS, and the `ForgeBridge` C++ plugin relies exclusively on UE's cross-platform `Sockets` / `Networking` / `Json` modules (zero Win32-only APIs):

### Windows (DirectX 12 & Vulkan)
- **Configured RHIs:** `DefaultGraphicsRHI_DX12` (`PCD3D_SM6`, default) with `SF_VULKAN_SM6` enabled as an alternate RHI (launch with `-vulkan` to test Vulkan on Windows).
- **Pipeline:** Lumen Software Ray Tracing (`r.Lumen.TraceMeshSDFs=1`, `r.Lumen.HardwareRayTracing=False`), Nanite, Virtual Shadow Maps, TSR anti-aliasing, SkyAtmosphere, and Volumetric Clouds/Fog.
- **Compiler:** Visual Studio 2022 (`MSVC v143`) + Windows 10/11 SDK.

### Linux (Vulkan SM6 + Epic Cross-Compile Toolchain)
- **Configured RHI:** `SF_VULKAN_SM6` (requires a Vulkan 1.3+ GPU driver such as Mesa RADV / NVIDIA proprietary).
- **Cross-compiling Linux binaries from Windows:**
  1. In Epic Games Launcher → UE 5.5 **Options**, ensure **Linux** target platform is checked.
  2. Install Epic's official **UE 5.5 Linux Cross-Compile Toolchain** (`v23_clang-18.1.0-rockylinux8`, sets `LINUX_MULTIARCH_ROOT`) from Unreal Engine's *Linux Development Requirements* documentation.
  3. Package via `Platforms → Linux → Package Project` in UE 5.5 Editor (or RunUAT).
- **Native Linux builds:** Supported with UE 5.5 built from source or Epic's Linux binary release; run the Rust server natively with `cargo run --release -p net_mmo --bin mmo_server` inside `engine/`.

### macOS (Apple Silicon Metal SM6)
- **Configured RHIs:** `SF_METAL_SM6` (`MaxShaderLanguageVersion=7`) with `SF_METAL_SM5` fallback.
- **Hardware & Toolchain:** Requires **macOS with Apple Silicon (M1/M2/M3/M4)** and **Xcode 15/16** with Metal 3.1+ support (M2 or newer recommended for full Nanite + Lumen performance).
- **Compilation requirement:** Due to Apple's SDK licensing, macOS binaries cannot be cross-compiled from Windows; open `ue5_client/VeldrisClient.uproject` directly on a Mac with UE 5.5 + Xcode installed, and run the Rust `mmo_server` natively on macOS (`cargo run --release -p net_mmo --bin mmo_server`) or connect over LAN/Tailscale by passing the server's IP to `UForgeMmoSubsystem::ConnectToServer`.
