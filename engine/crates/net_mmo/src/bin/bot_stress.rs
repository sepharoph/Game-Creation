//! $0 Local Headless Bot-Swarm Stress Tester.
//!
//! Benchmarks 1,000+ simulated players on your own PC (zero cloud hosting cost)
//! and extrapolates Multi-Zone Realm Cluster sizing for 25,000+ concurrent players.
//!
//! Usage: cargo run --release -p net_mmo --bin bot_stress -- [bot_count] [ticks]

use net_mmo::MultiZoneCluster;

fn main() {
    let args: Vec<String> = std::env::args().collect();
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
