//! Fate of the Future (Veldris) — Local $0 Authoritative Multi-Zone MMO Server + Live AI Agent Bus.
//!
//! Run: cargo run -p net_mmo --bin mmo_server
//!   - MMO Gateway : tcp://127.0.0.1:8000 (Auto-Negotiated CompactBinary `net_proto` 0xA1 + NDJSON)
//!   - AI Agent Bus: tcp://127.0.0.1:7777 (live inspection, telemetry & multi-agent pub/sub)

use agent_bus::AgentBusHub;
use net_mmo::{serve_mmo_gateway, MultiZoneCluster};
use sim_kernel::SimWorld;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use world_schema::WorldManifest;

fn find_manifest() -> Option<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(p) = cwd.parent() {
            roots.push(p.to_path_buf());
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors().take(5) {
            roots.push(anc.to_path_buf());
        }
    }
    for r in roots {
        let p = r.join("game_data").join("regions").join("valenford_outskirts.json");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[tokio::main]
async fn main() -> std::io::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!(
        "=== Fate of the Future (Veldris) — Authoritative Multi-Zone MMO Server (:8000) + AI Agent Bus (:7777) ==="
    );
    log::info!(
        "MMO Gateway tcp://127.0.0.1:8000 supports Auto-Negotiated CompactBinary (net_proto 0x{:02X}) + NDJSON on one port",
        net_proto::codec::PROTOCOL_MAGIC_VERSION
    );

    let mut world = SimWorld::new();
    if let Some(path) = find_manifest() {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(manifest) = serde_json::from_str::<WorldManifest>(&raw) {
                log::info!(
                    "Fate of the Future server loaded region '{}' ({} zones, {} books)",
                    manifest.region_name,
                    manifest.zones.len(),
                    manifest.books.len()
                );
                world.load_manifest(manifest);
            }
        }
    }

    let shared_world = Arc::new(Mutex::new(world));
    let bus_hub = AgentBusHub::new(shared_world.clone());
    tokio::spawn(async move {
        if let Err(e) = bus_hub.serve_tcp("127.0.0.1:7777").await {
            log::error!("Agent Bus failed: {}", e);
        }
    });

    let cluster = Arc::new(Mutex::new(MultiZoneCluster::new(shared_world, 75.0)));
    serve_mmo_gateway(cluster, "127.0.0.1:8000").await
}
