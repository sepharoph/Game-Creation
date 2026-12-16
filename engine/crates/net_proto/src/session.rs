//! Canonical Command/Event Wire Layer & Single-Session Negotiated Codec.
//!
//! Eliminates dual JSON/Binary handler divergence by routing every session through
//! ONE canonical command/event enum (`CanonicalClientCommand` / `CanonicalServerEvent`)
//! backed by TWO wire serializers (`WireCodec::JsonNdjson` and `WireCodec::CompactBinary`)
//! negotiated exactly once during the authenticated session handshake.

use crate::codec::{
    client_opcode, dequantize_vec3_cm_i32, dequantize_yaw_u16, extract_frame, quantize_vec3_cm_i32,
    quantize_yaw_u16, server_opcode, BinaryClientPacket, BinaryServerPacket, CompactEntityDelta,
    PackedEntityState, ProtoError, PvpFlagState, StarterSkill, FRAME_HEADER_LEN, MAX_FRAME_BYTES,
    MAX_PAYLOAD_BYTES, PROTOCOL_MAGIC_VERSION,
};
use crate::replicator::VisibleEntityRecord;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

/// Canonical wire protocol version negotiated during session handshake.
pub const PROTOCOL_VERSION: u8 = 1;

/// Maximum UTF-8 byte length permitted for any wire string field (token, label, note, reason).
pub const MAX_WIRE_STRING_BYTES: usize = 512;

/// Extended client opcodes for canonical commands not present in legacy `BinaryClientPacket`.
pub mod canonical_client_opcode {
    pub const HANDSHAKE: u8 = 0x05;
    pub const INSPECT_ESTATE_GUARDS: u8 = 0x06;
    pub const LIST_AUCTION: u8 = 0x07;
    pub const BUY_AUCTION: u8 = 0x08;
}

/// Extended server opcodes for canonical events not present in legacy `BinaryServerPacket`.
pub mod canonical_server_opcode {
    pub const HANDSHAKE_ACK: u8 = 0x85;
    pub const ESTATE_GUARD_VIEW: u8 = 0x86;
    pub const AUCTION_RECEIPT: u8 = 0x87;
    pub const ERROR_NOTICE: u8 = 0x88;
}

/// Wire serialization codec negotiated once per session at handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum WireCodec {
    /// Newline-delimited UTF-8 JSON (`serde_json`) for tooling, web clients, and diagnostics.
    JsonNdjson = 0,
    /// Little-endian framed compact binary codec (`net_proto::codec`) for 500-player Castle Sieges.
    CompactBinary = 1,
}

impl TryFrom<u8> for WireCodec {
    type Error = SessionError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::JsonNdjson),
            1 => Ok(Self::CompactBinary),
            other => Err(SessionError::Codec(ProtoError::InvalidEnumValue {
                kind: "WireCodec",
                value: other,
            })),
        }
    }
}

/// Errors produced by session authentication, handshake negotiation, or canonical wire coding.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SessionError {
    #[error("unsupported protocol version: expected {expected}, got {actual}")]
    UnsupportedProtocolVersion { expected: u8, actual: u8 },

    #[error("session token must not be empty")]
    EmptySessionToken,

    #[error("invalid or unregistered session token")]
    InvalidSessionToken,

    #[error("session has not completed authenticated handshake")]
    SessionNotAuthenticated,

    #[error("session handshake has already been negotiated")]
    HandshakeAlreadyCompleted,

    #[error("wire string exceeds maximum length: {len} bytes > {max} bytes")]
    StringTooLong { len: usize, max: usize },

    #[error("invalid UTF-8 in binary wire string")]
    InvalidUtf8,

    #[error("invalid NDJSON frame: {0}")]
    InvalidJsonFrame(String),

    #[error("binary codec error: {0}")]
    Codec(#[from] ProtoError),
}

/// Verified session identity returned by [`SessionAuthValidator`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedSession {
    pub account_id: u64,
    pub session_id: u64,
}

/// Authoritative validator for non-empty signed or registered session tokens.
///
/// Supports both:
/// - Explicitly registered tokens (`register_token`), and
/// - Stateless HMAC-style keyed signed tokens (`sign_token` + `with_signing_secret`)
///   formatted as `v1.<account_id>.<session_id>.<16-hex-tag>`.
#[derive(Debug, Clone, Default)]
pub struct SessionAuthValidator {
    registered_tokens: HashMap<String, ValidatedSession>,
    signing_secret: Option<Vec<u8>>,
}

impl SessionAuthValidator {
    /// Create a validator accepting only explicitly registered tokens.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a validator capable of verifying signed session tokens minted with `secret`.
    pub fn with_signing_secret(secret: impl Into<Vec<u8>>) -> Self {
        Self {
            registered_tokens: HashMap::new(),
            signing_secret: Some(secret.into()),
        }
    }

