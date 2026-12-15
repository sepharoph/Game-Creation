//! AI-Agent-Native I/O & Agent-to-Agent Communication Bus (`agent_bus`).
//!
//! Enables multiple specialized AI agents (World Builder, Balance Tester, Lore Writer,
//! Perf Profiler, QA Bot) to:
//!   1. Send structured JSON-RPC commands directly into the live 3D or headless engine.
//!   2. Exchange low-latency Pub/Sub messages directly with each other over named topics.
//!   3. Coordinate cleanly through a shared, versioned Blackboard inside the engine.

use core_ecs::EntityId;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use sim_kernel::{EntitySnapshot, SimTelemetry, SimWorld};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;
use world_schema::{EntityBlueprint, ProfessionUniform, PvpFlagState};

/// Envelope sent from an AI Agent to the Engine or to peer AI Agents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRequest {
    pub request_id: String,
    pub agent_id: String,
    pub command: AgentCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", content = "args")]
pub enum AgentCommand {
    /// Health check & protocol discovery.
    Ping,
    /// Query structured engine performance & simulation telemetry.
    GetTelemetry,
    /// List all entities currently alive in the world.
    SnapshotEntities,
    /// Spatial radius query (for AI perception, layout validation, siege density checks).
    QueryRadius { center: Vec3, radius: f32 },
    /// Live-spawn an entity into the running 3D/headless world.
    SpawnEntity(EntityBlueprint),
    /// Change the world clock hour (0.0..24.0) to test Day/Night lighting & NPC schedules.
    SetTimeOfDay { hour: f32 },
    /// Equip a Last Kingdom profession uniform on an entity.
    EquipUniform {
        entity: EntityId,
        uniform: ProfessionUniform,
    },
    /// Simulate an open-world PvP attack & verify L2 Safe Zone / Karma rules.
    SimulatePvpAttack {
        attacker: EntityId,
        target: EntityId,
        lethal_kill: bool,
        guild_war_active: bool,
    },
    /// Deposit gold into a physical safe and observe its expanding 3D footprint.
    DepositIntoSafe { safe_entity: EntityId, gold: u64 },
    /// Deterministically step the headless simulation N ticks at maximum CPU speed.
    StepSimulation { ticks: u32, dt: f32 },
    /// Publish a structured message directly to peer AI Agents subscribed to `topic`.
    PublishTopic {
        topic: String,
        payload: serde_json::Value,
    },
    /// Subscribe this agent connection to receive live Pub/Sub messages on `topic`.
    SubscribeTopic { topic: String },
    /// Write a versioned key/value entry to the shared Agent Blackboard.
    BlackboardSet {
        key: String,
        value: serde_json::Value,
    },
    /// Read a versioned entry from the shared Agent Blackboard.
    BlackboardGet { key: String },
}

/// Structured response sent back from the Engine to the calling AI Agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentResponse {
    pub request_id: String,
    pub ok: bool,
    pub result: serde_json::Value,
    pub error: Option<String>,
}

/// Asynchronous Agent-to-Agent broadcast event delivered on subscribed topics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentTopicEvent {
    pub topic: String,
    pub from_agent: String,
    pub sequence: u64,
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlackboardEntry {
    pub version: u64,
    pub author_agent: String,
    pub value: serde_json::Value,
}

struct BusInner {
    blackboard: HashMap<String, BlackboardEntry>,
    next_seq: u64,
}

/// Shared handle connecting the live 3D client/server with external AI Agents.
#[derive(Clone)]
pub struct AgentBusHub {
    pub world: Arc<Mutex<SimWorld>>,
    inner: Arc<Mutex<BusInner>>,
    tx: broadcast::Sender<AgentTopicEvent>,
}

