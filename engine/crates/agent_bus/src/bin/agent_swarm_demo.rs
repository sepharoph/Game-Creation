//! Live 3-Agent Swarm Demo over `agent_bus` (TCP NDJSON + Pub/Sub + Shared Blackboard).
//!
//! Connects 3 specialized peer AI Agents simultaneously:
//!   1. `WorldBuilderAgent` — inspects live telemetry, spawns a Monument & Physical Safe, writes Blackboard, publishes `world.layout`
//!   2. `LoreArchitectAgent` — subscribes to `world.layout`, attaches a 5,000-year Lore Book clue, publishes `lore.books`
//!   3. `BalanceQaAgent`     — subscribes to `lore.books`, sets Nighttime, deposits 1.5M gold into the Safe, steps 100 headless ticks, publishes `qa.report`
//!
//! If your 3D client (`run_milestone1.ps1`) or `mmo_server` is already open on `127.0.0.1:7777`,
//! the 3 agents mutate your LIVE 3D world in real time! Otherwise it hosts a local bus automatically.

use agent_bus::{AgentBusHub, AgentCommand, AgentRequest, AgentResponse};
use core_ecs::EntityId;
use glam::Vec3;
use sim_kernel::SimWorld;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::{sleep, Duration};
use world_schema::{EntityBlueprint, EntityVisualKind};

async fn send_req(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    req: AgentRequest,
) -> AgentResponse {
    let mut raw = serde_json::to_string(&req).unwrap();
    raw.push('\n');
    writer.write_all(raw.as_bytes()).await.unwrap();
    loop {
        let line = lines.next_line().await.unwrap().expect("bus closed");
        if let Ok(resp) = serde_json::from_str::<AgentResponse>(&line) {
            return resp;
        }
    }
}

async fn wait_for_topic_event(
    lines: &mut tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
    expected_topic: &str,
) -> serde_json::Value {
    loop {
        let line = lines.next_line().await.unwrap().expect("bus closed");
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
            if let Some(ev) = val.get("event") {
                if ev.get("topic").and_then(|t| t.as_str()) == Some(expected_topic) {
                    return ev.clone();
                }
            }
        }
    }
}

