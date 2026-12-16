//! $0 Local Headless Bot-Swarm & 500-Player Stacked Castle Siege Gate Stress Tester.
//!
//! Supports two modes:
//! 1. Spread-out Multi-Zone Continent Stress Test (default):
//!    `cargo run --release -p net_mmo --bin bot_stress -- [bot_count] [ticks]`
//! 2. Converged Round 2 Highspire Castle Stacked Siege Gate Benchmark (50 m radius, p99 <= 35 ms):
//!    `cargo run --release -p net_mmo --bin bot_stress -- --siege-gate [players] [ticks]`

use net_mmo::siege_bench::{
    run_siege_gate_benchmark, DEFAULT_SIEGE_PLAYERS, DEFAULT_SIEGE_TICKS, SIEGE_GATE_RADIUS_M,
    SIEGE_P99_GATE_MS,
};
use net_mmo::MultiZoneCluster;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.get(1).map(String::as_str) == Some("--siege-gate") {
        let players: usize = args
            .get(2)
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_SIEGE_PLAYERS);
        let ticks: u32 = args
            .get(3)
            .and_then(|s| s.parse().ok())
            .unwrap_or(DEFAULT_SIEGE_TICKS);

        println!("========================================================================");
        println!(" Fate of the Future (World of Veldris) — Highspire Castle Siege Gate");
        println!(
            " Stacked Benchmark: {} players + 20 Castle Guards in {:.0} m radius, {} ticks (20 Hz)",
            players, SIEGE_GATE_RADIUS_M, ticks
        );
        println!("========================================================================");

        let r = run_siege_gate_benchmark(players, ticks);

        println!("Players / Castle Guards   : {} players + {} guard NPCs", r.players, r.npcs);
        println!("Ticks Simulated (20 Hz)   : {} (50.00 ms budget, {:.0} ms p99 gate)", r.ticks, SIEGE_P99_GATE_MS);
        println!("--- Per-Phase Avg Latency ---");
        println!("  Simulation (SimWorld)   : {:>7.3} ms", r.avg_sim_ms);
        println!("  96-Actor Selection      : {:>7.3} ms", r.avg_selection_ms);
        println!("  Compact Binary Encode   : {:>7.3} ms", r.avg_encode_ms);
        println!("  WAL Enqueue (Async)     : {:>7.3} ms", r.avg_wal_enqueue_ms);
        println!("--- Full Tick Latency Percentiles ---");
        println!("  Avg Tick Time           : {:>7.3} ms", r.avg_tick_ms);
        println!("  p50 Tick Time           : {:>7.3} ms", r.p50_tick_ms);
        println!("  p95 Tick Time           : {:>7.3} ms", r.p95_tick_ms);
        println!("  p99 Tick Time           : {:>7.3} ms", r.p99_tick_ms);
        println!("  Max Tick Time           : {:>7.3} ms", r.max_tick_ms);
        println!("--- Bandwidth, Redaction, Shedding & Persistence ---");
        println!("  Total Binary Wire Bytes : {} bytes", r.total_binary_bytes);
        println!("  Avg Client Bandwidth    : {:.2} KiB/s (24.00 KiB/s cap)", r.avg_client_kib_per_sec);
        println!("  Throttled Disconnects   : {} slow readers disconnected", r.throttled_disconnects);
        println!("  Healthy Max Queue Age   : {} ms (<= 100 ms / 2 ticks SLA)", r.healthy_max_queue_age_ms);
        println!("  Pre-Baseline Guard Chks : {}", r.redacted_guard_checks);
        println!("  WAL Records Persisted   : {}", r.wal_records_persisted);
        println!(
            "  Converged p99 <= 35 ms  : {}",
            if r.passed_35ms_p99_gate { "PASS" } else { "FAIL" }
        );
        println!("========================================================================");

        if !r.passed_35ms_p99_gate {
            std::process::exit(1);
        }
        return;
    }

    let bot_count: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1_000);
    let ticks: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(60);

    println!("===============================================================");
    println!(" Forge Engine — $0 Local Headless Multi-Zone Bot Stress Test");
    println!(" Simulating {} concurrent players for {} server ticks...", bot_count, ticks);
    println!("===============================================================");

    let m = MultiZoneCluster::run_headless_bot_stress(bot_count, ticks, 55.0);

    println!("Simulated Bots           : {}", m.bot_count);
    println!("Ticks Run (20 Hz target) : {} (50,000 us budget/tick)", m.ticks_run);
    println!("Avg Tick Time            : {:.1} us ({:.2} ms)", m.avg_tick_micros, m.avg_tick_micros / 1000.0);
    println!("Peak Tick Time           : {} us ({:.2} ms)", m.max_tick_micros, m.max_tick_micros as f64 / 1000.0);
    println!("Seamless Zone Handoffs   : {}", m.zone_handoffs);
    println!("Wilderness PvP Casts     : {}", m.pvp_engagements);
    println!("Naive O(N^2) Pairs/Tick  : {}", m.full_broadcast_pairs_per_tick);
    println!("Interest-Culled Pairs    : {}", m.culled_pairs_per_tick);
    println!("Network Bandwidth Saved  : {:.1}%", m.bandwidth_saved_percent);
    println!("Est. Zone Workers for 25k: {} Rust zone servers", m.estimated_zones_for_25k_players);
    println!("===============================================================");
}