    /// Register a pre-issued opaque session token for `(account_id, session_id)`.
    pub fn register_token(
        &mut self,
        token: impl Into<String>,
        account_id: u64,
        session_id: u64,
    ) -> Result<(), SessionError> {
        let token = token.into();
        if token.trim().is_empty() {
            return Err(SessionError::EmptySessionToken);
        }
        self.registered_tokens.insert(
            token,
            ValidatedSession {
                account_id,
                session_id,
            },
        );
        Ok(())
    }

    /// Revoke a previously registered session token.
    pub fn revoke_token(&mut self, token: &str) -> bool {
        self.registered_tokens.remove(token).is_some()
    }

    /// Mint a deterministic signed session token verifiable by any validator sharing `secret`.
    pub fn sign_token(account_id: u64, session_id: u64, secret: &[u8]) -> String {
        let tag = compute_keyed_tag(account_id, session_id, secret);
        format!("v1.{}.{}.{:016x}", account_id, session_id, tag)
    }

    /// Validate a client's `session_token` before admitting any gameplay command.
    pub fn validate(&self, token: &str) -> Result<ValidatedSession, SessionError> {
        if token.trim().is_empty() {
            return Err(SessionError::EmptySessionToken);
        }

        if let Some(identity) = self.registered_tokens.get(token) {
            return Ok(identity.clone());
        }

        if let Some(secret) = &self.signing_secret {
            if let Some(identity) = verify_signed_token(token, secret) {
                return Ok(identity);
            }
        }

        Err(SessionError::InvalidSessionToken)
    }
}

fn compute_keyed_tag(account_id: u64, session_id: u64, secret: &[u8]) -> u64 {
    // Keyed FNV-1a + SplitMix64 finalization (deterministic, zero external crypto deps).
    let mut h: u64 = 0xCBF2_9CE4_8422_2325 ^ account_id.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    for &b in secret {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h ^= session_id.rotate_left(17);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

fn constant_time_eq_u64(a: u64, b: u64) -> bool {
    (a ^ b) == 0
}

fn verify_signed_token(token: &str, secret: &[u8]) -> Option<ValidatedSession> {
    let mut parts = token.split('.');
    let ver = parts.next()?;
    let account_str = parts.next()?;
    let session_str = parts.next()?;
    let tag_str = parts.next()?;
    if parts.next().is_some() || ver != "v1" || tag_str.len() != 16 {
        return None;
    }
    let account_id = account_str.parse::<u64>().ok()?;
    let session_id = session_str.parse::<u64>().ok()?;
    let provided_tag = u64::from_str_radix(tag_str, 16).ok()?;
    let expected_tag = compute_keyed_tag(account_id, session_id, secret);
    if constant_time_eq_u64(provided_tag, expected_tag) {
        Some(ValidatedSession {
            account_id,
            session_id,
        })
    } else {
        None
    }
}

/// Single canonical client-to-server command enum shared by both `JsonNdjson` and `CompactBinary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CanonicalClientCommand {
    Handshake {
        protocol_version: u8,
        preferred_codec: WireCodec,
        session_token: String,
    },
    Move {
        seq: u32,
        timestamp_ms: u64,
        position: [f32; 3],
        yaw: f32,
        is_sprinting: bool,
    },
    Jump {
        seq: u32,
        timestamp_ms: u64,
        position: [f32; 3],
        yaw: f32,
    },
    CastSkill {
        skill: StarterSkill,
        target_entity: Option<u64>,
        aim_yaw: f32,
    },
    InspectEstateGuards {
        estate_id: u64,
    },
    ListAuction {
        item_id: u32,
        quantity: u32,
        buyout_copper: u64,
        duration_hours: u16,
    },
    BuyAuction {
        listing_id: u64,
        max_copper: u64,
    },
    Ping {
        client_time_ms: u64,
        nonce: u32,
    },
}

/// Single canonical server-to-client event enum shared by both `JsonNdjson` and `CompactBinary`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum CanonicalServerEvent {
    HandshakeAck {
        protocol_version: u8,
        negotiated_codec: WireCodec,
        session_id: u64,
        accepted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    WorldDelta {
        tick: u64,
        world_hour: f32,
        zone_id: u16,
        anchor_pos: [f32; 3],
        entities: Vec<CompactEntityDelta>,
    },
    /// Always constructed from pre-baseline redacted [`VisibleEntityRecord`]s.
    EstateGuardView {
        estate_id: u64,
        guards: Vec<VisibleEntityRecord>,
    },
    CombatEvent {
        attacker_id: u64,
        target_id: u64,
        skill: StarterSkill,
        damage: f32,
        target_hp_byte: u8,
        lethal_kill: bool,
        attacker_pvp: PvpFlagState,
    },
    AuctionReceipt {
        listing_id: u64,
        item_id: u32,
        quantity: u32,
        total_copper: u64,
        accepted: bool,
        note: String,
    },
    ErrorNotice {
        code: u16,
        message: String,
    },
    Pong {
        client_time_ms: u64,
        server_time_ms: u64,
        nonce: u32,
    },
}

/// Stateful per-connection session enforcing single-shot handshake negotiation and auth gating.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegotiatedSession {
    codec: Option<WireCodec>,
    identity: Option<ValidatedSession>,
}

