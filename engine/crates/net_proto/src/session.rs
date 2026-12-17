//! Canonical Command/Event Wire Layer & Single-Session Negotiated Codec.
//!
//! Eliminates dual JSON/Binary handler divergence by routing every session through
//! ONE canonical command/event enum (`CanonicalClientCommand` / `CanonicalServerEvent`)
//! backed by TWO wire serializers (`WireCodec::JsonNdjson` and `WireCodec::CompactBinary`)
//! negotiated exactly once during the authenticated session handshake.

use crate::codec::{
    client_opcode, dequantize_vec3_cm_i32, dequantize_yaw_u16, extract_frame,
    quantize_vec3_cm_i32, quantize_yaw_u16, server_opcode, validate_position_bounds,
    BinaryClientPacket, BinaryServerPacket, CompactEntityDelta, PackedEntityState, ProtoError,
    PvpFlagState, StarterSkill, FRAME_HEADER_LEN, MAX_FRAME_BYTES, MAX_PAYLOAD_BYTES,
    PROTOCOL_MAGIC_VERSION,
};
use crate::replicator::VisibleEntityRecord;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

/// Environment variable storing the runtime HMAC-SHA256 signing secret.
pub const AUTH_SECRET_ENV_VAR: &str = "VELDRIS_AUTH_SECRET";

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

    #[error("session token expired at {expires_at_ms}ms (current time {now_ms}ms)")]
    ExpiredSessionToken { expires_at_ms: u64, now_ms: u64 },

    #[error("session token or session has been revoked")]
    RevokedSessionToken,

    #[error("missing or empty runtime auth secret in environment variable {AUTH_SECRET_ENV_VAR}")]
    MissingAuthSecret,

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

#[derive(Debug, Clone)]
struct RegisteredTokenEntry {
    identity: ValidatedSession,
    expires_at_ms: Option<u64>,
}

/// Authoritative validator for non-empty signed or registered session tokens.
///
/// Supports both:
/// - Explicitly registered tokens (`register_token` / `register_token_with_expiry`), and
/// - Stateless RFC 2104 **HMAC-SHA256** signed tokens (`sign_token` / `sign_token_with_expiry`
///   + `with_signing_secret` / `from_env`) formatted as
///   `v2.<account_id>.<session_id>.<expires_at_ms>.<64-hex-hmac-sha256>`.
///
/// Enforces token expiration and supports explicit token and session revocation
/// (`revoke_token` / `revoke_session`) so logged-out or kicked tokens can never be replayed.
#[derive(Debug, Clone, Default)]
pub struct SessionAuthValidator {
    registered_tokens: HashMap<String, RegisteredTokenEntry>,
    revoked_tokens: HashSet<String>,
    revoked_sessions: HashSet<u64>,
    signing_secret: Option<Vec<u8>>,
}

impl SessionAuthValidator {
    /// Create a validator accepting only explicitly registered tokens.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create a validator capable of verifying HMAC-SHA256 signed session tokens minted with `secret`.
    pub fn with_signing_secret(secret: impl Into<Vec<u8>>) -> Self {
        Self {
            registered_tokens: HashMap::new(),
            revoked_tokens: HashSet::new(),
            revoked_sessions: HashSet::new(),
            signing_secret: Some(secret.into()),
        }
    }

    /// Read the runtime signing secret from [`AUTH_SECRET_ENV_VAR`] (`VELDRIS_AUTH_SECRET`).
    ///
    /// Returns `Err(SessionError::MissingAuthSecret)` if unset or empty/whitespace-only.
    pub fn from_env() -> Result<Self, SessionError> {
        let secret = std::env::var(AUTH_SECRET_ENV_VAR)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or(SessionError::MissingAuthSecret)?;
        Ok(Self::with_signing_secret(secret.into_bytes()))
    }