#[tokio::main]
async fn main() {
    let addr = "127.0.0.1:7777";
    let start_all = Instant::now();

    // Connect to an already-running 3D Engine / Server on :7777, or spin up an embedded bus
    let live_attached = TcpStream::connect(addr).await.is_ok();
    if live_attached {
        println!("[Swarm] Attached to LIVE running Engine Agent Bus at tcp://{}", addr);
    } else {
        println!("[Swarm] No live 3D window detected on {}; starting embedded headless Agent Bus...", addr);
        let world = Arc::new(Mutex::new(SimWorld::new()));
        let hub = AgentBusHub::new(world);
        tokio::spawn(async move {
            let _ = hub.serve_tcp(addr).await;
        });
        sleep(Duration::from_millis(80)).await;
    }

    // Spawn Agent 2 (Lore Architect) subscribed to `world.layout`
    let lore_task = tokio::spawn(async move {
        let stream = TcpStream::connect(addr).await.unwrap();
        let (r, mut w) = stream.into_split();
        let mut lines = BufReader::new(r).lines();

        send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "lore-sub".into(),
                agent_id: "LoreArchitectAgent".into(),
                command: AgentCommand::SubscribeTopic {
                    topic: "world.layout".into(),
                },
            },
        )
        .await;

        let ev = wait_for_topic_event(&mut lines, "world.layout").await;
        println!(
            "[LoreArchitectAgent] Received peer Pub/Sub event on 'world.layout' from {}: {}",
            ev["from_agent"], ev["payload"]
        );

        let bb = send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "lore-bb-get".into(),
                agent_id: "LoreArchitectAgent".into(),
                command: AgentCommand::BlackboardGet {
                    key: "new_vault_safe".into(),
                },
            },
        )
        .await;

        send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "lore-bb-set".into(),
                agent_id: "LoreArchitectAgent".into(),
                command: AgentCommand::BlackboardSet {
                    key: "monument_book_binding".into(),
                    value: serde_json::json!({
                        "book_id": "book_0005_durgan_uniform_charter",
                        "linked_safe": bb.result["value"]
                    }),
                },
            },
        )
        .await;

        send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "lore-pub".into(),
                agent_id: "LoreArchitectAgent".into(),
                command: AgentCommand::PublishTopic {
                    topic: "lore.books".into(),
                    payload: serde_json::json!({
                        "book_bound": "book_0005_durgan_uniform_charter",
                        "safe_entity": bb.result["value"]
                    }),
                },
            },
        )
        .await;
    });

    // Spawn Agent 3 (Balance & QA Tester) subscribed to `lore.books`
    let qa_task = tokio::spawn(async move {
        let stream = TcpStream::connect(addr).await.unwrap();
        let (r, mut w) = stream.into_split();
        let mut lines = BufReader::new(r).lines();

        send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "qa-sub".into(),
                agent_id: "BalanceQaAgent".into(),
                command: AgentCommand::SubscribeTopic {
                    topic: "lore.books".into(),
                },
            },
        )
        .await;

        let ev = wait_for_topic_event(&mut lines, "lore.books").await;
        println!(
            "[BalanceQaAgent] Received peer Pub/Sub event on 'lore.books' from {}: {}",
            ev["from_agent"], ev["payload"]
        );

        let safe_id: EntityId =
            serde_json::from_value(ev["payload"]["safe_entity"].clone()).unwrap();

        // Test Nighttime shift + expanding Physical Safe (1.5M gold) + 100 headless ticks
        let night = send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "qa-night".into(),
                agent_id: "BalanceQaAgent".into(),
                command: AgentCommand::SetTimeOfDay { hour: 22.5 },
            },
        )
        .await;

        let safe_grow = send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "qa-safe".into(),
                agent_id: "BalanceQaAgent".into(),
                command: AgentCommand::DepositIntoSafe {
                    safe_entity: safe_id,
                    gold: 1_500_000,
                },
            },
        )
        .await;

        let sim = send_req(
            &mut w,
            &mut lines,
            AgentRequest {
                request_id: "qa-step".into(),
                agent_id: "BalanceQaAgent".into(),
                command: AgentCommand::StepSimulation {
                    ticks: 100,
                    dt: 0.05,
                },
            },
        )
        .await;

        println!(
            "[BalanceQaAgent] Verified Night={} | Expanded Safe Footprint={} | 100-Tick Telemetry={}",
            night.result["is_night"], safe_grow.result["new_footprint_scale"], sim.result
        );
    });

    // Brief yield so subscribers register before Agent 1 publishes
    sleep(Duration::from_millis(60)).await;

    // Agent 1 (World Builder) connects, builds a monument + vault safe, and kicks off the chain!
    let stream = TcpStream::connect(addr).await.unwrap();
    let (r, mut w) = stream.into_split();
    let mut lines = BufReader::new(r).lines();

    let ping = send_req(
        &mut w,
        &mut lines,
        AgentRequest {
            request_id: "wb-ping".into(),
            agent_id: "WorldBuilderAgent".into(),
            command: AgentCommand::Ping,
        },
    )
    .await;
    println!("[WorldBuilderAgent] Connected: {}", ping.result);

    let statue = send_req(
        &mut w,
        &mut lines,
        AgentRequest {
            request_id: "wb-statue".into(),
            agent_id: "WorldBuilderAgent".into(),
            command: AgentCommand::SpawnEntity(EntityBlueprint {
                name: "Statue of Thane Durgan Ironbrow".into(),
                visual: EntityVisualKind::AncientStatue,
                position: Vec3::new(8.0, 2.2, 6.0),
                scale: Vec3::new(1.8, 4.4, 1.8),
                color_rgb: [0.68, 0.70, 0.74],
                routine: vec![],
            }),
        },
    )
    .await;

    let safe = send_req(
        &mut w,
        &mut lines,
        AgentRequest {
            request_id: "wb-safe".into(),
            agent_id: "WorldBuilderAgent".into(),
            command: AgentCommand::SpawnEntity(EntityBlueprint {
                name: "Ironbrow Merchant Safe".into(),
                visual: EntityVisualKind::PhysicalSafe,
                position: Vec3::new(5.5, 0.7, 6.0),
                scale: Vec3::new(1.1, 1.0, 1.1),
                color_rgb: [0.85, 0.70, 0.25],
                routine: vec![],
            }),
        },
    )
    .await;

    send_req(
        &mut w,
        &mut lines,
        AgentRequest {
            request_id: "wb-bb".into(),
            agent_id: "WorldBuilderAgent".into(),
            command: AgentCommand::BlackboardSet {
                key: "new_vault_safe".into(),
                value: safe.result.clone(),
            },
        },
    )
    .await;

    let pub_resp = send_req(
        &mut w,
        &mut lines,
        AgentRequest {
            request_id: "wb-pub".into(),
            agent_id: "WorldBuilderAgent".into(),
            command: AgentCommand::PublishTopic {
                topic: "world.layout".into(),
                payload: serde_json::json!({
                    "monument": statue.result,
                    "safe": safe.result
                }),
            },
        },
    )
    .await;
    println!("[WorldBuilderAgent] Published 'world.layout': {}", pub_resp.result);

    let _ = tokio::join!(lore_task, qa_task);
    println!(
        "=== 3-Agent Pipeline Completed End-to-End Over TCP in {:.2} ms ===",
        start_all.elapsed().as_secs_f64() * 1000.0
    );
}
