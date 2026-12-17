//! Fate of the Future (Veldris) — Local $0 Authoritative Multi-Zone MMO Server + Live AI Agent Bus.
//!
//! Run: cargo run -p net_mmo --bin mmo_server
//!   - MMO Gateway : tcp://127.0.0.1:8000 (Auto-Negotiated CompactBinary `net_proto` 0xA1 + NDJSON)
//!   - AI Agent Bus: tcp://127.0.0.1:7777 (live inspection, telemetry & multi-agent pub/sub)

use agent_bus::AgentBusHub;
use net_mmo::unified::{UnifiedRealmServer, UnifiedServerConfig};
use net_mmo::{serve_mmo_gateway, MultiZoneCluster};
use sim_kernel::SimWorld;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use world_schema::WorldManifest;
use world_store::RealmDomainConfig;

const WAL_DIR_ENV_VAR: &str = "VELDRIS_WAL_DIR";
const DEFAULT_WAL_DIR: &str = "data/realm_wal";

fn resolve_wal_dir() -> PathBuf {
    std::env::var(WAL_DIR_ENV_VAR)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_WAL_DIR))
}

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

    // Boot real disk-WAL-backed UnifiedRealmServer BEFORE admitting live TCP sessions.
    let wal_dir = resolve_wal_dir();
    let mut unified_cfg = UnifiedServerConfig {
        domain_config: RealmDomainConfig::strict_custody(),
        ..UnifiedServerConfig::default()
    };
    if let Ok(secret) = std::env::var(net_proto::AUTH_SECRET_ENV_VAR) {
        if !secret.trim().is_empty() {
            unified_cfg.auth_signing_secret = secret.into_bytes();
        }
    }

    let unified_realm = UnifiedRealmServer::boot(&wal_dir, unified_cfg)
        .await
        .map_err(|e| std::io::Error::other(format!("UnifiedRealmServer boot failed: {e}")))?;
    let wal_metrics = unified_realm.wal().metrics();
    let recovery = unified_realm.recovery_summary();
    log::info!(
        "UnifiedRealmServer online (WAL dir='{}', recovered_wal_seq={}, wal_records_replayed={}, restored_players={}, aborted_intents={})",
        unified_realm.wal_dir().display(),
        wal_metrics.last_persisted_seq,
        recovery.wal_records_replayed,
        recovery.restored_players,
        recovery.aborted_intents.len(),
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
    let gateway_result = serve_mmo_gateway(cluster, "127.0.0.1:8000").await;

    if let Err(e) = unified_realm.shutdown().await {
        log::error!("UnifiedRealmServer clean WAL shutdown failed: {}", e);
    }
    gateway_result
}
