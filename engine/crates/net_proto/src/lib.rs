//! Binary MMO Wire Protocol & Authoritative Server Anti-Cheat (`net_proto`).
//!
//! Built for **Fate of the Future (World of Veldris)** to eliminate JSON serialization
//! overhead during 500-player Castle Sieges while protecting the authoritative server
//! against malformed-frame DoS, packet floods, speedhacks, and illegal teleports:
//!
//! - [`codec`]: Zero-dependency little-endian binary wire protocol with 20-byte quantized
//!   per-entity delta records, 2-byte bit-packed entity flags, 64 KB frame ceiling, and
//!   zero-copy slice decoding.
//! - [`anticheat`]: Authoritative per-player [`MovementValidator`] (sprint, jump arcs,
//!   server-granted zone handoffs, strike counting) and O(1) [`TokenBucketRateLimiter`].
//! - [`replicator`]: 96-actor rank-tiered Castle Siege replicator (`32 Near @ 20 Hz + 32 Mid @ 5 Hz + 32 Far @ 2 Hz`),
//!   pre-baseline anti-stealth estate guard redaction, swap hysteresis, deterministic staggered movement
//!   scheduling, and per-client `24 KiB/s` (`4 KiB` burst) byte budget shedding.
//! - [`session`]: Single canonical client/server enum (`CanonicalClientCommand` / `CanonicalServerEvent`)
//!   with one-shot negotiated [`WireCodec`] (`JsonNdjson` / `CompactBinary`) and session token auth.

pub mod anticheat;
pub mod codec;
pub mod replicator;
pub mod session;