impl AgentBusHub {
    pub fn new(world: Arc<Mutex<SimWorld>>) -> Self {
        let (tx, _) = broadcast::channel(1024);
        Self {
            world,
            inner: Arc::new(Mutex::new(BusInner {
                blackboard: HashMap::new(),
                next_seq: 1,
            })),
            tx,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<AgentTopicEvent> {
        self.tx.subscribe()
    }

    /// Execute a single structured AgentRequest synchronously against the live engine state.
    pub fn handle_request(&self, req: AgentRequest) -> AgentResponse {
        match self.execute_command(&req.agent_id, req.command) {
            Ok(val) => AgentResponse {
                request_id: req.request_id,
                ok: true,
                result: val,
                error: None,
            },
            Err(err) => AgentResponse {
                request_id: req.request_id,
                ok: false,
                result: serde_json::Value::Null,
                error: Some(err),
            },
        }
    }

    fn execute_command(
        &self,
        agent_id: &str,
        command: AgentCommand,
    ) -> Result<serde_json::Value, String> {
        match command {
            AgentCommand::Ping => Ok(serde_json::json!({
                "status": "ready",
                "engine": "forge_engine",
                "protocol": "agent_bus/v1",
                "caller": agent_id
            })),
            AgentCommand::GetTelemetry => {
                let world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let t: SimTelemetry = world.telemetry();
                serde_json::to_value(t).map_err(|e| e.to_string())
            }
            AgentCommand::SnapshotEntities => {
                let world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let snaps: Vec<EntitySnapshot> = world.snapshot_entities();
                serde_json::to_value(snaps).map_err(|e| e.to_string())
            }
            AgentCommand::QueryRadius { center, radius } => {
                let world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let hits = world.ecs.query_radius(center, radius);
                let out: Vec<serde_json::Value> = hits
                    .into_iter()
                    .map(|(e, sp)| {
                        serde_json::json!({
                            "entity": e,
                            "name": world.ecs.name_of(e),
                            "position": sp.pos
                        })
                    })
                    .collect();
                Ok(serde_json::Value::Array(out))
            }
            AgentCommand::SpawnEntity(bp) => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let entity = world.spawn_from_blueprint(bp);
                serde_json::to_value(entity).map_err(|e| e.to_string())
            }
            AgentCommand::SetTimeOfDay { hour } => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                world.world_hour = hour.rem_euclid(24.0);
                Ok(serde_json::json!({
                    "world_hour": world.world_hour,
                    "is_night": world.is_night()
                }))
            }
            AgentCommand::EquipUniform { entity, uniform } => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                world
                    .equip_uniform(entity, uniform)
                    .map_err(|e| e.to_string())?;
                Ok(serde_json::json!({ "entity": entity, "uniform": uniform }))
            }
            AgentCommand::SimulatePvpAttack {
                attacker,
                target,
                lethal_kill,
                guild_war_active,
            } => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let new_state: PvpFlagState = world
                    .apply_pvp_attack(attacker, target, lethal_kill, guild_war_active)
                    .map_err(|e| e.to_string())?;
                Ok(serde_json::json!({
                    "attacker": attacker,
                    "pvp_state": new_state,
                    "drop_chance": SimWorld::karma_item_drop_chance(new_state)
                }))
            }
            AgentCommand::DepositIntoSafe { safe_entity, gold } => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                let new_scale = world
                    .deposit_into_safe(safe_entity, gold)
                    .map_err(|e| e.to_string())?;
                Ok(serde_json::json!({
                    "safe_entity": safe_entity,
                    "new_footprint_scale": new_scale
                }))
            }
            AgentCommand::StepSimulation { ticks, dt } => {
                let mut world = self.world.lock().map_err(|_| "world lock poisoned")?;
                for _ in 0..ticks {
                    world.step(dt);
                }
                serde_json::to_value(world.telemetry()).map_err(|e| e.to_string())
            }
            AgentCommand::PublishTopic { topic, payload } => {
                let seq = {
                    let mut inner = self.inner.lock().map_err(|_| "bus lock poisoned")?;
                    let s = inner.next_seq;
                    inner.next_seq += 1;
                    s
                };
                let event = AgentTopicEvent {
                    topic: topic.clone(),
                    from_agent: agent_id.to_string(),
                    sequence: seq,
                    payload,
                };
                let receivers = self.tx.send(event).unwrap_or(0);
                Ok(serde_json::json!({
                    "topic": topic,
                    "sequence": seq,
                    "delivered_to": receivers
                }))
            }
            AgentCommand::SubscribeTopic { topic } => Ok(serde_json::json!({
                "subscribed": topic
            })),
            AgentCommand::BlackboardSet { key, value } => {
                let mut inner = self.inner.lock().map_err(|_| "bus lock poisoned")?;
                let next_ver = inner
                    .blackboard
                    .get(&key)
                    .map(|e| e.version + 1)
                    .unwrap_or(1);
                let entry = BlackboardEntry {
                    version: next_ver,
                    author_agent: agent_id.to_string(),
                    value,
                };
                inner.blackboard.insert(key.clone(), entry.clone());
                serde_json::to_value(entry).map_err(|e| e.to_string())
            }
            AgentCommand::BlackboardGet { key } => {
                let inner = self.inner.lock().map_err(|_| "bus lock poisoned")?;
                match inner.blackboard.get(&key) {
                    Some(entry) => serde_json::to_value(entry).map_err(|e| e.to_string()),
                    None => Ok(serde_json::Value::Null),
                }
            }
        }
    }

    /// Spawn a local newline-delimited JSON TCP server for external AI Agents.
    pub async fn serve_tcp(self, addr: &str) -> std::io::Result<()> {
        let listener = TcpListener::bind(addr).await?;
        log::info!("AI Agent Bus listening on tcp://{}", addr);
        loop {
            let (socket, peer) = listener.accept().await?;
            let hub = self.clone();
            tokio::spawn(async move {
                log::info!("AI Agent connected from {}", peer);
                if let Err(e) = handle_connection(hub, socket).await {
                    log::warn!("Agent connection {} closed: {}", peer, e);
                }
            });
        }
    }
}

