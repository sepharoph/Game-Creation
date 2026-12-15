# Veldris — Unreal Engine 5.5 Photorealistic Client Quickstart

This Unreal Engine 5.5 client (`ue5_client/`) connects directly to your **100% open-source MIT Rust MMO & AI-Agent Backend** (`engine/`):
- **Authoritative Multi-Zone MMO Server:** `tcp://127.0.0.1:8000` (`mmo_server`)
- **AI-Agent-Native Bus:** `tcp://127.0.0.1:7777` (`agent_bus`)
- **25+ Multi-Page (10–12 Page) Lore Books:** `game_data/books/starter_lore_books.json`

---

## Step 1 — Install Unreal Engine 5.5 & Visual Studio 2022 C++
1. Open **Epic Games Launcher**, sign in with your Epic account, go to **Unreal Engine → Library → `+`** and install **Unreal Engine 5.5**.
   * *Tip:* Click **Options** before downloading and uncheck Android/iOS/Linux target platforms to save ~25 GB.
2. Install **Visual Studio 2022 Community** (free) with the **"Game development with C++"** workload checked so Unreal can compile our `ForgeBridge` C++ plugin.

## Step 2 — Grab Free Photorealistic Medieval Assets (Fab / Quixel Megascans)
Inside Epic Games Launcher → **Fab** (or the Quixel Bridge / Fab plugin directly inside UE5 Editor), add free photorealistic medieval assets to your project:
- **Medieval Castle & Village Stonework** (Quixel Megascans *Medieval Village*, *Dark Ruins*, *European Castle Stone*)
- **Vast Highland / Nordic Pine Forests** (Quixel Megascans *Nordic Conifer* / *European Black Alder* / *Meadow Grass*)
- **Rigged Realistic Characters** (**MetaHuman** Creator or realistic medieval armored knight meshes from Fab)

## Step 3 — Launch Your Rust MMO Server ($0 Local)
In PowerShell inside `c:\Users\Jonat\Desktop\Gemini\engine`:
```powershell
cargo run --release -p net_mmo --bin mmo_server
```
This launches your authoritative multi-zone MMO gateway on `127.0.0.1:8000` and live AI Agent Bus on `127.0.0.1:7777`.

## Step 4 — Open `VeldrisClient.uproject`
1. Double-click `ue5_client\VeldrisClient.uproject` (click **Yes** when Unreal asks to compile `VeldrisClient` and `ForgeBridge` on first launch).
2. In your Player Blueprint (derived from C++ `AForgePlayerCharacter`), assign your **MetaHuman / rigged knight mesh** and enjoy native **Spacebar jumping**, **smooth 1st/3rd-person zoom**, and **live Rust MMO sync** via `UForgeMmoSubsystem`.
3. To inspect your Graphics Quality scaling (`Low / Medium / High / Epic / Cinematic`), **1–6 WoW Skill Bars**, and **25 × 10-page Lore Books**, call `UForgeSettingsLibrary` and `UForgeLoreLibrary` directly from your UMG HUD Blueprint!
4. To sync `valenford_outskirts.json` or `durnwick_ironhollow.json` straight into the UE5 Editor over `agent_bus`, run **Tools → Execute Python Script → `ue5_client/Scripts/forge_agent_bridge.py`**.