impl Default for NegotiatedSession {
    fn default() -> Self {
        Self::new()
    }
}

impl NegotiatedSession {
    /// Create a new unauthenticated session awaiting `CanonicalClientCommand::Handshake`.
    pub const fn new() -> Self {
        Self {
            codec: None,
            identity: None,
        }
    }

    #[inline]
    pub const fn negotiated_codec(&self) -> Option<WireCodec> {
        self.codec
    }

    #[inline]
    pub fn identity(&self) -> Option<&ValidatedSession> {
        self.identity.as_ref()
    }

    #[inline]
    pub const fn is_authenticated(&self) -> bool {
        self.identity.is_some() && self.codec.is_some()
    }

    /// Process a client command through the session gate.
    ///
    /// - Before authentication, ONLY `CanonicalClientCommand::Handshake` is accepted; any other
    ///   command returns `Err(SessionError::SessionNotAuthenticated)`.
    /// - `Handshake` validates `PROTOCOL_VERSION` and `session_token` via `validator`, locks the
    ///   negotiated `WireCodec` once, and returns `Ok(Some(HandshakeAck))`.
    /// - After authentication, non-handshake gameplay commands pass through with `Ok(None)` so a
    ///   single canonical handler can dispatch them regardless of wire codec.
    pub fn admit_command(
        &mut self,
        cmd: &CanonicalClientCommand,
        validator: &SessionAuthValidator,
    ) -> Result<Option<CanonicalServerEvent>, SessionError> {
        match cmd {
            CanonicalClientCommand::Handshake {
                protocol_version,
                preferred_codec,
                session_token,
            } => {
                if self.is_authenticated() {
                    return Err(SessionError::HandshakeAlreadyCompleted);
                }
                if *protocol_version != PROTOCOL_VERSION {
                    return Err(SessionError::UnsupportedProtocolVersion {
                        expected: PROTOCOL_VERSION,
                        actual: *protocol_version,
                    });
                }
                let identity = validator.validate(session_token)?;
                let session_id = identity.session_id;
                self.codec = Some(*preferred_codec);
                self.identity = Some(identity);
                Ok(Some(CanonicalServerEvent::HandshakeAck {
                    protocol_version: PROTOCOL_VERSION,
                    negotiated_codec: *preferred_codec,
                    session_id,
                    accepted: true,
                    reason: None,
                }))
            }
            _ => {
                if !self.is_authenticated() {
                    return Err(SessionError::SessionNotAuthenticated);
                }
                Ok(None)
            }
        }
    }

    /// Decode an incoming wire frame using this session's negotiated codec.
    pub fn decode_incoming(&self, bytes: &[u8]) -> Result<CanonicalClientCommand, SessionError> {
        let codec = self.codec.ok_or(SessionError::SessionNotAuthenticated)?;
        decode_client_cmd(codec, bytes)
    }

    /// Encode an outgoing server event using this session's negotiated codec.
    pub fn encode_outgoing(&self, event: &CanonicalServerEvent) -> Result<Vec<u8>, SessionError> {
        let codec = self.codec.ok_or(SessionError::SessionNotAuthenticated)?;
        encode_server_event(codec, event)
    }
}

/// Encode any [`CanonicalClientCommand`] using the negotiated [`WireCodec`].
pub fn encode_client_cmd(
    codec: WireCodec,
    cmd: &CanonicalClientCommand,
) -> Result<Vec<u8>, SessionError> {
    validate_client_cmd_values(cmd)?;
    match codec {
        WireCodec::JsonNdjson => encode_ndjson(cmd),
        WireCodec::CompactBinary => encode_client_cmd_binary(cmd),
    }
}

/// Decode a [`CanonicalClientCommand`] from wire bytes using the negotiated [`WireCodec`].
pub fn decode_client_cmd(
    codec: WireCodec,
    bytes: &[u8],
) -> Result<CanonicalClientCommand, SessionError> {
    match codec {
        WireCodec::JsonNdjson => decode_ndjson(bytes),
        WireCodec::CompactBinary => decode_client_cmd_binary(bytes),
    }
}

/// Encode any [`CanonicalServerEvent`] using the negotiated [`WireCodec`].
pub fn encode_server_event(
    codec: WireCodec,
    ev: &CanonicalServerEvent,
) -> Result<Vec<u8>, SessionError> {
    validate_server_event_values(ev)?;
    match codec {
        WireCodec::JsonNdjson => encode_ndjson(ev),
        WireCodec::CompactBinary => encode_server_event_binary(ev),
    }
}