    /// Load signing secret from [`AUTH_SECRET_ENV_VAR`] (`VELDRIS_AUTH_SECRET`) if present and
    /// non-empty, falling back to `fallback_secret` (convenient for dev/test harnesses).
    pub fn from_env_or_secret(fallback_secret: impl Into<Vec<u8>>) -> Self {
        match Self::from_env() {
            Ok(v) => v,
            Err(_) => Self::with_signing_secret(fallback_secret),
        }
    }

    /// Register a pre-issued opaque session token for `(account_id, session_id)` without expiry.
    pub fn register_token(
        &mut self,
        token: impl Into<String>,
        account_id: u64,
        session_id: u64,
    ) -> Result<(), SessionError> {
        self.register_token_with_expiry(token, account_id, session_id, None)
    }

    /// Register a pre-issued opaque session token with an optional `expires_at_ms` deadline.
    pub fn register_token_with_expiry(
        &mut self,
        token: impl Into<String>,
        account_id: u64,
        session_id: u64,
        expires_at_ms: Option<u64>,
    ) -> Result<(), SessionError> {
        let token = token.into();
        if token.trim().is_empty() {
            return Err(SessionError::EmptySessionToken);
        }
        self.revoked_tokens.remove(&token);
        self.registered_tokens.insert(
            token,
            RegisteredTokenEntry {
                identity: ValidatedSession {
                    account_id,
                    session_id,
                },
                expires_at_ms,
            },
        );
        Ok(())
    }

    /// Revoke a registered or stateless signed session token so it can never be replayed.
    ///
    /// Returns `true` if the token was actively registered or newly added to the revocation list.
    pub fn revoke_token(&mut self, token: &str) -> bool {
        let removed_reg = self.registered_tokens.remove(token).is_some();
        let added_revoked = if !token.trim().is_empty() {
            self.revoked_tokens.insert(token.to_string())
        } else {
            false
        };
        removed_reg || added_revoked
    }

    /// Revoke an entire `session_id` (e.g., on logout or anti-cheat kick), blocking all
    /// registered and stateless HMAC-SHA256 tokens carrying that `session_id`.
    pub fn revoke_session(&mut self, session_id: u64) -> bool {
        let before_len = self.registered_tokens.len();
        self.registered_tokens
            .retain(|_, entry| entry.identity.session_id != session_id);
        let removed_any = self.registered_tokens.len() < before_len;
        let newly_revoked = self.revoked_sessions.insert(session_id);
        removed_any || newly_revoked
    }

    /// Whether a specific token string has been explicitly revoked.
    #[inline]
    pub fn is_token_revoked(&self, token: &str) -> bool {
        self.revoked_tokens.contains(token)
    }

    /// Whether `session_id` has been explicitly revoked.
    #[inline]
    pub fn is_session_revoked(&self, session_id: u64) -> bool {
        self.revoked_sessions.contains(&session_id)
    }

    /// Mint a deterministic non-expiring HMAC-SHA256 signed session token verifiable by any
    /// validator sharing `secret`.
    pub fn sign_token(account_id: u64, session_id: u64, secret: &[u8]) -> String {
        Self::sign_token_with_expiry(account_id, session_id, 0, secret)
    }

    /// Mint a deterministic HMAC-SHA256 signed session token expiring at `expires_at_ms`
    /// (`0` denotes no expiration).
    pub fn sign_token_with_expiry(
        account_id: u64,
        session_id: u64,
        expires_at_ms: u64,
        secret: &[u8],
    ) -> String {
        let payload = format!("v2.{}.{}.{}", account_id, session_id, expires_at_ms);
        let mac = hmac_sha256(secret, payload.as_bytes());
        format!("{}.{}", payload, encode_hex_32(&mac))
    }

    /// Validate a client's `session_token` against the current wall-clock time (`UNIX_EPOCH` ms).
    pub fn validate(&self, token: &str) -> Result<ValidatedSession, SessionError> {
        self.validate_at(token, current_unix_ms())
    }