pub use anticheat::{
    MoveSample, MovementConfig, MovementRejection, MovementValidator, TokenBucketRateLimiter,
};
pub use codec::{
    client_opcode, decode_world_delta_view, dequantize_cm_i32, dequantize_delta_cm_i16,
    dequantize_vec3_cm_i32, dequantize_world_hour_u16, dequantize_yaw_u16, extract_frame,
    quantize_cm_i32, quantize_delta_cm_i16, quantize_vec3_cm_i32, quantize_world_hour_u16,
    quantize_yaw_u16, server_opcode, validate_position_bounds, BinaryClientPacket,
    BinaryServerPacket, CompactEntityDelta, EntityDeltaIter, FrameHeader, PackedEntityState,
    ProfessionUniform, ProtoError, PvpFlagState, StarterSkill, WorldDeltaBatchView, CM_PER_METER,
    ENTITY_DELTA_RECORD_BYTES, FRAME_HEADER_LEN, MAX_DELTA_METERS, MAX_FRAME_BYTES,
    MAX_PAYLOAD_BYTES, METERS_PER_CM, PROTOCOL_MAGIC_VERSION, WORLD_DELTA_HEADER_BYTES,
};
pub use replicator::{
    distance_band, filter_entity_for_viewer, is_movement_due_on_tick, stable_hash,
    AuthoritativeEntitySnapshot, ClientSendBudget, QueuedOrderedEvent, ReplicationTickOutput,
    ReplicationTier, ScheduledMovementUpdate, TickTransmitPlan, TierCounts, ViewerPermissions,
    ViewerReplicator, VisibleEntityRecord, CLIENT_BURST_BYTES, CLIENT_BYTE_BUDGET_PER_SEC,
    DISTANCE_BAND_FAR_M, DISTANCE_BAND_MID_M, DISTANCE_BAND_NEAR_M, FAR_PERIOD_TICKS, FAR_SLOTS,
    INCUMBENT_DISTANCE_MARGIN_M, MAX_ORDERED_EVENT_AGE_MS, MAX_ORDERED_EVENT_BYTES,
    MAX_REPLICATED_ACTORS, MID_PERIOD_TICKS, MID_SLOTS, NEAR_PERIOD_TICKS, NEAR_SLOTS,
    REDACTED_GUARD_LABEL, SERVER_TICK_HZ,
};
pub use session::{
    canonical_client_opcode, canonical_server_opcode, decode_client_cmd, decode_server_event,
    encode_client_cmd, encode_server_event, hmac_sha256, sha256, CanonicalClientCommand,
    CanonicalServerEvent, NegotiatedSession, SessionAuthValidator, SessionError, ValidatedSession,
    WireCodec, AUTH_SECRET_ENV_VAR, MAX_WIRE_STRING_BYTES, PROTOCOL_VERSION,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;
    use std::f32::consts::{PI, TAU};

    /// Equivalent `serde_json` NDJSON mirror of `net_mmo::ServerMessage::WorldDelta`
    /// used strictly in tests to measure real wire compression against JSON.
    #[derive(Serialize)]
    struct JsonEntityId {
        id: u64,
        generation: u32,
    }

    #[derive(Serialize)]
    #[serde(untagged)]
    enum JsonPvpState {
        Neutral,
        Flagged { remaining_secs: f32 },
        Chaotic { karma: u32, pk_count: u32 },
    }

    #[derive(Serialize)]
    struct JsonZoneDescriptor<'a> {
        id: u16,
        name: &'a str,
        is_safe_town: bool,
    }

    #[derive(Serialize)]
    struct JsonReplicatedPlayer {
        entity: JsonEntityId,
        name: String,
        zone_id: u16,
        position: [f32; 3],
        yaw: f32,
        uniform: &'static str,
        pvp_state: JsonPvpState,
        hp_fraction: f32,
        ore_mined: u32,
    }

    #[derive(Serialize)]
    #[serde(tag = "type")]
    enum JsonServerMessage<'a> {
        WorldDelta {
            tick: u64,
            world_hour: f32,
            zone: JsonZoneDescriptor<'a>,
            safe_scale: Option<[f32; 3]>,
            nearby_players: Vec<JsonReplicatedPlayer>,
        },
    }

    fn circular_angle_diff(a: f32, b: f32) -> f32 {
        let d = (a - b).rem_euclid(TAU);
        d.min(TAU - d)
    }

    #[test]
    fn packed_entity_state_fits_two_bytes_and_roundtrips_all_variants() {
        assert_eq!(PackedEntityState::WIRE_SIZE, 2);

        let pvp_states = [
            PvpFlagState::Neutral,
            PvpFlagState::Flagged,
            PvpFlagState::Chaotic,
        ];
        let uniforms = [
            ProfessionUniform::CombatArmor,
            ProfessionUniform::MinersOutfit,
            ProfessionUniform::LumberjackGear,
            ProfessionUniform::SkinnersGear,
            ProfessionUniform::BlacksmithApron,
            ProfessionUniform::WeaversRobes,
        ];

        for &pvp_flag in &pvp_states {
            for &uniform in &uniforms {
                for &is_jumping in &[false, true] {
                    for &hp_byte in &[0u8, 1, 127, 254, 255] {
                        let state = PackedEntityState {
                            pvp_flag,
                            uniform,
                            is_jumping,
                            hp_byte,
                        };
                        let packed: [u8; 2] = state.pack();
                        assert_eq!(std::mem::size_of_val(&packed), 2);
                        let unpacked = PackedEntityState::unpack(packed).expect("valid pack");
                        assert_eq!(unpacked, state);
                    }
                }
            }
        }

        // HP quantization helpers clamp safely including NaN
        assert_eq!(PackedEntityState::hp_byte_from_fraction(-0.2), 0);
        assert_eq!(PackedEntityState::hp_byte_from_fraction(f32::NAN), 0);
        assert_eq!(PackedEntityState::hp_byte_from_fraction(0.5), 128);
        assert_eq!(PackedEntityState::hp_byte_from_fraction(1.5), 255);

        // Invalid enum discriminants in packed bits must error cleanly
        assert!(matches!(
            PackedEntityState::unpack([0b0000_0011, 200]),
            Err(ProtoError::InvalidEnumValue {
                kind: "PvpFlagState",
                value: 3
            })
        ));
        assert!(matches!(
            PackedEntityState::unpack([6 << 2, 200]),
            Err(ProtoError::InvalidEnumValue {
                kind: "ProfessionUniform",
                value: 6
            })
        ));
    }

    #[test]
    fn client_and_server_packets_roundtrip_with_centimeter_and_yaw_precision() {
        let client_packets = [
            BinaryClientPacket::MoveInput {
                seq: 42,
                timestamp_ms: 1_700_000_123,
                position: [-142.374, 12.842, 987.651],
                yaw: -PI / 3.0,
                is_sprinting: true,
            },
            BinaryClientPacket::Jump {
                seq: 43,
                timestamp_ms: 1_700_000_173,
                position: [25.125, 3.455, -8.994],
                yaw: 2.75,
            },
            BinaryClientPacket::CastSkill {
                skill: StarterSkill::MageBolt,
                target_entity: Some(9001),
                aim_yaw: 5.98,
            },
            BinaryClientPacket::CastSkill {
                skill: StarterSkill::FighterStrike,
                target_entity: None,
                aim_yaw: 0.0,
            },
            BinaryClientPacket::Ping {
                client_time_ms: 99_887_766,
                nonce: 0xDEAD_BEEF,
            },
        ];

        for pkt in &client_packets {
            let encoded = pkt.encode().expect("encode client packet");
            assert_eq!(encoded[0], PROTOCOL_MAGIC_VERSION);
            assert_eq!(encoded[1], pkt.opcode());
            let decoded = BinaryClientPacket::decode(&encoded).expect("decode client packet");
            match (pkt, &decoded) {
                (
                    BinaryClientPacket::MoveInput {
                        seq: s1,
                        timestamp_ms: t1,
                        position: p1,
                        yaw: y1,
                        is_sprinting: sp1,
                    },
                    BinaryClientPacket::MoveInput {
                        seq: s2,
                        timestamp_ms: t2,
                        position: p2,
                        yaw: y2,
                        is_sprinting: sp2,
                    },
                ) => {
                    assert_eq!(s1, s2);
                    assert_eq!(t1, t2);
                    assert_eq!(sp1, sp2);
                    for axis in 0..3 {
                        assert!((p1[axis] - p2[axis]).abs() <= 0.006);
                    }
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                (
                    BinaryClientPacket::Jump {
                        seq: s1,
                        timestamp_ms: t1,
                        position: p1,
                        yaw: y1,
                    },
                    BinaryClientPacket::Jump {
                        seq: s2,
                        timestamp_ms: t2,
                        position: p2,
                        yaw: y2,
                    },
                ) => {
                    assert_eq!(s1, s2);
                    assert_eq!(t1, t2);
                    for axis in 0..3 {
                        assert!((p1[axis] - p2[axis]).abs() <= 0.006);
                    }
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                (
                    BinaryClientPacket::CastSkill {
                        skill: sk1,
                        target_entity: tg1,
                        aim_yaw: y1,
                    },
                    BinaryClientPacket::CastSkill {
                        skill: sk2,
                        target_entity: tg2,
                        aim_yaw: y2,
                    },
                ) => {
                    assert_eq!(sk1, sk2);
                    assert_eq!(tg1, tg2);
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                _ => assert_eq!(pkt, &decoded),
            }
        }

        let server_packets = [
            BinaryServerPacket::CombatHit {
                attacker_id: 101,
                target_id: 202,
                skill: StarterSkill::FighterStrike,
                damage: 34.75,
                target_hp_byte: 170,
                lethal_kill: false,
                attacker_pvp: PvpFlagState::Flagged,
            },
            BinaryServerPacket::ZoneHandoff {
                entity_id: 101,
                from_zone: 0,
                to_zone: 1,
                spawn_pos: [26.5, 0.9, -12.34],
                handoff_token: 0x1234_5678_9ABC_DEF0,
            },
            BinaryServerPacket::Pong {
                client_time_ms: 5000,
                server_time_ms: 5012,
                nonce: 77,
            },
        ];

        for pkt in &server_packets {
            let encoded = pkt.encode().expect("encode server packet");
            let decoded = BinaryServerPacket::decode(&encoded).expect("decode server packet");
            match (pkt, &decoded) {
                (
                    BinaryServerPacket::ZoneHandoff {
                        entity_id: e1,
                        from_zone: f1,
                        to_zone: tz1,
                        spawn_pos: p1,
                        handoff_token: tk1,
                    },
                    BinaryServerPacket::ZoneHandoff {
                        entity_id: e2,
                        from_zone: f2,
                        to_zone: tz2,
                        spawn_pos: p2,
                        handoff_token: tk2,
                    },
                ) => {
                    assert_eq!((e1, f1, tz1, tk1), (e2, f2, tz2, tk2));
                    for axis in 0..3 {
                        assert!((p1[axis] - p2[axis]).abs() <= 0.006);
                    }
                }
                _ => assert_eq!(pkt, &decoded),
            }
        }
    }

    #[test]
    fn world_delta_batch_roundtrips_and_beats_json_by_over_6x() {
        let player_count = 100usize;
        let anchor_pos = [120.0, 1.0, -80.0];

        let mut binary_entities = Vec::with_capacity(player_count);
        let mut json_entities = Vec::with_capacity(player_count);

        for i in 0..player_count {
            let angle = (i as f32) * 0.37;
            let radius = 5.0 + (i as f32) * 0.85;
            let pos = [
                anchor_pos[0] + angle.cos() * radius,
                1.0 + ((i % 5) as f32) * 0.25,
                anchor_pos[2] + angle.sin() * radius,
            ];
            let yaw = (i as f32 * 0.61).rem_euclid(TAU);
            let uniform = match i % 6 {
                0 => ProfessionUniform::CombatArmor,
                1 => ProfessionUniform::MinersOutfit,
                2 => ProfessionUniform::LumberjackGear,
                3 => ProfessionUniform::SkinnersGear,
                4 => ProfessionUniform::BlacksmithApron,
                _ => ProfessionUniform::WeaversRobes,
            };
            let pvp_flag = match i % 3 {
                0 => PvpFlagState::Neutral,
                1 => PvpFlagState::Flagged,
                _ => PvpFlagState::Chaotic,
            };
            let hp_fraction = 0.25 + ((i % 15) as f32) * 0.05;
            let hp_byte = PackedEntityState::hp_byte_from_fraction(hp_fraction);

            binary_entities.push(CompactEntityDelta {
                entity_id: 1_000 + i as u64,
                position: pos,
                yaw,
                state: PackedEntityState {
                    pvp_flag,
                    uniform,
                    is_jumping: i % 4 == 0,
                    hp_byte,
                },
                zone_id: 1,
            });

            json_entities.push(JsonReplicatedPlayer {
                entity: JsonEntityId {
                    id: 1_000 + i as u64,
                    generation: 1,
                },
                name: format!("SiegeDefender_{:04}", i),
                zone_id: 1,
                position: pos,
                yaw,
                uniform: match uniform {
                    ProfessionUniform::CombatArmor => "CombatArmor",
                    ProfessionUniform::MinersOutfit => "MinersOutfit",
                    ProfessionUniform::LumberjackGear => "LumberjackGear",
                    ProfessionUniform::SkinnersGear => "SkinnersGear",
                    ProfessionUniform::BlacksmithApron => "BlacksmithApron",
                    ProfessionUniform::WeaversRobes => "WeaversRobes",
                },
                pvp_state: match pvp_flag {
                    PvpFlagState::Neutral => JsonPvpState::Neutral,
                    PvpFlagState::Flagged => JsonPvpState::Flagged {
                        remaining_secs: 42.5,
                    },
                    PvpFlagState::Chaotic => JsonPvpState::Chaotic {
                        karma: 360,
                        pk_count: 1,
                    },
                },
                hp_fraction,
                ore_mined: (i as u32) * 3,
            });
        }

        let batch = BinaryServerPacket::WorldDeltaBatch {
            tick: 98_765,
            world_hour: 14.75,
            zone_id: 1,
            anchor_pos,
            entities: binary_entities.clone(),
        };

        let binary_frame = batch.encode().expect("encode WorldDeltaBatch");
        assert_eq!(
            binary_frame.len(),
            FRAME_HEADER_LEN + WORLD_DELTA_HEADER_BYTES + player_count * ENTITY_DELTA_RECORD_BYTES
        );
        assert_eq!(ENTITY_DELTA_RECORD_BYTES, 20);

        let json_msg = JsonServerMessage::WorldDelta {
            tick: 98_765,
            world_hour: 14.75,
            zone: JsonZoneDescriptor {
                id: 1,
                name: "Redridge Contested Mine & Wilds (Zone 1)",
                is_safe_town: false,
            },
            safe_scale: Some([1.5, 1.2, 1.5]),
            nearby_players: json_entities,
        };
        let mut json_ndjson = serde_json::to_vec(&json_msg).expect("json serialize");
        json_ndjson.push(b'\n');

        let ratio = json_ndjson.len() as f64 / binary_frame.len() as f64;
        println!(
            "WorldDeltaBatch ({} entities): binary={} B vs serde_json NDJSON={} B => {:.2}x smaller",
            player_count,
            binary_frame.len(),
            json_ndjson.len(),
            ratio
        );
        assert!(
            ratio >= 8.0,
            "expected >= 8.0x reduction (and >= 6.0x required), got {:.2}x (bin={} json={})",
            ratio,
            binary_frame.len(),
            json_ndjson.len()
        );

        let decoded = BinaryServerPacket::decode(&binary_frame).expect("decode WorldDeltaBatch");
        let BinaryServerPacket::WorldDeltaBatch {
            tick,
            world_hour,
            zone_id,
            anchor_pos: dec_anchor,
            entities: dec_entities,
        } = decoded
        else {
            panic!("expected WorldDeltaBatch");
        };
        assert_eq!(tick, 98_765);
        assert_eq!(zone_id, 1);
        assert!((world_hour - 14.75).abs() <= 0.001);
        for axis in 0..3 {
            assert!((dec_anchor[axis] - anchor_pos[axis]).abs() <= 0.006);
        }
        assert_eq!(dec_entities.len(), binary_entities.len());
        for (orig, dec) in binary_entities.iter().zip(dec_entities.iter()) {
            assert_eq!(orig.entity_id, dec.entity_id);
            assert_eq!(orig.state, dec.state);
            assert_eq!(orig.zone_id, dec.zone_id);
            assert!(circular_angle_diff(orig.yaw, dec.yaw) <= 0.0002);
            for axis in 0..3 {
                assert!(
                    (orig.position[axis] - dec.position[axis]).abs() <= 0.006,
                    "axis {} error too high: orig={} dec={}",
                    axis,
                    orig.position[axis],
                    dec.position[axis]
                );
            }
        }
    }

    #[test]
    fn zero_copy_stream_framing_and_delta_view_work_without_allocations() {
        let mut stream = Vec::new();
        let pkt1 = BinaryServerPacket::Pong {
            client_time_ms: 100,
            server_time_ms: 112,
            nonce: 9,
        };
        let pkt2 = BinaryServerPacket::WorldDeltaBatch {
            tick: 55,
            world_hour: 21.5,
            zone_id: 0,
            anchor_pos: [10.0, 0.9, -20.0],
            entities: vec![
                CompactEntityDelta {
                    entity_id: 7,
                    position: [12.5, 0.9, -18.25],
                    yaw: 1.5,
                    state: PackedEntityState {
                        pvp_flag: PvpFlagState::Neutral,
                        uniform: ProfessionUniform::MinersOutfit,
                        is_jumping: false,
                        hp_byte: 255,
                    },
                    zone_id: 0,
                },
                CompactEntityDelta {
                    entity_id: 8,
                    position: [5.0, 2.4, -22.0],
                    yaw: 4.2,
                    state: PackedEntityState {
                        pvp_flag: PvpFlagState::Chaotic,
                        uniform: ProfessionUniform::CombatArmor,
                        is_jumping: true,
                        hp_byte: 120,
                    },
                    zone_id: 0,
                },
            ],
        };

        pkt1.encode_into(&mut stream).unwrap();
        let split_offset = stream.len();
        pkt2.encode_into(&mut stream).unwrap();

        let (hdr1, payload1, rest1) = extract_frame(&stream).unwrap();
        assert_eq!(hdr1.opcode, server_opcode::PONG);
        assert_eq!(payload1.len(), 20);
        assert_eq!(rest1.len(), stream.len() - split_offset);

        let view = decode_world_delta_view(rest1).unwrap();
        assert_eq!(view.tick, 55);
        assert_eq!(view.entity_count, 2);
        let records: Vec<CompactEntityDelta> = view.records().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].entity_id, 7);
        assert_eq!(records[1].entity_id, 8);
        assert!(records[1].state.is_jumping);
    }

    #[test]
    fn rejects_truncated_invalid_opcode_wrong_version_and_oversized_dos_frames() {
        // 1. Truncated header (< 4 bytes)
        assert!(matches!(
            BinaryClientPacket::decode(&[PROTOCOL_MAGIC_VERSION, client_opcode::PING]),
            Err(ProtoError::TruncatedFrame {
                expected: 4,
                actual: 2
            })
        ));

        // 2. Truncated payload (declared 12 bytes, only 6 bytes present)
        let truncated = [PROTOCOL_MAGIC_VERSION, client_opcode::PING, 12, 0, 1, 2];
        assert!(matches!(
            BinaryClientPacket::decode(&truncated),
            Err(ProtoError::TruncatedFrame {
                expected: 16,
                actual: 6
            })
        ));

        // 3. Invalid magic/version byte
        let bad_ver = [0xFF, client_opcode::PING, 0, 0];
        assert!(matches!(
            BinaryClientPacket::decode(&bad_ver),
            Err(ProtoError::InvalidVersion {
                expected: PROTOCOL_MAGIC_VERSION,
                actual: 0xFF
            })
        ));

        // 4. Invalid opcode & cross-direction opcode isolation
        let bad_op = [PROTOCOL_MAGIC_VERSION, 0x7E, 0, 0];
        assert_eq!(
            BinaryClientPacket::decode(&bad_op),
            Err(ProtoError::InvalidOpcode(0x7E))
        );
        let client_ping = BinaryClientPacket::Ping {
            client_time_ms: 1,
            nonce: 2,
        }
        .encode()
        .unwrap();
        assert_eq!(
            BinaryServerPacket::decode(&client_ping),
            Err(ProtoError::InvalidOpcode(client_opcode::PING))
        );

        // 5. PayloadTooLarge via oversized header len (65_535 > MAX_PAYLOAD_BYTES 65_532)
        let huge_hdr = [PROTOCOL_MAGIC_VERSION, client_opcode::PING, 0xFF, 0xFF];
        assert!(matches!(
            BinaryClientPacket::decode(&huge_hdr),
            Err(ProtoError::PayloadTooLarge {
                size: 65_535,
                max: MAX_PAYLOAD_BYTES
            })
        ));

        // 6. PayloadTooLarge via raw >64 KB DoS buffer
        let raw_dos = vec![PROTOCOL_MAGIC_VERSION; MAX_FRAME_BYTES + 128];
        assert!(matches!(
            BinaryServerPacket::decode(&raw_dos),
            Err(ProtoError::PayloadTooLarge { .. })
        ));

        // 7. PayloadTooLarge on encode (4,000 entities = 80 KB > 64 KB cap)
        let too_many = (0..4_000u64)
            .map(|id| CompactEntityDelta {
                entity_id: id,
                position: [0.0, 0.0, 0.0],
                yaw: 0.0,
                state: PackedEntityState::default(),
                zone_id: 0,
            })
            .collect();
        let oversized_batch = BinaryServerPacket::WorldDeltaBatch {
            tick: 1,
            world_hour: 12.0,
            zone_id: 0,
            anchor_pos: [0.0, 0.0, 0.0],
            entities: too_many,
        };
        assert!(matches!(
            oversized_batch.encode(),
            Err(ProtoError::PayloadTooLarge { .. })
        ));

        // 8. Spoofed entity_count in WorldDeltaBatch rejected before allocation
        let mut spoof = Vec::new();
        spoof.extend_from_slice(&[PROTOCOL_MAGIC_VERSION, server_opcode::WORLD_DELTA_BATCH]);
        spoof.extend_from_slice(&(WORLD_DELTA_HEADER_BYTES as u16).to_le_bytes());
        spoof.extend_from_slice(&1u64.to_le_bytes()); // tick
        spoof.extend_from_slice(&0u16.to_le_bytes()); // world_hour_q
        spoof.extend_from_slice(&0u16.to_le_bytes()); // zone_id
        spoof.extend_from_slice(&[0u8; 12]); // anchor_cm
        spoof.extend_from_slice(&5_000u16.to_le_bytes()); // spoofed 5,000 entities with 0 bytes left!
        assert!(matches!(
            BinaryServerPacket::decode(&spoof),
            Err(ProtoError::EntityCountMismatch {
                declared: 5_000,
                ..
            })
        ));

        // 9. Trailing bytes & NonFiniteFloat rejected
        let mut trailing = client_ping.clone();
        trailing.push(0x00);
        assert!(matches!(
            BinaryClientPacket::decode(&trailing),
            Err(ProtoError::TrailingBytes { .. })
        ));
        let nan_pkt = BinaryClientPacket::MoveInput {
            seq: 1,
            timestamp_ms: 10,
            position: [f32::NAN, 0.0, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        };
        assert_eq!(nan_pkt.encode(), Err(ProtoError::NonFiniteFloat));
    }

    #[test]
    fn movement_validator_allows_legitimate_sprint_and_jump_arcs() {
        let mut validator = MovementValidator::default();
        let pid = 42;
        validator.register_player(pid, [0.0, 0.0, 0.0], 1_000);

        // Walking at ~5.8 m/s (<= 6.0)
        assert!(validator
            .validate_move(
                pid,
                MoveSample {
                    position: [0.58, 0.0, 0.0],
                    timestamp_ms: 1_100,
                    is_sprinting: false,
                    is_jumping: false,
                },
            )
            .is_ok());

        // Sprinting + parabolic jump arc across 6 frames at 8.5 m/s horizontal
        let jump_arc = [
            (1_200, [1.43, 0.85, 0.0], true),
            (1_300, [2.28, 1.45, 0.0], true),
            (1_400, [3.13, 1.75, 0.0], true),
            (1_500, [3.98, 1.65, 0.0], true),
            (1_600, [4.83, 1.05, 0.0], true),
            (1_700, [5.68, 0.00, 0.0], false),
        ];
        for (ts, pos, jumping) in jump_arc {
            assert!(
                validator
                    .validate_move(
                        pid,
                        MoveSample {
                            position: pos,
                            timestamp_ms: ts,
                            is_sprinting: true,
                            is_jumping: jumping,
                        },
                    )
                    .is_ok(),
                "legitimate jump frame at {}ms should pass",
                ts
            );
        }

        assert_eq!(validator.strikes(pid), 0);
        assert_eq!(validator.last_accepted(pid), Some(([5.68, 0.0, 0.0], 1_700)));
    }

    #[test]
    fn movement_validator_rejects_speedhack_teleport_flyhack_and_tracks_strikes() {
        let mut validator = MovementValidator::default();
        let pid = 777;
        validator.register_player(pid, [0.0, 0.9, 0.0], 1_000);

        // 1. Walking speedhack: 1.5m in 100ms = 15 m/s (> 6.0 * 1.18 + 1.25 = 8.33 m/s)
        let err1 = validator
            .validate_move(
                pid,
                MoveSample {
                    position: [1.5, 0.9, 0.0],
                    timestamp_ms: 1_100,
                    is_sprinting: false,
                    is_jumping: false,
                },
            )
            .unwrap_err();
        assert!(matches!(err1, MovementRejection::SpeedHack { .. }));
        assert_eq!(validator.strikes(pid), 1);
        // Must NOT advance last_accepted on rejected packet (anti-inching)
        assert_eq!(validator.last_accepted(pid), Some(([0.0, 0.9, 0.0], 1_000)));

        // 2. Sprinting speedhack: 3.6m in 200ms since last_accepted(1_000) = 18 m/s (> 8.7 * 1.18 + 1.25 = 11.516 m/s)
        let err2 = validator
            .validate_move(
                pid,
                MoveSample {
                    position: [3.6, 0.9, 0.0],
                    timestamp_ms: 1_200,
                    is_sprinting: true,
                    is_jumping: false,
                },
            )
            .unwrap_err();
        assert!(matches!(err2, MovementRejection::SpeedHack { .. }));
        assert_eq!(validator.strikes(pid), 2);

        // 3. Illegal teleport even with a large 10-second dt (50m > max_single_step_m 24m)
        let err3 = validator
            .validate_move(
                pid,
                MoveSample {
                    position: [50.0, 0.9, 0.0],
                    timestamp_ms: 11_000,
                    is_sprinting: true,
                    is_jumping: false,
                },
            )
            .unwrap_err();
        assert!(matches!(err3, MovementRejection::IllegalTeleport { .. }));
        assert_eq!(validator.strikes(pid), 3);

        // 4. Vertical flyhack without jumping (+6m up in 1s)
        let err4 = validator
            .validate_move(
                pid,
                MoveSample {
                    position: [1.0, 6.9, 0.0],
                    timestamp_ms: 2_000,
                    is_sprinting: false,
                    is_jumping: false,
                },
            )
            .unwrap_err();
        assert!(matches!(err4, MovementRejection::VerticalExploit { .. }));
        assert_eq!(validator.strikes(pid), 4);
        assert!(!validator.should_kick(pid));

        // 5. Timestamp regression triggers 5th strike -> should_kick becomes true
        let err5 = validator
            .validate_move(
                pid,
                MoveSample {
                    position: [0.1, 0.9, 0.0],
                    timestamp_ms: 900,
                    is_sprinting: false,
                    is_jumping: false,
                },
            )
            .unwrap_err();
        assert!(matches!(err5, MovementRejection::TimestampRegression { .. }));
        assert_eq!(validator.strikes(pid), 5);
        assert!(validator.should_kick(pid));
    }

    #[test]
    fn movement_validator_honors_server_zone_handoffs_only_when_matching_and_unexpired() {
        let mut validator = MovementValidator::default();
        let pid = 99;
        validator.register_player(pid, [25.0, 0.9, 0.0], 1_000);

        // Grant seamless zone handoff to Redridge Mine arrival coordinates before 3_000ms
        validator.grant_zone_handoff(pid, [320.0, 2.0, -140.0], 3.0, 3_000);

        // Cheater tries to hijack the pending handoff to teleport elsewhere -> rejected!
        let spoof = validator.validate_move(
            pid,
            MoveSample {
                position: [999.0, 2.0, 999.0],
                timestamp_ms: 1_500,
                is_sprinting: false,
                is_jumping: false,
            },
        );
        assert!(matches!(spoof, Err(MovementRejection::IllegalTeleport { .. })));

        // Legitimate client arrives at granted handoff coordinates -> accepted & consumes token!
        assert!(validator
            .validate_move(
                pid,
                MoveSample {
                    position: [320.4, 2.0, -139.6],
                    timestamp_ms: 1_600,
                    is_sprinting: false,
                    is_jumping: false,
                },
            )
            .is_ok());

        // Subsequent ungranted 200m teleport is rejected
        assert!(matches!(
            validator.validate_move(
                pid,
                MoveSample {
                    position: [520.0, 2.0, -139.6],
                    timestamp_ms: 1_700,
                    is_sprinting: false,
                    is_jumping: false,
                },
            ),
            Err(MovementRejection::IllegalTeleport { .. })
        ));

        // Expired handoff is NOT honored
        validator.grant_zone_handoff(pid, [600.0, 2.0, 0.0], 3.0, 2_000);
        assert!(matches!(
            validator.validate_move(
                pid,
                MoveSample {
                    position: [600.0, 2.0, 0.0],
                    timestamp_ms: 2_500,
                    is_sprinting: false,
                    is_jumping: false,
                },
            ),
            Err(MovementRejection::IllegalTeleport { .. })
        ));
    }

    #[test]
    fn token_bucket_rate_limiter_enforces_burst_refill_and_500_player_siege_flood() {
        let mut bucket = TokenBucketRateLimiter::new(10, 25.0);
        let t0 = 1_000_000u64;

        // Initial burst of 10 passes
        for _ in 0..10 {
            assert!(bucket.allow(t0));
        }
        // Immediate flood at t0 is dropped
        for _ in 0..50 {
            assert!(!bucket.allow(t0));
        }
        assert_eq!(bucket.accepted_count(), 10);
        assert_eq!(bucket.dropped_count(), 50);

        // Clock skew backward does not panic or grant phantom tokens
        assert!(!bucket.allow(t0 - 500));

        // Advance 200ms -> 0.2s * 25 tokens/s = 5 tokens refilled
        let t1 = t0 + 200;
        for _ in 0..5 {
            assert!(bucket.allow(t1));
        }
        assert!(!bucket.allow(t1));

        // Idle for 10 seconds -> capped at max_burst (10)
        let t2 = t1 + 10_000;
        assert!((bucket.peek_tokens(t2) - 10.0).abs() < 1e-6);

        // 500-player Castle Siege DoS simulation over 1 second (20 x 50ms ticks):
        // - 490 legitimate clients send 1 packet every 50ms (20 pkt/s)
        // - 10 DoS attackers flood 50 packets every 50ms (1,000 pkt/s)
        let mut sockets: Vec<TokenBucketRateLimiter> = (0..500)
            .map(|_| TokenBucketRateLimiter::new(30, 25.0))
            .collect();
        let mut legit_accepted = 0u64;
        let mut legit_dropped = 0u64;
        let mut flood_accepted = 0u64;
        let mut flood_dropped = 0u64;

        for tick in 0..20u64 {
            let now = 2_000_000 + tick * 50;
            for (idx, sock) in sockets.iter_mut().enumerate() {
                if idx < 490 {
                    if sock.allow(now) {
                        legit_accepted += 1;
                    } else {
                        legit_dropped += 1;
                    }
                } else {
                    for _ in 0..50 {
                        if sock.allow(now) {
                            flood_accepted += 1;
                        } else {
                            flood_dropped += 1;
                        }
                    }
                }
            }
        }

        assert_eq!(legit_accepted, 490 * 20);
        assert_eq!(legit_dropped, 0);
        // Each attacker had burst 30 + ~24 refilled over 950ms = ~54 accepted out of 1,000 sent
        assert!(flood_dropped > 9_000);
        assert!(flood_accepted < 600);
    }

    fn make_actor(entity_id: u64, x: f32, z: f32) -> AuthoritativeEntitySnapshot {
        AuthoritativeEntitySnapshot {
            entity_id,
            position: [x, 1.0, z],
            yaw: 0.5,
            state: PackedEntityState {
                pvp_flag: PvpFlagState::Flagged,
                uniform: ProfessionUniform::CombatArmor,
                is_jumping: false,
                hp_byte: 240,
            },
            zone_id: 1,
            display_label: format!("SiegeActor_{}", entity_id),
            is_estate_guard: false,
            estate_id: None,
            hidden_guard_tier: None,
        }
    }

    fn make_estate_guard(
        entity_id: u64,
        estate_id: u64,
        tier: u8,
        secret_label: &str,
        pos: [f32; 3],
    ) -> AuthoritativeEntitySnapshot {
        AuthoritativeEntitySnapshot {
            entity_id,
            position: pos,
            yaw: 1.25,
            state: PackedEntityState {
                pvp_flag: PvpFlagState::Neutral,
                uniform: ProfessionUniform::CombatArmor,
                is_jumping: false,
                hp_byte: 255,
            },
            zone_id: 2,
            display_label: secret_label.to_string(),
            is_estate_guard: true,
            estate_id: Some(estate_id),
            hidden_guard_tier: Some(tier),
        }
    }

    #[test]
    fn siege_500_actors_compress_to_exact_96_cap_and_steady_staggered_load() {
        let viewer_id = 99_999u64;
        let viewer_pos = [0.0, 1.0, 0.0];
        let perms = ViewerPermissions::new(viewer_id);
        let mut replicator = ViewerReplicator::new(viewer_id);

        // 500 actors packed around a 50 m Castle Siege gate (radii 4 m..=54 m)
        let candidates: Vec<AuthoritativeEntitySnapshot> = (1..=500u64)
            .map(|id| {
                let angle = (id as f32) * 0.41;
                let radius = 4.0 + (id as f32) * 0.1;
                make_actor(id, angle.cos() * radius, angle.sin() * radius)
            })
            .collect();

        // Tick 0: zero-latency initial baseline population replicates all 96 newly entered
        // actors immediately (32 Near + 32 Mid + 32 Far) within the 4 KiB burst without shedding.
        let init_out = replicator.step_tick(0, 9_950, viewer_pos, &perms, &candidates);
        assert_eq!(init_out.active_counts.near, NEAR_SLOTS);
        assert_eq!(init_out.active_counts.mid, MID_SLOTS);
        assert_eq!(init_out.active_counts.far, FAR_SLOTS);
        assert_eq!(init_out.entered_entities.len(), MAX_REPLICATED_ACTORS);
        assert_eq!(init_out.due_movement_count, MAX_REPLICATED_ACTORS);
        assert_eq!(
            init_out.transmit_plan.sent_movements.len(),
            MAX_REPLICATED_ACTORS
        );
        assert_eq!(init_out.transmit_plan.shed_far, 0);
        assert_eq!(init_out.transmit_plan.shed_mid, 0);
        assert_eq!(init_out.transmit_plan.shed_near, 0);

        let mut per_actor_sends: std::collections::HashMap<u64, u32> =
            std::collections::HashMap::new();
        let mut min_due = usize::MAX;
        let mut max_due = 0usize;
        let mut total_bytes_1s = 0usize;

        // Simulate 20 steady-state ticks = 1 full second at 20 Hz (50 ms per tick)
        for tick in 1..=20u64 {
            let now_ms = 10_000 + (tick - 1) * 50;
            let out = replicator.step_tick(tick, now_ms, viewer_pos, &perms, &candidates);

            assert_eq!(out.active_counts.near, NEAR_SLOTS);
            assert_eq!(out.active_counts.mid, MID_SLOTS);
            assert_eq!(out.active_counts.far, FAR_SLOTS);
            assert_eq!(out.active_counts.total(), MAX_REPLICATED_ACTORS);
            assert_eq!(out.transmit_plan.shed_far, 0);
            assert_eq!(out.transmit_plan.shed_mid, 0);
            assert_eq!(out.transmit_plan.shed_near, 0);
            assert!(!out.transmit_plan.should_disconnect);

            min_due = min_due.min(out.due_movement_count);
            max_due = max_due.max(out.due_movement_count);
            total_bytes_1s += out.transmit_plan.bytes_spent;

            for mv in &out.transmit_plan.sent_movements {
                *per_actor_sends.entry(mv.entity_id).or_insert(0) += 1;
            }
        }

        // Exact 96 unique actors replicated; 404 excluded
        assert_eq!(per_actor_sends.len(), MAX_REPLICATED_ACTORS);
        // Verify exact tier send frequencies over 20 ticks (1s):
        // Near = 20 Hz (20 sends), Mid = 5 Hz (5 sends), Far = 2 Hz (2 sends).
        for (entity_id, count) in &per_actor_sends {
            match replicator.active_tier(*entity_id).expect("active") {
                ReplicationTier::Near => assert_eq!(*count, 20),
                ReplicationTier::Mid => assert_eq!(*count, 5),
                ReplicationTier::Far => assert_eq!(*count, 2),
            }
        }

        // Verify staggered distribution (average ~43.2/tick; never a 96-actor burst spike)
        assert!(
            min_due >= 35 && max_due <= 54,
            "expected steady staggered load around 43.2/tick, got min={} max={}",
            min_due,
            max_due
        );
        // Verify 1 second of binary egress comfortably fits inside 24 KiB/s
        assert!(
            total_bytes_1s < CLIENT_BYTE_BUDGET_PER_SEC,
            "1s egress {} B exceeded 24 KiB/s ({} B)",
            total_bytes_1s,
            CLIENT_BYTE_BUDGET_PER_SEC
        );
    }

    #[test]
    fn priority_ranking_prefers_direct_interaction_and_combat_threat_over_closer_bystanders() {
        let viewer_id = 5000u64;
        let viewer_pos = [0.0, 1.0, 0.0];
        let mut perms = ViewerPermissions::new(viewer_id);
        perms.direct_interaction_entity = Some(901);
        perms.combat_threat_entities.insert(902);

        let mut candidates: Vec<AuthoritativeEntitySnapshot> = (1..=120u64)
            .map(|id| make_actor(id, 3.0 + (id as f32) * 0.15, 0.0))
            .collect();
        // Direct target & combat threat are 95 m away (much farther than all 120 bystanders)
        candidates.push(make_actor(901, 95.0, 0.0));
        candidates.push(make_actor(902, 96.0, 0.0));

        let mut replicator = ViewerReplicator::new(viewer_id);
        let out = replicator.step_tick(0, 1_000, viewer_pos, &perms, &candidates);

        assert_eq!(out.active_counts.total(), MAX_REPLICATED_ACTORS);
        assert_eq!(replicator.active_tier(901), Some(ReplicationTier::Near));
        assert_eq!(replicator.active_tier(902), Some(ReplicationTier::Near));
    }

    #[test]
    fn incumbent_swap_hysteresis_prevents_castle_gate_boundary_flicker() {
        let viewer_id = 99_042u64;
        let viewer_pos = [0.0, 1.0, 0.0];
        let perms = ViewerPermissions::new(viewer_id);
        let mut replicator = ViewerReplicator::new(viewer_id);

        // Seat 96 incumbents at distances 10.0m..57.5m (slot #96 is entity 96 at 50.0 m)
        let mut candidates: Vec<AuthoritativeEntitySnapshot> = (1..=95u64)
            .map(|id| make_actor(id, 10.0 + (id as f32) * 0.25, 0.0))
            .collect();
        candidates.push(make_actor(96, 50.0, 0.0));
        // Challenger #97 starts just outside at 50.5 m
        candidates.push(make_actor(97, 50.5, 0.0));

        let out0 = replicator.step_tick(0, 1_000, viewer_pos, &perms, &candidates);
        assert_eq!(out0.active_counts.total(), MAX_REPLICATED_ACTORS);
        assert!(replicator.active_tier(96).is_some());
        assert!(replicator.active_tier(97).is_none());

        // Challenger jitters closer than 50.0 m (49.5 -> 48.0 -> 47.2 m), still within
        // the 3.0 m INCUMBENT_DISTANCE_MARGIN_M -> ZERO flickering swaps!
        for (i, challenger_dist) in [49.5f32, 48.5, 47.2, 49.0, 47.1].iter().enumerate() {
            candidates[96].position[0] = *challenger_dist;
            let tick = (i + 1) as u64;
            let out = replicator.step_tick(tick, 1_000 + tick * 50, viewer_pos, &perms, &candidates);
            assert!(
                out.entered_entities.is_empty() && out.left_entities.is_empty(),
                "unexpected boundary flicker at challenger_dist={}: entered={:?} left={:?}",
                challenger_dist,
                out.entered_entities,
                out.left_entities
            );
            assert!(replicator.active_tier(96).is_some());
            assert!(replicator.active_tier(97).is_none());
        }

        // Challenger crosses strictly past the 3.0 m margin (46.5 m < 50.0 - 3.0 = 47.0 m) -> swaps in!
        candidates[96].position[0] = 46.5;
        let out_swap = replicator.step_tick(10, 1_500, viewer_pos, &perms, &candidates);
        assert_eq!(out_swap.entered_entities, vec![97]);
        assert_eq!(out_swap.left_entities, vec![96]);
        assert!(replicator.active_tier(97).is_some());
        assert!(replicator.active_tier(96).is_none());

        // Now entity 97 is the incumbent; even if entity 96 moves to 45.0 m (within 3.0 m of 46.5),
        // it will NOT immediately bounce back!
        candidates[95].position[0] = 45.0;
        let out_hold = replicator.step_tick(11, 1_550, viewer_pos, &perms, &candidates);
        assert!(out_hold.entered_entities.is_empty());
        assert!(out_hold.left_entities.is_empty());
        assert!(replicator.active_tier(97).is_some());
    }

    #[test]
    fn latest_wins_movement_never_queues_stale_positions_after_shed() {
        let viewer_id = 7u64;
        let viewer_pos = [0.0, 1.0, 0.0];
        let perms = ViewerPermissions::new(viewer_id);
        let mut replicator = ViewerReplicator::new(viewer_id);

        // Tick 0: stall socket (0 bytes writable) so movement at x=5.0 is shed
        let snap_stale = vec![make_actor(10, 5.0, 0.0)];
        let out0 = replicator.step_tick_with_socket_cap(0, 1_000, 0, viewer_pos, &perms, &snap_stale);
        assert_eq!(out0.transmit_plan.sent_movements.len(), 0);
        assert_eq!(out0.transmit_plan.shed_near, 1);

        // Tick 1: actor moved to x=9.5 and socket opens -> emits ONLY the latest x=9.5 (never stale 5.0)
        let snap_fresh = vec![make_actor(10, 9.5, 0.0)];
        let out1 = replicator.step_tick(1, 1_050, viewer_pos, &perms, &snap_fresh);
        assert_eq!(out1.transmit_plan.sent_movements.len(), 1);
        assert!((out1.transmit_plan.sent_movements[0].record.position[0] - 9.5).abs() < 1e-6);
    }

    #[test]
    fn pre_baseline_hidden_guard_redaction_blocks_leaks_across_json_binary_and_full_resync() {
        let scout_id = 808u64;
        let estate_id = 7001u64;
        let secret_tier = 5u8;
        let secret_label = "Shadowbane Tier-5 Anti-Stealth Sentinel";

        let scout_perms = ViewerPermissions::new(scout_id);
        let candidates = vec![make_estate_guard(
            3001,
            estate_id,
            secret_tier,
            secret_label,
            [12.0, 1.0, -4.0],
        )];

        // 1. Pre-baseline redaction during normal tick replication
        let mut replicator = ViewerReplicator::new(scout_id);
        let out = replicator.step_tick(0, 1_000, [0.0, 1.0, 0.0], &scout_perms, &candidates);
        assert_eq!(out.transmit_plan.sent_movements.len(), 1);
        let baseline_rec = replicator.baseline_record(3001).expect("guard in baseline");
        assert_eq!(baseline_rec.hidden_guard_tier, None);
        assert_eq!(baseline_rec.display_label, REDACTED_GUARD_LABEL);

        // 2. Full resync ALSO passes through the exact same pre-baseline redaction gate
        let resync_records = replicator.build_full_resync([0.0, 1.0, 0.0], &scout_perms, &candidates);
        assert_eq!(resync_records.len(), 1);
        assert_eq!(resync_records[0].hidden_guard_tier, None);
        assert_eq!(resync_records[0].display_label, REDACTED_GUARD_LABEL);

        // 3. Serialize EstateGuardView on BOTH JsonNdjson and CompactBinary -> zero tier/label leak
        let guard_view = CanonicalServerEvent::EstateGuardView {
            estate_id,
            guards: resync_records,
        };

        let json_wire = encode_server_event(WireCodec::JsonNdjson, &guard_view).expect("json encode");
        let json_str = std::str::from_utf8(&json_wire).expect("utf8 json");
        assert!(!json_str.contains("Shadowbane"));
        assert!(!json_str.contains("Anti-Stealth"));
        assert!(!json_str.contains("hidden_guard_tier"));
        assert!(json_str.contains(REDACTED_GUARD_LABEL));
        let dec_json = decode_server_event(WireCodec::JsonNdjson, &json_wire).expect("json decode");
        let CanonicalServerEvent::EstateGuardView {
            guards: json_guards,
            ..
        } = dec_json
        else {
            panic!("expected EstateGuardView");
        };
        assert_eq!(json_guards[0].hidden_guard_tier, None);
        assert_eq!(json_guards[0].display_label, REDACTED_GUARD_LABEL);

        let bin_wire =
            encode_server_event(WireCodec::CompactBinary, &guard_view).expect("binary encode");
        assert!(
            !bin_wire
                .windows(b"Shadowbane".len())
                .any(|w| w == b"Shadowbane"),
            "secret guard label leaked into binary wire bytes"
        );
        let dec_bin =
            decode_server_event(WireCodec::CompactBinary, &bin_wire).expect("binary decode");
        let CanonicalServerEvent::EstateGuardView {
            guards: bin_guards,
            ..
        } = dec_bin
        else {
            panic!("expected EstateGuardView");
        };
        assert_eq!(bin_guards[0].hidden_guard_tier, None);
        assert_eq!(bin_guards[0].display_label, REDACTED_GUARD_LABEL);
    }

    #[test]
    fn pre_baseline_guard_filter_allows_estate_owner_coowner_and_active_combatant_only() {
        let estate_id = 7001u64;
        let guard_a = make_estate_guard(3001, estate_id, 4, "Crimson Watch Tier-4", [5.0, 1.0, 0.0]);
        let guard_b = make_estate_guard(3002, estate_id, 5, "Void Sight Tier-5", [8.0, 1.0, 0.0]);

        // Co-owner sees BOTH guards' hidden tiers
        let mut co_owner_perms = ViewerPermissions::new(101);
        co_owner_perms.owned_or_co_owned_estates.insert(estate_id);
        let vis_owner_a = filter_entity_for_viewer(&guard_a, &co_owner_perms);
        let vis_owner_b = filter_entity_for_viewer(&guard_b, &co_owner_perms);
        assert_eq!(vis_owner_a.hidden_guard_tier, Some(4));
        assert_eq!(vis_owner_a.display_label, "Crimson Watch Tier-4");
        assert_eq!(vis_owner_b.hidden_guard_tier, Some(5));
        assert_eq!(vis_owner_b.display_label, "Void Sight Tier-5");

        // Attacker in active combat ONLY with guard_a sees guard_a's tier, NOT guard_b's!
        let mut combatant_perms = ViewerPermissions::new(202);
        combatant_perms.active_combat_entities.insert(3001);
        let vis_atk_a = filter_entity_for_viewer(&guard_a, &combatant_perms);
        let vis_atk_b = filter_entity_for_viewer(&guard_b, &combatant_perms);
        assert_eq!(vis_atk_a.hidden_guard_tier, Some(4));
        assert_eq!(vis_atk_a.display_label, "Crimson Watch Tier-4");
        assert_eq!(vis_atk_b.hidden_guard_tier, None);
        assert_eq!(vis_atk_b.display_label, REDACTED_GUARD_LABEL);
    }

    #[test]
    fn client_byte_budget_sheds_far_then_mid_then_near_before_ordered_combat_events() {
        let mut budget = ClientSendBudget::default();
        assert_eq!(budget.bytes_per_sec(), CLIENT_BYTE_BUDGET_PER_SEC);
        assert_eq!(budget.burst_bytes(), CLIENT_BURST_BYTES);

        // Queue 3 ordered combat events totaling 3,000 bytes (out of 4,096 B initial burst -> 1,096 B left)
        for _ in 0..3 {
            budget.enqueue_ordered_event(1_000, vec![0xAB; 1_000]);
        }

        // Build due movements across all 3 tiers: each movement costs 100 B (plus 30 B batch header)
        // Remaining budget after 3,000 B ordered combat = 1,096 B:
        // - 30 B batch header -> 1,066 B left
        // - 8 Near @ 100 B = 800 B -> ALL 8 Near sent! (266 B left)
        // - 5 Mid @ 100 B -> 2 Mid sent (200 B), 3 Mid shed! (66 B left)
        // - 4 Far @ 100 B -> 0 Far sent, ALL 4 Far shed!
        let mut due = Vec::new();
        let dummy_rec = |id: u64| VisibleEntityRecord {
            entity_id: id,
            position: [0.0, 0.0, 0.0],
            yaw: 0.0,
            state: PackedEntityState::default(),
            zone_id: 1,
            display_label: String::new(),
            is_estate_guard: false,
            estate_id: None,
            hidden_guard_tier: None,
        };
        // Intentionally submit Far first, then Mid, then Near to verify tier priority sorting
        for id in 200..204 {
            due.push(ScheduledMovementUpdate {
                entity_id: id,
                tier: ReplicationTier::Far,
                record: dummy_rec(id),
                wire_bytes: 100,
            });
        }
        for id in 100..105 {
            due.push(ScheduledMovementUpdate {
                entity_id: id,
                tier: ReplicationTier::Mid,
                record: dummy_rec(id),
                wire_bytes: 100,
            });
        }
        for id in 1..9 {
            due.push(ScheduledMovementUpdate {
                entity_id: id,
                tier: ReplicationTier::Near,
                record: dummy_rec(id),
                wire_bytes: 100,
            });
        }

        let plan = budget.plan_tick(1_000, due, 30);
        assert_eq!(plan.sent_ordered_events.len(), 3);
        assert_eq!(budget.pending_ordered_count(), 0);
        assert!(!plan.should_disconnect);

        let sent_near = plan
            .sent_movements
            .iter()
            .filter(|m| m.tier == ReplicationTier::Near)
            .count();
        let sent_mid = plan
            .sent_movements
            .iter()
            .filter(|m| m.tier == ReplicationTier::Mid)
            .count();
        let sent_far = plan
            .sent_movements
            .iter()
            .filter(|m| m.tier == ReplicationTier::Far)
            .count();

        assert_eq!(sent_near, 8);
        assert_eq!(sent_mid, 2);
        assert_eq!(sent_far, 0);
        assert_eq!(plan.shed_near, 0);
        assert_eq!(plan.shed_mid, 3);
        assert_eq!(plan.shed_far, 4);
        assert_eq!(plan.bytes_spent, 3_000 + 30 + 10 * 100);
    }

    #[test]
    fn client_byte_budget_disconnects_stalled_client_past_250ms_ordered_queue_age() {
        let mut budget = ClientSendBudget::default();
        assert_eq!(budget.max_ordered_event_age_ms(), MAX_ORDERED_EVENT_AGE_MS);

        // Enqueue an ordered combat hit at t=5_000ms on a stalled socket (0 bytes writable)
        budget.enqueue_ordered_event(5_000, vec![0xCC; 64]);

        // At t=5_200ms (200ms <= 250ms): still within SLA, no disconnect yet
        let plan_200 = budget.plan_tick_with_socket_cap(5_200, 0, Vec::new(), 30);
        assert_eq!(plan_200.sent_ordered_events.len(), 0);
        assert_eq!(plan_200.oldest_pending_ordered_age_ms, 200);
        assert!(!plan_200.should_disconnect);
        assert!(!budget.should_disconnect());

        // At t=5_250ms (exact 250ms boundary <= 250ms): still not past 250ms
        let plan_250 = budget.plan_tick_with_socket_cap(5_250, 0, Vec::new(), 30);
        assert!(!plan_250.should_disconnect);

        // At t=5_251ms (251ms > 250ms): MUST flag should_disconnect = true!
        let plan_251 = budget.plan_tick_with_socket_cap(5_251, 0, Vec::new(), 30);
        assert!(plan_251.should_disconnect);
        assert!(budget.should_disconnect());
        assert!(budget.disconnect_reason().is_some());
    }

    #[test]
    fn canonical_client_commands_roundtrip_equivalently_across_json_and_binary() {
        let commands = vec![
            CanonicalClientCommand::Handshake {
                protocol_version: PROTOCOL_VERSION,
                preferred_codec: WireCodec::CompactBinary,
                session_token: "v1.42.9001.deadbeefcafebabe".to_string(),
            },
            CanonicalClientCommand::Move {
                seq: 11,
                timestamp_ms: 1_700_000_500,
                position: [12.34, 1.50, -45.67],
                yaw: 1.75,
                is_sprinting: true,
            },
            CanonicalClientCommand::Jump {
                seq: 12,
                timestamp_ms: 1_700_000_550,
                position: [-8.25, 2.75, 19.80],
                yaw: 4.10,
            },
            CanonicalClientCommand::CastSkill {
                skill: StarterSkill::MageBolt,
                target_entity: Some(4444),
                aim_yaw: 2.35,
            },
            CanonicalClientCommand::CastSkill {
                skill: StarterSkill::FighterStrike,
                target_entity: None,
                aim_yaw: 0.0,
            },
            CanonicalClientCommand::InspectEstateGuards { estate_id: 7001 },
            CanonicalClientCommand::ListAuction {
                item_id: 905,
                quantity: 12,
                buyout_copper: 150_000,
                duration_hours: 48,
            },
            CanonicalClientCommand::BuyAuction {
                listing_id: 88_001,
                max_copper: 200_000,
            },
            CanonicalClientCommand::Ping {
                client_time_ms: 55_555,
                nonce: 0x1234_5678,
            },
        ];

        for cmd in &commands {
            let json_bytes = encode_client_cmd(WireCodec::JsonNdjson, cmd).expect("json encode");
            assert!(json_bytes.ends_with(b"\n"));
            let from_json =
                decode_client_cmd(WireCodec::JsonNdjson, &json_bytes).expect("json decode");
            assert_eq!(&from_json, cmd);

            let bin_bytes = encode_client_cmd(WireCodec::CompactBinary, cmd).expect("bin encode");
            assert_eq!(bin_bytes[0], PROTOCOL_MAGIC_VERSION);
            let from_bin =
                decode_client_cmd(WireCodec::CompactBinary, &bin_bytes).expect("bin decode");

            match (cmd, &from_bin) {
                (
                    CanonicalClientCommand::Move {
                        seq: s1,
                        timestamp_ms: t1,
                        position: p1,
                        yaw: y1,
                        is_sprinting: sp1,
                    },
                    CanonicalClientCommand::Move {
                        seq: s2,
                        timestamp_ms: t2,
                        position: p2,
                        yaw: y2,
                        is_sprinting: sp2,
                    },
                ) => {
                    assert_eq!((s1, t1, sp1), (s2, t2, sp2));
                    for axis in 0..3 {
                        assert!((p1[axis] - p2[axis]).abs() <= 0.006);
                    }
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                (
                    CanonicalClientCommand::Jump {
                        seq: s1,
                        timestamp_ms: t1,
                        position: p1,
                        yaw: y1,
                    },
                    CanonicalClientCommand::Jump {
                        seq: s2,
                        timestamp_ms: t2,
                        position: p2,
                        yaw: y2,
                    },
                ) => {
                    assert_eq!((s1, t1), (s2, t2));
                    for axis in 0..3 {
                        assert!((p1[axis] - p2[axis]).abs() <= 0.006);
                    }
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                (
                    CanonicalClientCommand::CastSkill {
                        skill: sk1,
                        target_entity: tg1,
                        aim_yaw: y1,
                    },
                    CanonicalClientCommand::CastSkill {
                        skill: sk2,
                        target_entity: tg2,
                        aim_yaw: y2,
                    },
                ) => {
                    assert_eq!((sk1, tg1), (sk2, tg2));
                    assert!(circular_angle_diff(*y1, *y2) <= 0.0002);
                }
                _ => assert_eq!(cmd, &from_bin),
            }
        }
    }

    #[test]
    fn canonical_server_events_roundtrip_equivalently_across_json_and_binary() {
        let events = vec![
            CanonicalServerEvent::HandshakeAck {
                protocol_version: PROTOCOL_VERSION,
                negotiated_codec: WireCodec::CompactBinary,
                session_id: 9001,
                accepted: true,
                reason: None,
            },
            CanonicalServerEvent::HandshakeAck {
                protocol_version: PROTOCOL_VERSION,
                negotiated_codec: WireCodec::JsonNdjson,
                session_id: 0,
                accepted: false,
                reason: Some("invalid token".to_string()),
            },
            CanonicalServerEvent::WorldDelta {
                tick: 321,
                world_hour: 18.25,
                zone_id: 1,
                anchor_pos: [50.0, 1.0, -30.0],
                entities: vec![CompactEntityDelta {
                    entity_id: 77,
                    position: [52.5, 1.25, -28.0],
                    yaw: 3.14,
                    state: PackedEntityState {
                        pvp_flag: PvpFlagState::Chaotic,
                        uniform: ProfessionUniform::BlacksmithApron,
                        is_jumping: true,
                        hp_byte: 199,
                    },
                    zone_id: 1,
                }],
            },
            CanonicalServerEvent::EstateGuardView {
                estate_id: 7001,
                guards: vec![
                    VisibleEntityRecord {
                        entity_id: 3001,
                        position: [15.0, 1.0, -10.0],
                        yaw: 0.75,
                        state: PackedEntityState::default(),
                        zone_id: 2,
                        display_label: REDACTED_GUARD_LABEL.to_string(),
                        is_estate_guard: true,
                        estate_id: Some(7001),
                        hidden_guard_tier: None,
                    },
                    VisibleEntityRecord {
                        entity_id: 3002,
                        position: [18.5, 1.0, -12.25],
                        yaw: 2.5,
                        state: PackedEntityState::default(),
                        zone_id: 2,
                        display_label: "Royal Sentinel Tier-4".to_string(),
                        is_estate_guard: true,
                        estate_id: Some(7001),
                        hidden_guard_tier: Some(4),
                    },
                ],
            },
            CanonicalServerEvent::CombatEvent {
                attacker_id: 10,
                target_id: 20,
                skill: StarterSkill::FighterStrike,
                damage: 42.5,
                target_hp_byte: 180,
                lethal_kill: false,
                attacker_pvp: PvpFlagState::Flagged,
            },
            CanonicalServerEvent::AuctionReceipt {
                listing_id: 55_123,
                item_id: 404,
                quantity: 5,
                total_copper: 75_000,
                accepted: true,
                note: "Sold on Veldris Exchange".to_string(),
            },
            CanonicalServerEvent::ErrorNotice {
                code: 403,
                message: "Forbidden estate inspection".to_string(),
            },
            CanonicalServerEvent::Pong {
                client_time_ms: 1_000,
                server_time_ms: 1_018,
                nonce: 99,
            },
        ];

        for ev in &events {
            let json_bytes = encode_server_event(WireCodec::JsonNdjson, ev).expect("json encode");
            assert!(json_bytes.ends_with(b"\n"));
            let from_json =
                decode_server_event(WireCodec::JsonNdjson, &json_bytes).expect("json decode");
            assert_eq!(&from_json, ev);

            let bin_bytes =
                encode_server_event(WireCodec::CompactBinary, ev).expect("binary encode");
            assert_eq!(bin_bytes[0], PROTOCOL_MAGIC_VERSION);
            let from_bin =
                decode_server_event(WireCodec::CompactBinary, &bin_bytes).expect("binary decode");

            match (ev, &from_bin) {
                (
                    CanonicalServerEvent::WorldDelta {
                        tick: t1,
                        world_hour: h1,
                        zone_id: z1,
                        anchor_pos: a1,
                        entities: e1,
                    },
                    CanonicalServerEvent::WorldDelta {
                        tick: t2,
                        world_hour: h2,
                        zone_id: z2,
                        anchor_pos: a2,
                        entities: e2,
                    },
                ) => {
                    assert_eq!((t1, z1, e1.len()), (t2, z2, e2.len()));
                    assert!((h1 - h2).abs() <= 0.001);
                    for axis in 0..3 {
                        assert!((a1[axis] - a2[axis]).abs() <= 0.006);
                        assert!((e1[0].position[axis] - e2[0].position[axis]).abs() <= 0.006);
                    }
                    assert_eq!(e1[0].entity_id, e2[0].entity_id);
                    assert_eq!(e1[0].state, e2[0].state);
                    assert!(circular_angle_diff(e1[0].yaw, e2[0].yaw) <= 0.0002);
                }
                (
                    CanonicalServerEvent::EstateGuardView {
                        estate_id: id1,
                        guards: g1,
                    },
                    CanonicalServerEvent::EstateGuardView {
                        estate_id: id2,
                        guards: g2,
                    },
                ) => {
                    assert_eq!(id1, id2);
                    assert_eq!(g1.len(), g2.len());
                    for (a, b) in g1.iter().zip(g2.iter()) {
                        assert_eq!(a.entity_id, b.entity_id);
                        assert_eq!(a.state, b.state);
                        assert_eq!(a.zone_id, b.zone_id);
                        assert_eq!(a.display_label, b.display_label);
                        assert_eq!(a.is_estate_guard, b.is_estate_guard);
                        assert_eq!(a.estate_id, b.estate_id);
                        assert_eq!(a.hidden_guard_tier, b.hidden_guard_tier);
                        for axis in 0..3 {
                            assert!((a.position[axis] - b.position[axis]).abs() <= 0.006);
                        }
                        assert!(circular_angle_diff(a.yaw, b.yaw) <= 0.0002);
                    }
                }
                _ => assert_eq!(ev, &from_bin),
            }
        }
    }

    #[test]
    fn session_handshake_rejects_invalid_tokens_and_gates_gameplay_commands() {
        let secret = b"veldris-siege-auth-secret-key";
        let mut validator = SessionAuthValidator::with_signing_secret(secret.to_vec());
        validator
            .register_token("registered-alpha-token", 10, 1001)
            .expect("register token");

        let mut session = NegotiatedSession::new();
        assert!(!session.is_authenticated());

        // 1. Gameplay command before handshake MUST be rejected
        let pre_auth_move = CanonicalClientCommand::Move {
            seq: 1,
            timestamp_ms: 500,
            position: [0.0, 0.0, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        };
        assert_eq!(
            session.admit_command(&pre_auth_move, &validator),
            Err(SessionError::SessionNotAuthenticated)
        );

        // 2. Empty/whitespace token rejected
        assert_eq!(
            session.admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::CompactBinary,
                    session_token: "   ".to_string(),
                },
                &validator,
            ),
            Err(SessionError::EmptySessionToken)
        );

        // 3. Invalid/tampered token rejected
        assert_eq!(
            session.admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::CompactBinary,
                    session_token: "v1.42.9001.0000000000000000".to_string(),
                },
                &validator,
            ),
            Err(SessionError::InvalidSessionToken)
        );

        // 4. Unsupported protocol version rejected
        let signed_token = SessionAuthValidator::sign_token(42, 9001, secret);
        assert_eq!(
            session.admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION + 1,
                    preferred_codec: WireCodec::CompactBinary,
                    session_token: signed_token.clone(),
                },
                &validator,
            ),
            Err(SessionError::UnsupportedProtocolVersion {
                expected: PROTOCOL_VERSION,
                actual: PROTOCOL_VERSION + 1,
            })
        );

        // 5. Valid signed token succeeds and locks negotiated WireCodec once
        let ack = session
            .admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::CompactBinary,
                    session_token: signed_token.clone(),
                },
                &validator,
            )
            .expect("valid handshake")
            .expect("HandshakeAck");
        assert_eq!(
            ack,
            CanonicalServerEvent::HandshakeAck {
                protocol_version: PROTOCOL_VERSION,
                negotiated_codec: WireCodec::CompactBinary,
                session_id: 9001,
                accepted: true,
                reason: None,
            }
        );
        assert!(session.is_authenticated());
        assert_eq!(session.negotiated_codec(), Some(WireCodec::CompactBinary));

        // 6. Re-handshake rejected; gameplay commands now admitted cleanly
        assert_eq!(
            session.admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::JsonNdjson,
                    session_token: signed_token,
                },
                &validator,
            ),
            Err(SessionError::HandshakeAlreadyCompleted)
        );
        assert_eq!(session.admit_command(&pre_auth_move, &validator), Ok(None));

        // 7. Registered token also works on a JsonNdjson session
        let mut json_session = NegotiatedSession::new();
        let json_ack = json_session
            .admit_command(
                &CanonicalClientCommand::Handshake {
                    protocol_version: PROTOCOL_VERSION,
                    preferred_codec: WireCodec::JsonNdjson,
                    session_token: "registered-alpha-token".to_string(),
                },
                &validator,
            )
            .expect("registered handshake")
            .expect("HandshakeAck");
        assert_eq!(
            json_session.negotiated_codec(),
            Some(WireCodec::JsonNdjson)
        );
        let wire = json_session.encode_outgoing(&json_ack).expect("encode ack");
        assert!(wire.ends_with(b"\n"));
    }

    #[test]
    fn canonical_codec_rejects_malformed_ndjson_non_finite_floats_and_overlong_strings() {
        // Non-finite float rejected in BOTH JsonNdjson and CompactBinary
        let nan_cmd = CanonicalClientCommand::Move {
            seq: 1,
            timestamp_ms: 100,
            position: [f32::NAN, 0.0, 0.0],
            yaw: 0.0,
            is_sprinting: false,
        };
        assert_eq!(
            encode_client_cmd(WireCodec::JsonNdjson, &nan_cmd),
            Err(SessionError::Codec(ProtoError::NonFiniteFloat))
        );
        assert_eq!(
            encode_client_cmd(WireCodec::CompactBinary, &nan_cmd),
            Err(SessionError::Codec(ProtoError::NonFiniteFloat))
        );

        // Multi-line NDJSON injection rejected
        let injected = b"{\"type\":\"Ping\",\"client_time_ms\":1,\"nonce\":2}\n{\"type\":\"Ping\",\"client_time_ms\":3,\"nonce\":4}\n";
        assert!(matches!(
            decode_client_cmd(WireCodec::JsonNdjson, injected),
            Err(SessionError::InvalidJsonFrame(_))
        ));

        // Overlong wire string rejected in BOTH codecs
        let huge_notice = CanonicalServerEvent::ErrorNotice {
            code: 500,
            message: "x".repeat(MAX_WIRE_STRING_BYTES + 1),
        };
        assert!(matches!(
            encode_server_event(WireCodec::JsonNdjson, &huge_notice),
            Err(SessionError::StringTooLong { .. })
        ));
        assert!(matches!(
            encode_server_event(WireCodec::CompactBinary, &huge_notice),
            Err(SessionError::StringTooLong { .. })
        ));
    }

    // -----------------------------------------------------------------------
    // Hardening Regression Tests (CRITICAL-R4, CRITICAL-R5, HIGH-R12,
    // MEDIUM-R14, LOW-R17)
    // -----------------------------------------------------------------------

    #[test]
    fn movement_validator_bounds_server_clock_and_rejects_inflated_timestamps() {
        let mut validator = MovementValidator::default();
        let pid = 501;
        validator.register_player_with_server_time(pid, [0.0, 0.0, 0.0], 1_000, 10_000);

        // 1. Client inflates timestamp_ms by +60_000 ms to disguise a 500 m teleport -> rejected!
        let tp500 = validator.validate_move_with_server_time(
            pid,
            MoveSample {
                position: [500.0, 0.0, 0.0],
                timestamp_ms: 61_000,
                is_sprinting: true,
                is_jumping: false,
            },
            10_100,
        );
        assert!(matches!(tp500, Err(MovementRejection::IllegalTeleport { .. })));
        assert_eq!(validator.strikes(pid), 1);
        assert_eq!(validator.last_accepted(pid), Some(([0.0, 0.0, 0.0], 1_000)));

        // 2. Client inflates timestamp_ms by +60_000 ms to disguise a 20 m sub-step teleport
        //    over only 50 ms of real server time -> rejected as TimestampInflation!
        let tp20 = validator.validate_move_with_server_time(
            pid,
            MoveSample {
                position: [20.0, 0.0, 0.0],
                timestamp_ms: 61_000,
                is_sprinting: true,
                is_jumping: false,
            },
            10_050,
        );
        assert!(matches!(
            tp20,
            Err(MovementRejection::TimestampInflation { .. })
        ));
        assert_eq!(validator.strikes(pid), 2);
        assert_eq!(validator.last_accepted(pid), Some(([0.0, 0.0, 0.0], 1_000)));

        // 3. Even legacy `validate_move` (without server time) clamps dt and rejects +60_000 ms leaps!
        let legacy_leap = validator.validate_move(
            pid,
            MoveSample {
                position: [20.0, 0.0, 0.0],
                timestamp_ms: 61_000,
                is_sprinting: true,
                is_jumping: false,
            },
        );
        assert!(matches!(
            legacy_leap,
            Err(MovementRejection::TimestampInflation { .. })
        ));
        // And a 10s client dt (below leap cap) is clamped to max_dt_ms (1.0s), catching a 20 m move as SpeedHack!
        let legacy_clamped = validator.validate_move(
            pid,
            MoveSample {
                position: [20.0, 0.0, 0.0],
                timestamp_ms: 11_000,
                is_sprinting: true,
                is_jumping: false,
            },
        );
        assert!(matches!(
            legacy_clamped,
            Err(MovementRejection::SpeedHack { .. })
        ));

        // 4. Sustained 2x client time dilation (client claims +100ms every 50ms of server time)
        //    drains the server clock-skew budget and triggers TimestampInflation!
        let mut dilation_validator = MovementValidator::default();
        let dpid = 502;
        dilation_validator.register_player_with_server_time(dpid, [0.0, 0.0, 0.0], 1_000, 1_000);
        let mut caught_dilation = false;
        for step in 1..=10u64 {
            let res = dilation_validator.validate_move_with_server_time(
                dpid,
                MoveSample {
                    position: [step as f32 * 0.8, 0.0, 0.0],
                    timestamp_ms: 1_000 + step * 100,
                    is_sprinting: true,
                    is_jumping: false,
                },
                1_000 + step * 50,
            );
            if matches!(res, Err(MovementRejection::TimestampInflation { .. })) {
                caught_dilation = true;
                break;
            }
        }
        assert!(caught_dilation, "2x client time dilation must be caught");
    }

    #[test]
    fn movement_validator_allows_ue59_speeds_and_26m_jump_while_blocking_flyhack_spam() {
        let mut validator = MovementValidator::default();
        let legit = 601;
        validator.register_player_with_server_time(legit, [0.0, 0.0, 0.0], 1_000, 1_000);

        // 1. Legitimate 6.5 m/s walk (10 frames x 100 ms = 6.5 m)
        let mut x = 0.0_f32;
        let mut t = 1_000_u64;
        for _ in 0..10 {
            t += 100;
            x += 0.65;
            validator
                .validate_move_with_server_time(
                    legit,
                    MoveSample {
                        position: [x, 0.0, 0.0],
                        timestamp_ms: t,
                        is_sprinting: false,
                        is_jumping: false,
                    },
                    t,
                )
                .expect("6.5 m/s walk must pass with 0 strikes");
        }

        // 2. Legitimate UE 5.9 8.40 m/s sprint AND 10.5 m/s peak sprint
        for speed_mps in [8.40_f32, 10.50_f32] {
            for _ in 0..5 {
                t += 100;
                x += speed_mps * 0.1;
                validator
                    .validate_move_with_server_time(
                        legit,
                        MoveSample {
                            position: [x, 0.0, 0.0],
                            timestamp_ms: t,
                            is_sprinting: true,
                            is_jumping: false,
                        },
                        t,
                    )
                    .expect("legitimate sprint must pass with 0 strikes");
            }
        }

        // 3. Legitimate single jump reaching 2.6 m peak and landing cleanly
        let single_jump_y = [0.85_f32, 1.55, 2.10, 2.48, 2.60, 2.35, 1.80, 0.95, 0.0];
        for (i, &y) in single_jump_y.iter().enumerate() {
            t += 100;
            x += 0.84;
            let jumping = i < single_jump_y.len() - 1;
            validator
                .validate_move_with_server_time(
                    legit,
                    MoveSample {
                        position: [x, y, 0.0],
                        timestamp_ms: t,
                        is_sprinting: true,
                        is_jumping: jumping,
                    },
                    t,
                )
                .expect("2.6 m single jump must pass with 0 strikes");
        }
        assert_eq!(validator.strikes(legit), 0);

        // 4. Mid-air Jump spam climbing past jump budget -> FlyHack!
        let spammer = 602;
        validator.register_player_with_server_time(spammer, [0.0, 0.0, 0.0], 1_000, 1_000);
        let mut caught_climb_fly = false;
        for step in 1..=6u64 {
            let ts = 1_000 + step * 100;
            let res = validator.validate_move_with_server_time(
                spammer,
                MoveSample {
                    position: [step as f32 * 0.5, step as f32 * 0.8, 0.0],
                    timestamp_ms: ts,
                    is_sprinting: false,
                    is_jumping: true,
                },
                ts,
            );
            if matches!(res, Err(MovementRejection::FlyHack { .. })) {
                caught_climb_fly = true;
                break;
            }
        }
        assert!(caught_climb_fly, "repeated mid-air Jump climb must trigger FlyHack");
        assert!(validator.strikes(spammer) >= 1);

        // 5. Mid-air double-jump (ascend -> descend -> re-ascend without landing) -> FlyHack!
        let double_jumper = 603;
        validator.register_player_with_server_time(double_jumper, [0.0, 0.0, 0.0], 1_000, 1_000);
        for (ts, y) in [(1_100, 0.9_f32), (1_200, 1.5), (1_300, 1.1)] {
            validator
                .validate_move_with_server_time(
                    double_jumper,
                    MoveSample {
                        position: [0.0, y, 0.0],
                        timestamp_ms: ts,
                        is_sprinting: false,
                        is_jumping: true,
                    },
                    ts,
                )
                .expect("initial arc");
        }
        let reascend = validator.validate_move_with_server_time(
            double_jumper,
            MoveSample {
                position: [0.0, 1.8, 0.0],
                timestamp_ms: 1_400,
                is_sprinting: false,
                is_jumping: true,
            },
            1_400,
        );
        assert!(matches!(reascend, Err(MovementRejection::FlyHack { .. })));

        // 6. Alternating jump-flag stair-step hover flyhack -> FlyHack!
        let stair_flyer = 604;
        validator.register_player_with_server_time(stair_flyer, [0.0, 0.0, 0.0], 1_000, 1_000);
        // Step 1: jump up 1.5m (budget 2.8 -> 1.3)
        validator
            .validate_move_with_server_time(
                stair_flyer,
                MoveSample {
                    position: [0.5, 1.5, 0.0],
                    timestamp_ms: 1_200,
                    is_sprinting: false,
                    is_jumping: true,
                },
                1_200,
            )
            .expect("first hop");
        // Step 2: brief 50ms fake ground hover at y=1.5 (budget 1.3 + 0.14 = 1.44)
        validator
            .validate_move_with_server_time(
                stair_flyer,
                MoveSample {
                    position: [0.7, 1.5, 0.0],
                    timestamp_ms: 1_250,
                    is_sprinting: false,
                    is_jumping: false,
                },
                1_250,
            )
            .expect("brief hover");
        // Step 3: immediately jump another +1.5m to y=3.0 -> exceeds jump budget!
        let second_hop = validator.validate_move_with_server_time(
            stair_flyer,
            MoveSample {
                position: [1.2, 3.0, 0.0],
                timestamp_ms: 1_450,
                is_sprinting: false,
                is_jumping: true,
            },
            1_450,
        );
        assert!(matches!(second_hop, Err(MovementRejection::FlyHack { .. })));
    }

    #[test]
    fn hmac_sha256_matches_nist_and_rfc4231_test_vectors() {
        let to_hex = |bytes: &[u8; 32]| -> String {
            bytes.iter().map(|b| format!("{:02x}", b)).collect()
        };

        // FIPS 180-4 SHA-256("abc")
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // FIPS 180-4 SHA-256("")
        assert_eq!(
            to_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // RFC 4231 Test Case 2: HMAC-SHA256("Jefe", "what do ya want for nothing?")
        assert_eq!(
            to_hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 4231 Test Case 6 (key > 64 bytes: 131 bytes of 0xaa)
        let long_key = [0xaa_u8; 131];
        assert_eq!(
            to_hex(&hmac_sha256(
                &long_key,
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn session_auth_hmac_sha256_enforces_integrity_expiry_revocation_and_env_secret() {
        let secret = b"veldris-production-hmac-sha256-secret";
        let mut validator = SessionAuthValidator::with_signing_secret(secret.to_vec());

        // 1. Valid HMAC-SHA256 token with expiry passes before deadline
        let valid_token = SessionAuthValidator::sign_token_with_expiry(42, 7001, 50_000, secret);
        assert!(valid_token.starts_with("v2.42.7001.50000."));
        let id = validator
            .validate_at(&valid_token, 49_999)
            .expect("valid unexpired HMAC-SHA256 token must pass");
        assert_eq!(
            id,
            ValidatedSession {
                account_id: 42,
                session_id: 7001,
            }
        );

        // 2. Forged/tampered MAC tag fails
        let mut forged_tag = valid_token.clone();
        let last = forged_tag.pop().unwrap();
        forged_tag.push(if last == '0' { '1' } else { '0' });
        assert_eq!(
            validator.validate_at(&forged_tag, 49_999),
            Err(SessionError::InvalidSessionToken)
        );

        // 3. Tampered expiry field fails MAC verification
        let tampered_expiry = valid_token.replacen(".50000.", ".99999.", 1);
        assert_eq!(
            validator.validate_at(&tampered_expiry, 49_999),
            Err(SessionError::InvalidSessionToken)
        );

        // 4. Expired token fails at or after expires_at_ms
        assert_eq!(
            validator.validate_at(&valid_token, 50_000),
            Err(SessionError::ExpiredSessionToken {
                expires_at_ms: 50_000,
                now_ms: 50_000,
            })
        );

        // 5. Revoking the token prevents replay even before expiry
        assert!(validator.revoke_token(&valid_token));
        assert!(validator.is_token_revoked(&valid_token));
        assert_eq!(
            validator.validate_at(&valid_token, 10_000),
            Err(SessionError::RevokedSessionToken)
        );

        // 6. Revoking a session blocks all tokens (including newly signed ones) for that session_id
        let kick_token = SessionAuthValidator::sign_token_with_expiry(42, 8888, 90_000, secret);
        assert!(validator.validate_at(&kick_token, 10_000).is_ok());
        assert!(validator.revoke_session(8888));
        assert!(validator.is_session_revoked(8888));
        assert_eq!(
            validator.validate_at(&kick_token, 10_000),
            Err(SessionError::RevokedSessionToken)
        );

        // 7. Runtime env var helper (`VELDRIS_AUTH_SECRET`)
        let prev = std::env::var(AUTH_SECRET_ENV_VAR).ok();
        std::env::set_var(AUTH_SECRET_ENV_VAR, "env-secret-veldris-256");
        let env_validator = SessionAuthValidator::from_env().expect("loads VELDRIS_AUTH_SECRET");
        let env_token = SessionAuthValidator::sign_token(99, 555, b"env-secret-veldris-256");
        assert_eq!(
            env_validator.validate(&env_token),
            Ok(ValidatedSession {
                account_id: 99,
                session_id: 555,
            })
        );
        match prev {
            Some(v) => std::env::set_var(AUTH_SECRET_ENV_VAR, v),
            None => std::env::remove_var(AUTH_SECRET_ENV_VAR),
        }
    }

    #[test]
    fn client_send_budget_drains_oversized_ordered_event_without_deadlock() {
        let mut budget = ClientSendBudget::default();
        assert_eq!(budget.burst_bytes(), CLIENT_BURST_BYTES); // 4096 B

        // 1. Frame exceeding hard safety ceiling (> 64 KiB) is cleanly rejected on enqueue
        let too_big = budget.try_enqueue_ordered_event(1_000, vec![0xFF; MAX_ORDERED_EVENT_BYTES + 1]);
        assert!(matches!(
            too_big,
            Err(ProtoError::PayloadTooLarge {
                max: MAX_ORDERED_EVENT_BYTES,
                ..
            })
        ));
        assert_eq!(budget.pending_ordered_count(), 0);

        // 2. Enqueue a 5,000-byte ordered event (> 4,096 B burst) followed by a 128-byte event
        let seq_big = budget
            .try_enqueue_ordered_event(1_000, vec![0xAB; 5_000])
            .expect("5000 B <= 64 KiB cap");
        let seq_next = budget
            .try_enqueue_ordered_event(1_000, vec![0xCD; 128])
            .expect("128 B follow-up");

        // Tick 0 (t=1000): 5,000-byte event drains immediately when tick accumulator is empty,
        // carrying forward -904 B debt (4096 - 5000 = -904) without stalling!
        let plan0 = budget.plan_tick(1_000, Vec::new(), 30);
        assert_eq!(plan0.sent_ordered_events.len(), 1);
        assert_eq!(plan0.sent_ordered_events[0].seq, seq_big);
        assert_eq!(plan0.bytes_spent, 5_000);
        assert!(budget.available_bytes() < 0.0);
        assert!(!plan0.should_disconnect);

        // Tick 1 (t=1050, +50ms refills +1228.8 B -> +324.8 B available):
        // The follow-up 128-byte ordered event drains cleanly with zero deadlock and zero disconnect!
        let plan1 = budget.plan_tick(1_050, Vec::new(), 30);
        assert_eq!(plan1.sent_ordered_events.len(), 1);
        assert_eq!(plan1.sent_ordered_events[0].seq, seq_next);
        assert_eq!(budget.pending_ordered_count(), 0);
        assert!(!plan1.should_disconnect);
        assert!(!budget.should_disconnect());
    }

    #[test]
    fn decode_client_cmd_json_validates_finite_floats_string_caps_and_coordinate_bounds() {
        // 1. JSON float overflowing f32 into +Infinity (`1e40`) MUST be rejected on decode
        let inf_move = br#"{"type":"Move","seq":1,"timestamp_ms":100,"position":[1e40,0.0,0.0],"yaw":0.0,"is_sprinting":false}"#;
        assert_eq!(
            decode_client_cmd(WireCodec::JsonNdjson, inf_move),
            Err(SessionError::Codec(ProtoError::NonFiniteFloat))
        );

        // 2. Negative Infinity (`-1e40`) in aim_yaw MUST be rejected on decode
        let neg_inf_skill = br#"{"type":"CastSkill","skill":"MageBolt","target_entity":null,"aim_yaw":-1e40}"#;
        assert_eq!(
            decode_client_cmd(WireCodec::JsonNdjson, neg_inf_skill),
            Err(SessionError::Codec(ProtoError::NonFiniteFloat))
        );

        // 3. Literal NaN / Infinity JSON tokens MUST be rejected
        let literal_nan = br#"{"type":"Move","seq":1,"timestamp_ms":100,"position":[NaN,0.0,0.0],"yaw":0.0,"is_sprinting":false}"#;
        assert!(matches!(
            decode_client_cmd(WireCodec::JsonNdjson, literal_nan),
            Err(SessionError::InvalidJsonFrame(_))
        ));

        // 4. Finite coordinate outside CompactBinary i32-cm bounds (±21,474,836.47 m) MUST be rejected identically
        let oob_coord = br#"{"type":"Jump","seq":2,"timestamp_ms":150,"position":[50000000.0,0.0,0.0],"yaw":0.0}"#;
        assert!(matches!(
            decode_client_cmd(WireCodec::JsonNdjson, oob_coord),
            Err(SessionError::Codec(ProtoError::CoordinateOutOfRange { .. }))
        ));

        // 5. Overlong string in JSON Handshake (> MAX_WIRE_STRING_BYTES) MUST be rejected on decode
        let long_tok = "a".repeat(MAX_WIRE_STRING_BYTES + 1);
        let long_hs = format!(
            r#"{{"type":"Handshake","protocol_version":1,"preferred_codec":"JsonNdjson","session_token":"{}"}}"#,
            long_tok
        );
        assert!(matches!(
            decode_client_cmd(WireCodec::JsonNdjson, long_hs.as_bytes()),
            Err(SessionError::StringTooLong { .. })
        ));

        // 6. Oversized > 64 KiB JSON payload MUST be rejected on decode
        let huge_payload = vec![b' '; MAX_FRAME_BYTES + 1];
        assert!(matches!(
            decode_client_cmd(WireCodec::JsonNdjson, &huge_payload),
            Err(SessionError::Codec(ProtoError::PayloadTooLarge { .. }))
        ));

        // 7. Server event JSON decode also enforces finite floats & string bounds
        let inf_combat = br#"{"type":"CombatEvent","attacker_id":1,"target_id":2,"skill":"FighterStrike","damage":1e40,"target_hp_byte":100,"lethal_kill":false,"attacker_pvp":"Neutral"}"#;
        assert_eq!(
            decode_server_event(WireCodec::JsonNdjson, inf_combat),
            Err(SessionError::Codec(ProtoError::NonFiniteFloat))
        );
    }

    #[test]
    fn newly_entered_mid_and_far_entities_replicate_immediately_on_first_tick() {
        let viewer_id = 77_777u64;
        let viewer_pos = [0.0, 1.0, 0.0];
        let perms = ViewerPermissions::new(viewer_id);
        let mut replicator = ViewerReplicator::new(viewer_id);

        // Seed 96 incumbents:
        // - IDs 1..=32 at 5..=20.5 m (Near)
        // - IDs 33..=64 at 30..=45.5 m (Mid)
        // - IDs 65..=96 at 70..=85.5 m (Far)
        let mut candidates: Vec<AuthoritativeEntitySnapshot> = (1..=32u64)
            .map(|id| make_actor(id, 5.0 + (id as f32) * 0.5, 0.0))
            .chain((33..=64u64).map(|id| make_actor(id, 30.0 + ((id - 33) as f32) * 0.5, 0.0)))
            .chain((65..=96u64).map(|id| make_actor(id, 70.0 + ((id - 65) as f32) * 0.5, 0.0)))
            .collect();

        // Populate initial baseline on tick 0
        let _ = replicator.step_tick(0, 1_000, viewer_pos, &perms, &candidates);
        assert_eq!(replicator.tier_counts().total(), MAX_REPLICATED_ACTORS);

        // Pick a tick `t` and two brand-new entity IDs (one entering Mid, one entering Far)
        // whose staggered schedule is explicitly NOT due on tick `t`.
        let entry_tick = 5u64;
        let new_mid_id = (10_000..20_000u64)
            .find(|&id| !is_movement_due_on_tick(viewer_id, id, ReplicationTier::Mid, entry_tick))
            .expect("find off-phase mid id");
        let new_far_id = (20_000..30_000u64)
            .find(|&id| !is_movement_due_on_tick(viewer_id, id, ReplicationTier::Far, entry_tick))
            .expect("find off-phase far id");

        // Replace one Mid incumbent (64) and one Far incumbent (96) with the newly entered entities
        // placed strictly closer than the evicted incumbents past the 3 m hysteresis margin.
        candidates.retain(|c| c.entity_id != 64 && c.entity_id != 96);
        candidates.push(make_actor(new_mid_id, 28.0, 0.0)); // lands in Mid tier (rank ~32)
        candidates.push(make_actor(new_far_id, 66.0, 0.0)); // lands in Far tier (rank ~64)

        let out = replicator.step_tick(entry_tick, 1_250, viewer_pos, &perms, &candidates);
        assert_eq!(replicator.active_tier(new_mid_id), Some(ReplicationTier::Mid));
        assert_eq!(replicator.active_tier(new_far_id), Some(ReplicationTier::Far));
        assert!(out.entered_entities.contains(&new_mid_id));
        assert!(out.entered_entities.contains(&new_far_id));

        // BOTH newly entered Mid and Far entities MUST be replicated on `entry_tick` itself
        // (zero-latency first snapshot instead of waiting up to 10 ticks)!
        let sent_ids: std::collections::HashSet<u64> = out
            .transmit_plan
            .sent_movements
            .iter()
            .map(|m| m.entity_id)
            .collect();
        assert!(
            sent_ids.contains(&new_mid_id),
            "newly entered Mid entity must replicate immediately on first tick"
        );
        assert!(
            sent_ids.contains(&new_far_id),
            "newly entered Far entity must replicate immediately on first tick"
        );
    }
}