/// Decode a [`CanonicalServerEvent`] from wire bytes using the negotiated [`WireCodec`].
pub fn decode_server_event(
    codec: WireCodec,
    bytes: &[u8],
) -> Result<CanonicalServerEvent, SessionError> {
    match codec {
        WireCodec::JsonNdjson => decode_ndjson(bytes),
        WireCodec::CompactBinary => decode_server_event_binary(bytes),
    }
}

// ---------------------------------------------------------------------------
// Shared Validation & NDJSON Serializer
// ---------------------------------------------------------------------------

fn check_finite_vec3(v: [f32; 3]) -> Result<(), SessionError> {
    if v[0].is_finite() && v[1].is_finite() && v[2].is_finite() {
        Ok(())
    } else {
        Err(SessionError::Codec(ProtoError::NonFiniteFloat))
    }
}

fn check_finite(v: f32) -> Result<(), SessionError> {
    if v.is_finite() {
        Ok(())
    } else {
        Err(SessionError::Codec(ProtoError::NonFiniteFloat))
    }
}

fn check_wire_string(s: &str) -> Result<(), SessionError> {
    if s.len() > MAX_WIRE_STRING_BYTES {
        return Err(SessionError::StringTooLong {
            len: s.len(),
            max: MAX_WIRE_STRING_BYTES,
        });
    }
    Ok(())
}

fn validate_client_cmd_values(cmd: &CanonicalClientCommand) -> Result<(), SessionError> {
    match cmd {
        CanonicalClientCommand::Handshake { session_token, .. } => check_wire_string(session_token),
        CanonicalClientCommand::Move { position, yaw, .. }
        | CanonicalClientCommand::Jump { position, yaw, .. } => {
            check_finite_vec3(*position)?;
            check_finite(*yaw)
        }
        CanonicalClientCommand::CastSkill { aim_yaw, .. } => check_finite(*aim_yaw),
        CanonicalClientCommand::InspectEstateGuards { .. }
        | CanonicalClientCommand::ListAuction { .. }
        | CanonicalClientCommand::BuyAuction { .. }
        | CanonicalClientCommand::Ping { .. } => Ok(()),
    }
}

fn validate_server_event_values(ev: &CanonicalServerEvent) -> Result<(), SessionError> {
    match ev {
        CanonicalServerEvent::HandshakeAck { reason, .. } => {
            if let Some(r) = reason {
                check_wire_string(r)?;
            }
            Ok(())
        }
        CanonicalServerEvent::WorldDelta {
            world_hour,
            anchor_pos,
            entities,
            ..
        } => {
            check_finite(*world_hour)?;
            check_finite_vec3(*anchor_pos)?;
            for ent in entities {
                check_finite_vec3(ent.position)?;
                check_finite(ent.yaw)?;
            }
            Ok(())
        }
        CanonicalServerEvent::EstateGuardView { guards, .. } => {
            for guard in guards {
                check_finite_vec3(guard.position)?;
                check_finite(guard.yaw)?;
                check_wire_string(&guard.display_label)?;
            }
            Ok(())
        }
        CanonicalServerEvent::CombatEvent { damage, .. } => check_finite(*damage),
        CanonicalServerEvent::AuctionReceipt { note, .. } => check_wire_string(note),
        CanonicalServerEvent::ErrorNotice { message, .. } => check_wire_string(message),
        CanonicalServerEvent::Pong { .. } => Ok(()),
    }
}

fn encode_ndjson<T: Serialize>(value: &T) -> Result<Vec<u8>, SessionError> {
    let mut out =
        serde_json::to_vec(value).map_err(|e| SessionError::InvalidJsonFrame(e.to_string()))?;
    out.push(b'\n');
    if out.len() > MAX_FRAME_BYTES {
        return Err(SessionError::Codec(ProtoError::PayloadTooLarge {
            size: out.len(),
            max: MAX_FRAME_BYTES,
        }));
    }
    Ok(out)
}

fn decode_ndjson<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, SessionError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(SessionError::Codec(ProtoError::PayloadTooLarge {
            size: bytes.len(),
            max: MAX_FRAME_BYTES,
        }));
    }
    let trimmed = bytes
        .strip_suffix(b"\r\n")
        .or_else(|| bytes.strip_suffix(b"\n"))
        .unwrap_or(bytes);
    if trimmed.is_empty() {
        return Err(SessionError::InvalidJsonFrame(
            "empty NDJSON line".to_string(),
        ));
    }
    if trimmed.contains(&b'\n') {
        return Err(SessionError::InvalidJsonFrame(
            "multiple NDJSON frames in single decode buffer".to_string(),
        ));
    }
    serde_json::from_slice(trimmed).map_err(|e| SessionError::InvalidJsonFrame(e.to_string()))
}