    /// Validate a client's `session_token` at an explicit authoritative timestamp `now_ms`.
    ///
    /// Enforces:
    /// 1. Non-empty token string,
    /// 2. Explicit token revocation (`revoke_token`) and session revocation (`revoke_session`),
    /// 3. Constant-time HMAC-SHA256 tag verification (for signed tokens),
    /// 4. Token expiration (`expires_at_ms != 0 && now_ms >= expires_at_ms`).
    pub fn validate_at(&self, token: &str, now_ms: u64) -> Result<ValidatedSession, SessionError> {
        if token.trim().is_empty() {
            return Err(SessionError::EmptySessionToken);
        }

        if self.revoked_tokens.contains(token) {
            return Err(SessionError::RevokedSessionToken);
        }

        if let Some(entry) = self.registered_tokens.get(token) {
            if self.revoked_sessions.contains(&entry.identity.session_id) {
                return Err(SessionError::RevokedSessionToken);
            }
            if let Some(exp) = entry.expires_at_ms {
                if now_ms >= exp {
                    return Err(SessionError::ExpiredSessionToken {
                        expires_at_ms: exp,
                        now_ms,
                    });
                }
            }
            return Ok(entry.identity.clone());
        }

        if let Some(secret) = &self.signing_secret {
            if let Some((identity, expires_at_ms)) = verify_signed_token(token, secret) {
                if self.revoked_sessions.contains(&identity.session_id) {
                    return Err(SessionError::RevokedSessionToken);
                }
                if expires_at_ms != 0 && now_ms >= expires_at_ms {
                    return Err(SessionError::ExpiredSessionToken {
                        expires_at_ms,
                        now_ms,
                    });
                }
                return Ok(identity);
            }
        }

        Err(SessionError::InvalidSessionToken)
    }
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

// ---------------------------------------------------------------------------
// Pure-Rust FIPS 180-4 SHA-256 & RFC 2104 HMAC-SHA256 (Zero External Crates)
// ---------------------------------------------------------------------------

const SHA256_H0: [u32; 8] = [
    0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a, 0x510e_527f, 0x9b05_688c, 0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_K: [u32; 64] = [
    0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5, 0x3956_c25b, 0x59f1_11f1, 0x923f_82a4,
    0xab1c_5ed5, 0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3, 0x72be_5d74, 0x80de_b1fe,
    0x9bdc_06a7, 0xc19b_f174, 0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc, 0x2de9_2c6f,
    0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da, 0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
    0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967, 0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc,
    0x5338_0d13, 0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85, 0xa2bf_e8a1, 0xa81a_664b,
    0xc24b_8b70, 0xc76c_51a3, 0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070, 0x19a4_c116,
    0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5, 0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
    0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208, 0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7,
    0xc671_78f2,
];

fn sha256_compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for i in 0..16 {
        let j = i * 4;
        w[i] = u32::from_be_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
    state[4] = state[4].wrapping_add(e);
    state[5] = state[5].wrapping_add(f);
    state[6] = state[6].wrapping_add(g);
    state[7] = state[7].wrapping_add(h);
}

/// Compute a FIPS 180-4 SHA-256 digest in pure Rust with zero external dependencies.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state = SHA256_H0;
    let mut chunks = data.chunks_exact(64);
    for chunk in chunks.by_ref() {
        let block: &[u8; 64] = chunk.try_into().expect("64-byte chunk");
        sha256_compress(&mut state, block);
    }

    let rem = chunks.remainder();
    let mut tail = [0u8; 128];
    tail[..rem.len()].copy_from_slice(rem);
    tail[rem.len()] = 0x80;

    let total_bits = (data.len() as u64).wrapping_mul(8);
    let pad_len = if rem.len() + 1 + 8 <= 64 { 64 } else { 128 };
    tail[pad_len - 8..pad_len].copy_from_slice(&total_bits.to_be_bytes());

    let block0: &[u8; 64] = tail[0..64].try_into().expect("first tail block");
    sha256_compress(&mut state, block0);
    if pad_len == 128 {
        let block1: &[u8; 64] = tail[64..128].try_into().expect("second tail block");
        sha256_compress(&mut state, block1);
    }

    let mut out = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Compute an RFC 2104 HMAC-SHA256 message authentication code in pure Rust.
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha256(key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    for &b in &key_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(message);
    let inner_hash = sha256(&inner);

    let mut outer = [0u8; 64 + 32];
    for (dst, &b) in outer[..64].iter_mut().zip(key_block.iter()) {
        *dst = b ^ 0x5c;
    }
    outer[64..].copy_from_slice(&inner_hash);
    sha256(&outer)
}

#[inline]
fn constant_time_eq_bytes(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff: u8 = 0;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    std::hint::black_box(diff) == 0
}

fn encode_hex_32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn decode_hex_32(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let hex_val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = hex_val(bytes[i * 2])?;
        let lo = hex_val(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn verify_signed_token(token: &str, secret: &[u8]) -> Option<(ValidatedSession, u64)> {
    let mut parts = token.split('.');
    let ver = parts.next()?;
    let account_str = parts.next()?;
    let session_str = parts.next()?;
    let expires_str = parts.next()?;
    let tag_str = parts.next()?;
    if parts.next().is_some() || ver != "v2" || tag_str.len() != 64 {
        return None;
    }
    let account_id = account_str.parse::<u64>().ok()?;
    let session_id = session_str.parse::<u64>().ok()?;
    let expires_at_ms = expires_str.parse::<u64>().ok()?;
    let provided_tag = decode_hex_32(tag_str)?;
    let payload = format!("v2.{}.{}.{}", account_id, session_id, expires_at_ms);
    let expected_tag = hmac_sha256(secret, payload.as_bytes());
    if constant_time_eq_bytes(&provided_tag, &expected_tag) {
        Some((
            ValidatedSession {
                account_id,
                session_id,
            },
            expires_at_ms,
        ))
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
        self.admit_command_at(cmd, validator, current_unix_ms())
    }

    /// Process a client command through the session gate at an explicit authoritative `now_ms`.
    pub fn admit_command_at(
        &mut self,
        cmd: &CanonicalClientCommand,
        validator: &SessionAuthValidator,
        now_ms: u64,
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
                let identity = validator.validate_at(session_token, now_ms)?;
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
///
/// Validates finite floats, string length caps, and coordinate bounds identically for both
/// `JsonNdjson` and `CompactBinary` frames.
pub fn decode_client_cmd(
    codec: WireCodec,
    bytes: &[u8],
) -> Result<CanonicalClientCommand, SessionError> {
    let cmd = match codec {
        WireCodec::JsonNdjson => decode_ndjson(bytes)?,
        WireCodec::CompactBinary => decode_client_cmd_binary(bytes)?,
    };
    validate_client_cmd_values(&cmd)?;
    Ok(cmd)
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
///
/// Validates finite floats, string length caps, and coordinate bounds identically for both
/// `JsonNdjson` and `CompactBinary` frames.
pub fn decode_server_event(
    codec: WireCodec,
    bytes: &[u8],
) -> Result<CanonicalServerEvent, SessionError> {
    let ev = match codec {
        WireCodec::JsonNdjson => decode_ndjson(bytes)?,
        WireCodec::CompactBinary => decode_server_event_binary(bytes)?,
    };
    validate_server_event_values(&ev)?;
    Ok(ev)
}

// ---------------------------------------------------------------------------
// Shared Validation & NDJSON Serializer
// ---------------------------------------------------------------------------

fn check_position_vec3(v: [f32; 3]) -> Result<(), SessionError> {
    validate_position_bounds(v)?;
    Ok(())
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
            check_position_vec3(*position)?;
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
            check_position_vec3(*anchor_pos)?;
            for ent in entities {
                check_position_vec3(ent.position)?;
                check_finite(ent.yaw)?;
            }
            Ok(())
        }
        CanonicalServerEvent::EstateGuardView { guards, .. } => {
            for guard in guards {
                check_position_vec3(guard.position)?;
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
