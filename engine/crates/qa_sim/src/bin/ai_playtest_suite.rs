//! Executable 6-AI Autonomous Playtest & Bug-Reporting Suite for **Fate of the Future (World of Veldris)**.
//!
//! Usage:
//!   `cargo run -p qa_sim --bin ai_playtest_suite`
//!   `cargo run -p qa_sim --bin ai_playtest_suite -- --out qa_simulation_report.json`

use qa_sim::{run_full_qa_simulation, FullQaSimulationReport};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn parse_out_path() -> Result<Option<PathBuf>, String> {
    let mut args = env::args().skip(1);
    let mut out_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        if arg == "--out" {
            let value = args
                .next()
                .ok_or_else(|| "missing file path after --out".to_string())?;
            out_path = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--out=") {
            if value.is_empty() {
                return Err("missing file path after --out=".to_string());
            }
            out_path = Some(PathBuf::from(value));
        } else if arg == "--help" || arg == "-h" {
            println!("Usage: ai_playtest_suite [--out <path/to/qa_simulation_report.json>]");
            std::process::exit(0);
        } else {
            return Err(format!("unrecognized argument: {arg}"));
        }
    }

    Ok(out_path)
}

fn print_scoreboard(report: &FullQaSimulationReport) {
    println!("================================================================================");
    println!("   FATE OF THE FUTURE (WORLD OF VELDRIS) — 7-AI AUTONOMOUS PLAYTEST SUITE");
    println!("================================================================================");
    println!(
        "{:<28} {:>10} {:>10} {:>8} {:>10} {:>8}",
        "AI Playtester Agent", "Scenarios", "Passed", "Bugs", "Time(ms)", "Status"
    );
    println!("--------------------------------------------------------------------------------");

    for agent in &report.agent_results {
        let status = if agent.bugs_found.is_empty() && agent.scenarios_passed == agent.scenarios_run
        {
            "PASS"
        } else {
            "FAIL"
        };
        println!(
            "{:<28} {:>10} {:>10} {:>8} {:>10} {:>8}",
            agent.agent_name,
            agent.scenarios_run,
            agent.scenarios_passed,
            agent.bugs_found.len(),
            agent.duration_ms,
            status
        );
    }

    println!("--------------------------------------------------------------------------------");
    println!(
        "{:<28} {:>10} {:>10} {:>8} {:>10} {:>8}",
        format!("TOTAL ({} Agents)", report.total_agents),
        report.total_scenarios,
        report.total_passed,
        report.total_bugs,
        report
            .agent_results
            .iter()
            .map(|a| a.duration_ms)
            .sum::<u64>(),
        if report.overall_pass { "PASS" } else { "FAIL" }
    );
    println!("================================================================================");

    if report.total_bugs > 0 {
        println!();
        println!("DISCOVERED BUG REPORTS ({}):", report.total_bugs);
        for agent in &report.agent_results {
            for bug in &agent.bugs_found {
                println!(
                    "  [{}] {} | {} | {}",
                    bug.severity, bug.id, bug.agent, bug.subsystem
                );
                println!("      Summary : {}", bug.summary);
                println!("      Expected: {}", bug.expected);
                println!("      Actual  : {}", bug.actual);
            }
        }
    } else {
        println!(
            "Result: ALL {} AI PLAYTESTERS PASSED WITH 0 BUGS DISCOVERED.",
            report.total_agents
        );
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let out_path = match parse_out_path() {
        Ok(p) => p,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    let report = run_full_qa_simulation().await;
    print_scoreboard(&report);

    if let Some(path) = out_path {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                if let Err(err) = fs::create_dir_all(parent) {
                    eprintln!("error: failed to create output directory {}: {err}", parent.display());
                    return ExitCode::FAILURE;
                }
            }
        }
        match serde_json::to_string_pretty(&report) {
            Ok(json) => {
                if let Err(err) = fs::write(&path, json) {
                    eprintln!("error: failed to write QA report to {}: {err}", path.display());
                    return ExitCode::FAILURE;
                }
                println!("Wrote QA simulation report JSON to {}", path.display());
            }
            Err(err) => {
                eprintln!("error: failed to serialize QA report: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    if report.total_bugs == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