// ---------------------------------------------------------------------------
// CompactBinary Serializer (Framed Little-Endian)
// ---------------------------------------------------------------------------

fn encode_framed(
    opcode: u8,
    write_payload: impl FnOnce(&mut Vec<u8>) -> Result<(), SessionError>,
) -> Result<Vec<u8>, SessionError> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&[PROTOCOL_MAGIC_VERSION, opcode, 0, 0]);
    write_payload(&mut out)?;
    let payload_len = out.len() - FRAME_HEADER_LEN;
    if payload_len > MAX_PAYLOAD_BYTES {
        return Err(SessionError::Codec(ProtoError::PayloadTooLarge {
            size: payload_len,
            max: MAX_PAYLOAD_BYTES,
        }));
    }
    let len_le = (payload_len as u16).to_le_bytes();
    out[2] = len_le[0];
    out[3] = len_le[1];
    Ok(out)
}

fn push_string(buf: &mut Vec<u8>, s: &str) -> Result<(), SessionError> {
    check_wire_string(s)?;
    buf.extend_from_slice(&(s.len() as u16).to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

struct BinCursor<'a> {
    buf: &'a [u8],
    offset: usize,
}

impl<'a> BinCursor<'a> {
    const fn new(buf: &'a [u8]) -> Self {
        Self { buf, offset: 0 }
    }

    fn read_bytes<const N: usize>(&mut self) -> Result<[u8; N], SessionError> {
        let end = self.offset.saturating_add(N);
        if end > self.buf.len() {
            return Err(SessionError::Codec(ProtoError::TruncatedFrame {
                expected: end,
                actual: self.buf.len(),
            }));
        }
        let mut arr = [0u8; N];
        arr.copy_from_slice(&self.buf[self.offset..end]);
        self.offset = end;
        Ok(arr)
    }

    fn read_u8(&mut self) -> Result<u8, SessionError> {
        Ok(self.read_bytes::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, SessionError> {
        Ok(u16::from_le_bytes(self.read_bytes::<2>()?))
    }

    fn read_u32(&mut self) -> Result<u32, SessionError> {
        Ok(u32::from_le_bytes(self.read_bytes::<4>()?))
    }

    fn read_i32(&mut self) -> Result<i32, SessionError> {
        Ok(i32::from_le_bytes(self.read_bytes::<4>()?))
    }

    fn read_u64(&mut self) -> Result<u64, SessionError> {
        Ok(u64::from_le_bytes(self.read_bytes::<8>()?))
    }

    fn read_string(&mut self) -> Result<String, SessionError> {
        let len = self.read_u16()? as usize;
        if len > MAX_WIRE_STRING_BYTES {
            return Err(SessionError::StringTooLong {
                len,
                max: MAX_WIRE_STRING_BYTES,
            });
        }
        let end = self.offset.saturating_add(len);
        if end > self.buf.len() {
            return Err(SessionError::Codec(ProtoError::TruncatedFrame {
                expected: end,
                actual: self.buf.len(),
            }));
        }
        let s = std::str::from_utf8(&self.buf[self.offset..end])
            .map_err(|_| SessionError::InvalidUtf8)?
            .to_string();
        self.offset = end;
        Ok(s)
    }

    fn ensure_empty(&self) -> Result<(), SessionError> {
        if self.offset != self.buf.len() {
            return Err(SessionError::Codec(ProtoError::TrailingBytes {
                expected: self.offset,
                actual: self.buf.len(),
            }));
        }
        Ok(())
    }
}

fn extract_complete_frame(bytes: &[u8]) -> Result<(u8, &[u8]), SessionError> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(SessionError::Codec(ProtoError::PayloadTooLarge {
            size: bytes.len().saturating_sub(FRAME_HEADER_LEN),
            max: MAX_PAYLOAD_BYTES,
        }));
    }
    let (hdr, payload, rest) = extract_frame(bytes)?;
    if !rest.is_empty() {
        return Err(SessionError::Codec(ProtoError::TrailingBytes {
            expected: FRAME_HEADER_LEN + hdr.payload_len as usize,
            actual: bytes.len(),
        }));
    }
    Ok((hdr.opcode, payload))
}

fn encode_client_cmd_binary(cmd: &CanonicalClientCommand) -> Result<Vec<u8>, SessionError> {
    match cmd {
        CanonicalClientCommand::Move {
            seq,
            timestamp_ms,
            position,
            yaw,
            is_sprinting,
        } => Ok(BinaryClientPacket::MoveInput {
            seq: *seq,
            timestamp_ms: *timestamp_ms,
            position: *position,
            yaw: *yaw,
            is_sprinting: *is_sprinting,
        }
        .encode()?),
        CanonicalClientCommand::Jump {
            seq,
            timestamp_ms,
            position,
            yaw,
        } => Ok(BinaryClientPacket::Jump {
            seq: *seq,
            timestamp_ms: *timestamp_ms,
            position: *position,
            yaw: *yaw,
        }
        .encode()?),
        CanonicalClientCommand::CastSkill {
            skill,
            target_entity,
            aim_yaw,
        } => Ok(BinaryClientPacket::CastSkill {
            skill: *skill,
            target_entity: *target_entity,
            aim_yaw: *aim_yaw,
        }
        .encode()?),
        CanonicalClientCommand::Ping {
            client_time_ms,
            nonce,
        } => Ok(BinaryClientPacket::Ping {
            client_time_ms: *client_time_ms,
            nonce: *nonce,
        }
        .encode()?),
        CanonicalClientCommand::Handshake {
            protocol_version,
            preferred_codec,
            session_token,
        } => encode_framed(canonical_client_opcode::HANDSHAKE, |buf| {
            buf.push(*protocol_version);
            buf.push(*preferred_codec as u8);
            push_string(buf, session_token)
        }),
        CanonicalClientCommand::InspectEstateGuards { estate_id } => {
            encode_framed(canonical_client_opcode::INSPECT_ESTATE_GUARDS, |buf| {
                buf.extend_from_slice(&estate_id.to_le_bytes());
                Ok(())
            })
        }
        CanonicalClientCommand::ListAuction {
            item_id,
            quantity,
            buyout_copper,
            duration_hours,
        } => encode_framed(canonical_client_opcode::LIST_AUCTION, |buf| {
            buf.extend_from_slice(&item_id.to_le_bytes());
            buf.extend_from_slice(&quantity.to_le_bytes());
            buf.extend_from_slice(&buyout_copper.to_le_bytes());
            buf.extend_from_slice(&duration_hours.to_le_bytes());
            Ok(())
        }),
        CanonicalClientCommand::BuyAuction {
            listing_id,
            max_copper,
        } => encode_framed(canonical_client_opcode::BUY_AUCTION, |buf| {
            buf.extend_from_slice(&listing_id.to_le_bytes());
            buf.extend_from_slice(&max_copper.to_le_bytes());
            Ok(())
        }),
    }
}

fn decode_client_cmd_binary(bytes: &[u8]) -> Result<CanonicalClientCommand, SessionError> {
    let (opcode, payload) = extract_complete_frame(bytes)?;
    match opcode {
        client_opcode::MOVE_INPUT
        | client_opcode::JUMP
        | client_opcode::CAST_SKILL
        | client_opcode::PING => {
            let pkt = BinaryClientPacket::decode(bytes)?;
            Ok(match pkt {
                BinaryClientPacket::MoveInput {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                    is_sprinting,
                } => CanonicalClientCommand::Move {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                    is_sprinting,
                },
                BinaryClientPacket::Jump {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                } => CanonicalClientCommand::Jump {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                },
                BinaryClientPacket::CastSkill {
                    skill,
                    target_entity,
                    aim_yaw,
                } => CanonicalClientCommand::CastSkill {
                    skill,
                    target_entity,
                    aim_yaw,
                },
                BinaryClientPacket::Ping {
                    client_time_ms,
                    nonce,
                } => CanonicalClientCommand::Ping {
                    client_time_ms,
                    nonce,
                },
            })
        }
        canonical_client_opcode::HANDSHAKE => {
            let mut c = BinCursor::new(payload);
            let protocol_version = c.read_u8()?;
            let preferred_codec = WireCodec::try_from(c.read_u8()?)?;
            let session_token = c.read_string()?;
            c.ensure_empty()?;
            Ok(CanonicalClientCommand::Handshake {
                protocol_version,
                preferred_codec,
                session_token,
            })
        }
        canonical_client_opcode::INSPECT_ESTATE_GUARDS => {
            let mut c = BinCursor::new(payload);
            let estate_id = c.read_u64()?;
            c.ensure_empty()?;
            Ok(CanonicalClientCommand::InspectEstateGuards { estate_id })
        }
        canonical_client_opcode::LIST_AUCTION => {
            let mut c = BinCursor::new(payload);
            let item_id = c.read_u32()?;
            let quantity = c.read_u32()?;
            let buyout_copper = c.read_u64()?;
            let duration_hours = c.read_u16()?;
            c.ensure_empty()?;
            Ok(CanonicalClientCommand::ListAuction {
                item_id,
                quantity,
                buyout_copper,
                duration_hours,
            })
        }
        canonical_client_opcode::BUY_AUCTION => {
            let mut c = BinCursor::new(payload);
            let listing_id = c.read_u64()?;
            let max_copper = c.read_u64()?;
            c.ensure_empty()?;
            Ok(CanonicalClientCommand::BuyAuction {
                listing_id,
                max_copper,
            })
        }
        other => Err(SessionError::Codec(ProtoError::InvalidOpcode(other))),
    }
}

fn encode_server_event_binary(ev: &CanonicalServerEvent) -> Result<Vec<u8>, SessionError> {
    match ev {
        CanonicalServerEvent::WorldDelta {
            tick,
            world_hour,
            zone_id,
            anchor_pos,
            entities,
        } => Ok(BinaryServerPacket::WorldDeltaBatch {
            tick: *tick,
            world_hour: *world_hour,
            zone_id: *zone_id,
            anchor_pos: *anchor_pos,
            entities: entities.clone(),
        }
        .encode()?),
        CanonicalServerEvent::CombatEvent {
            attacker_id,
            target_id,
            skill,
            damage,
            target_hp_byte,
            lethal_kill,
            attacker_pvp,
        } => Ok(BinaryServerPacket::CombatHit {
            attacker_id: *attacker_id,
            target_id: *target_id,
            skill: *skill,
            damage: *damage,
            target_hp_byte: *target_hp_byte,
            lethal_kill: *lethal_kill,
            attacker_pvp: *attacker_pvp,
        }
        .encode()?),
        CanonicalServerEvent::Pong {
            client_time_ms,
            server_time_ms,
            nonce,
        } => Ok(BinaryServerPacket::Pong {
            client_time_ms: *client_time_ms,
            server_time_ms: *server_time_ms,
            nonce: *nonce,
        }
        .encode()?),
        CanonicalServerEvent::HandshakeAck {
            protocol_version,
            negotiated_codec,
            session_id,
            accepted,
            reason,
        } => encode_framed(canonical_server_opcode::HANDSHAKE_ACK, |buf| {
            buf.push(*protocol_version);
            buf.push(*negotiated_codec as u8);
            buf.extend_from_slice(&session_id.to_le_bytes());
            buf.push(u8::from(*accepted));
            match reason {
                Some(r) => {
                    buf.push(1);
                    push_string(buf, r)?;
                }
                None => buf.push(0),
            }
            Ok(())
        }),
        CanonicalServerEvent::EstateGuardView { estate_id, guards } => {
            if guards.len() > u16::MAX as usize {
                return Err(SessionError::Codec(ProtoError::PayloadTooLarge {
                    size: guards.len(),
                    max: u16::MAX as usize,
                }));
            }
            encode_framed(canonical_server_opcode::ESTATE_GUARD_VIEW, |buf| {
                buf.extend_from_slice(&estate_id.to_le_bytes());
                buf.extend_from_slice(&(guards.len() as u16).to_le_bytes());
                for guard in guards {
                    buf.extend_from_slice(&guard.entity_id.to_le_bytes());
                    let pos_cm = quantize_vec3_cm_i32(guard.position)?;
                    for c in pos_cm {
                        buf.extend_from_slice(&c.to_le_bytes());
                    }
                    buf.extend_from_slice(&quantize_yaw_u16(guard.yaw)?.to_le_bytes());
                    buf.extend_from_slice(&guard.state.pack());
                    buf.extend_from_slice(&guard.zone_id.to_le_bytes());
                    buf.push(u8::from(guard.is_estate_guard));
                    match guard.estate_id {
                        Some(eid) => {
                            buf.push(1);
                            buf.extend_from_slice(&eid.to_le_bytes());
                        }
                        None => buf.push(0),
                    }
                    // When redacted (`None`), write ONLY a `0` presence byte — never serialize
                    // any hidden tier byte onto the wire!
                    match guard.hidden_guard_tier {
                        Some(tier) => {
                            buf.push(1);
                            buf.push(tier);
                        }
                        None => buf.push(0),
                    }
                    push_string(buf, &guard.display_label)?;
                }
                Ok(())
            })
        }
        CanonicalServerEvent::AuctionReceipt {
            listing_id,
            item_id,
            quantity,
            total_copper,
            accepted,
            note,
        } => encode_framed(canonical_server_opcode::AUCTION_RECEIPT, |buf| {
            buf.extend_from_slice(&listing_id.to_le_bytes());
            buf.extend_from_slice(&item_id.to_le_bytes());
            buf.extend_from_slice(&quantity.to_le_bytes());
            buf.extend_from_slice(&total_copper.to_le_bytes());
            buf.push(u8::from(*accepted));
            push_string(buf, note)
        }),
        CanonicalServerEvent::ErrorNotice { code, message } => {
            encode_framed(canonical_server_opcode::ERROR_NOTICE, |buf| {
                buf.extend_from_slice(&code.to_le_bytes());
                push_string(buf, message)
            })
        }
    }
}

fn decode_server_event_binary(bytes: &[u8]) -> Result<CanonicalServerEvent, SessionError> {
    let (opcode, payload) = extract_complete_frame(bytes)?;
    match opcode {
        server_opcode::WORLD_DELTA_BATCH | server_opcode::COMBAT_HIT | server_opcode::PONG => {
            let pkt = BinaryServerPacket::decode(bytes)?;
            Ok(match pkt {
                BinaryServerPacket::WorldDeltaBatch {
                    tick,
                    world_hour,
                    zone_id,
                    anchor_pos,
                    entities,
                } => CanonicalServerEvent::WorldDelta {
                    tick,
                    world_hour,
                    zone_id,
                    anchor_pos,
                    entities,
                },
                BinaryServerPacket::CombatHit {
                    attacker_id,
                    target_id,
                    skill,
                    damage,
                    target_hp_byte,
                    lethal_kill,
                    attacker_pvp,
                } => CanonicalServerEvent::CombatEvent {
                    attacker_id,
                    target_id,
                    skill,
                    damage,
                    target_hp_byte,
                    lethal_kill,
                    attacker_pvp,
                },
                BinaryServerPacket::Pong {
                    client_time_ms,
                    server_time_ms,
                    nonce,
                } => CanonicalServerEvent::Pong {
                    client_time_ms,
                    server_time_ms,
                    nonce,
                },
                BinaryServerPacket::ZoneHandoff { .. } => {
                    return Err(SessionError::Codec(ProtoError::InvalidOpcode(
                        server_opcode::ZONE_HANDOFF,
                    )));
                }
            })
        }
        canonical_server_opcode::HANDSHAKE_ACK => {
            let mut c = BinCursor::new(payload);
            let protocol_version = c.read_u8()?;
            let negotiated_codec = WireCodec::try_from(c.read_u8()?)?;
            let session_id = c.read_u64()?;
            let accepted = c.read_u8()? != 0;
            let has_reason = c.read_u8()?;
            let reason = if has_reason != 0 {
                Some(c.read_string()?)
            } else {
                None
            };
            c.ensure_empty()?;
            Ok(CanonicalServerEvent::HandshakeAck {
                protocol_version,
                negotiated_codec,
                session_id,
                accepted,
                reason,
            })
        }
        canonical_server_opcode::ESTATE_GUARD_VIEW => {
            let mut c = BinCursor::new(payload);
            let estate_id = c.read_u64()?;
            let count = c.read_u16()? as usize;
            // Minimum possible serialized record is 29 bytes (8+12+2+2+2+1+1+1+2 = 31 B).
            if count.saturating_mul(31) > payload.len() {
                return Err(SessionError::Codec(ProtoError::TruncatedFrame {
                    expected: count.saturating_mul(31),
                    actual: payload.len(),
                }));
            }
            let mut guards = Vec::with_capacity(count);
            for _ in 0..count {
                let entity_id = c.read_u64()?;
                let pos_cm = [c.read_i32()?, c.read_i32()?, c.read_i32()?];
                let position = dequantize_vec3_cm_i32(pos_cm);
                let yaw = dequantize_yaw_u16(c.read_u16()?);
                let state = PackedEntityState::unpack(c.read_bytes::<2>()?)?;
                let zone_id = c.read_u16()?;
                let is_estate_guard = c.read_u8()? != 0;
                let guard_estate_id = if c.read_u8()? != 0 {
                    Some(c.read_u64()?)
                } else {
                    None
                };
                let hidden_guard_tier = if c.read_u8()? != 0 {
                    Some(c.read_u8()?)
                } else {
                    None
                };
                let display_label = c.read_string()?;
                guards.push(VisibleEntityRecord {
                    entity_id,
                    position,
                    yaw,
                    state,
                    zone_id,
                    display_label,
                    is_estate_guard,
                    estate_id: guard_estate_id,
                    hidden_guard_tier,
                });
            }
            c.ensure_empty()?;
            Ok(CanonicalServerEvent::EstateGuardView { estate_id, guards })
        }
        canonical_server_opcode::AUCTION_RECEIPT => {
            let mut c = BinCursor::new(payload);
            let listing_id = c.read_u64()?;
            let item_id = c.read_u32()?;
            let quantity = c.read_u32()?;
            let total_copper = c.read_u64()?;
            let accepted = c.read_u8()? != 0;
            let note = c.read_string()?;
            c.ensure_empty()?;
            Ok(CanonicalServerEvent::AuctionReceipt {
                listing_id,
                item_id,
                quantity,
                total_copper,
                accepted,
                note,
            })
        }
        canonical_server_opcode::ERROR_NOTICE => {
            let mut c = BinCursor::new(payload);
            let code = c.read_u16()?;
            let message = c.read_string()?;
            c.ensure_empty()?;
            Ok(CanonicalServerEvent::ErrorNotice { code, message })
        }
        other => Err(SessionError::Codec(ProtoError::InvalidOpcode(other))),
    }
}