async fn handle_connection(hub: AgentBusHub, socket: TcpStream) -> std::io::Result<()> {
    let (reader, mut writer) = socket.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut rx = hub.subscribe();
    let mut subscribed_topics: Vec<String> = Vec::new();

    loop {
        tokio::select! {
            maybe_line = lines.next_line() => {
                let Some(line) = maybe_line? else {
                    break;
                };
                if line.trim().is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<AgentRequest>(&line) {
                    Ok(req) => {
                        if let AgentCommand::SubscribeTopic { ref topic } = req.command {
                            if !subscribed_topics.contains(topic) {
                                subscribed_topics.push(topic.clone());
                            }
                        }
                        hub.handle_request(req)
                    }
                    Err(e) => AgentResponse {
                        request_id: "parse_error".into(),
                        ok: false,
                        result: serde_json::Value::Null,
                        error: Some(format!("invalid JSON request: {}", e)),
                    },
                };
                let mut out = serde_json::to_string(&resp).unwrap_or_default();
                out.push('\n');
                writer.write_all(out.as_bytes()).await?;
            }
            Ok(event) = rx.recv() => {
                if subscribed_topics.iter().any(|t| t == "*" || t == &event.topic) {
                    let mut out = serde_json::to_string(&serde_json::json!({
                        "event": event
                    })).unwrap_or_default();
                    out.push('\n');
                    writer.write_all(out.as_bytes()).await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use world_schema::EntityVisualKind;

    #[test]
    fn multi_agent_blackboard_pubsub_and_headless_sim() {
        let world = Arc::new(Mutex::new(SimWorld::new()));
        let hub = AgentBusHub::new(world);
        let mut qa_rx = hub.subscribe();

        // Agent 1 (World Builder) spawns a physical safe and publishes to peer agents
        let spawn_resp = hub.handle_request(AgentRequest {
            request_id: "1".into(),
            agent_id: "world_builder_agent".into(),
            command: AgentCommand::SpawnEntity(EntityBlueprint {
                name: "ValenfordVault".into(),
                visual: EntityVisualKind::PhysicalSafe,
                position: Vec3::new(10.0, 0.0, 5.0),
                scale: Vec3::ONE,
                color_rgb: [0.85, 0.72, 0.25],
                routine: vec![],
            }),
        });
        assert!(spawn_resp.ok);
        let safe_id: EntityId = serde_json::from_value(spawn_resp.result).unwrap();

        let bb_resp = hub.handle_request(AgentRequest {
            request_id: "2".into(),
            agent_id: "world_builder_agent".into(),
            command: AgentCommand::BlackboardSet {
                key: "latest_safe_entity".into(),
                value: serde_json::to_value(safe_id).unwrap(),
            },
        });
        assert!(bb_resp.ok);

        let pub_resp = hub.handle_request(AgentRequest {
            request_id: "3".into(),
            agent_id: "world_builder_agent".into(),
            command: AgentCommand::PublishTopic {
                topic: "world.layout".into(),
                payload: serde_json::json!({ "safe_ready": safe_id }),
            },
        });
        assert!(pub_resp.ok);

        // Agent 2 (QA Tester) immediately receives the peer message & tests vault expansion
        let received = qa_rx.try_recv().expect("QA agent should receive peer event");
        assert_eq!(received.topic, "world.layout");
        assert_eq!(received.from_agent, "world_builder_agent");

        let deposit_resp = hub.handle_request(AgentRequest {
            request_id: "4".into(),
            agent_id: "qa_tester_agent".into(),
            command: AgentCommand::DepositIntoSafe {
                safe_entity: safe_id,
                gold: 1_000_000,
            },
        });
        assert!(deposit_resp.ok);

        // Agent 2 steps headless simulation 100 ticks instantly
        let step_resp = hub.handle_request(AgentRequest {
            request_id: "5".into(),
            agent_id: "qa_tester_agent".into(),
            command: AgentCommand::StepSimulation {
                ticks: 100,
                dt: 0.05,
            },
        });
        assert!(step_resp.ok);
        let telemetry: SimTelemetry = serde_json::from_value(step_resp.result).unwrap();
        assert_eq!(telemetry.tick_count, 100);
    }
}
