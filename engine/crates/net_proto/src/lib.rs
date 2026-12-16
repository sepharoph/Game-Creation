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

pub mod anticheat;
pub mod codec;

pub use anticheat::{
    MoveSample, MovementConfig, MovementRejection, MovementValidator, TokenBucketRateLimiter,
};
pub use codec::{
    client_opcode, decode_world_delta_view, dequantize_cm_i32, dequantize_delta_cm_i16,
    dequantize_vec3_cm_i32, dequantize_world_hour_u16, dequantize_yaw_u16, extract_frame,
    quantize_cm_i32, quantize_delta_cm_i16, quantize_vec3_cm_i32, quantize_world_hour_u16,
    quantize_yaw_u16, server_opcode, BinaryClientPacket, BinaryServerPacket, CompactEntityDelta,
    EntityDeltaIter, FrameHeader, PackedEntityState, ProfessionUniform, ProtoError, PvpFlagState,
    StarterSkill, WorldDeltaBatchView, CM_PER_METER, ENTITY_DELTA_RECORD_BYTES, FRAME_HEADER_LEN,
    MAX_DELTA_METERS, MAX_FRAME_BYTES, MAX_PAYLOAD_BYTES, METERS_PER_CM, PROTOCOL_MAGIC_VERSION,
    WORLD_DELTA_HEADER_BYTES,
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
}
