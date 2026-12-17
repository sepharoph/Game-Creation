//! Zero-dependency compact binary MMO wire protocol codec.
//!
//! Frame layout (all multi-byte integers are little-endian):
//! ```text
//! [u8 magic_version][u8 opcode][u16 payload_len][payload...]
//! ```
//!
//! Design properties:
//! - Hard 64 KB (`65_536` byte) frame ceiling (`MAX_FRAME_BYTES`) prevents allocation DoS.
//! - Zero-copy frame slicing (`extract_frame`) and zero-allocation delta streaming
//!   (`WorldDeltaBatchView`) read directly from borrowed network buffers.
//! - 20-byte per-entity delta records (`ENTITY_DELTA_RECORD_BYTES`) achieve >8x bandwidth
//!   savings over `serde_json` NDJSON during 500-player Castle Sieges.

use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use thiserror::Error;

/// Protocol magic nibble (`0xA0`) + wire version (`0x01`).
pub const PROTOCOL_MAGIC_VERSION: u8 = 0xA1;

/// Fixed little-endian frame header size in bytes:
/// `[u8 magic_version][u8 opcode][u16 payload_len]`.
pub const FRAME_HEADER_LEN: usize = 4;

/// Maximum allowed single frame size in bytes (64 KB DoS ceiling).
pub const MAX_FRAME_BYTES: usize = 64 * 1024;

/// Maximum payload bytes inside a single frame (`65_532` bytes).
pub const MAX_PAYLOAD_BYTES: usize = MAX_FRAME_BYTES - FRAME_HEADER_LEN;

/// Fixed wire size of a `WorldDeltaBatch` payload header (before entity records).
pub const WORLD_DELTA_HEADER_BYTES: usize = 26;

/// Fixed wire size of one quantized entity delta record in `WorldDeltaBatch`.
///
/// Layout (20 bytes):
/// - `entity_id: u64` (8 B)
/// - `dx_cm: i16`, `dy_cm: i16`, `dz_cm: i16` (6 B, relative to batch anchor)
/// - `yaw_q: u16` (2 B, quantized `0..2π`)
/// - `packed_state: [u8; 2]` (2 B, `PvpFlagState`, `ProfessionUniform`, `is_jumping`, `hp_byte`)
/// - `zone_id: u16` (2 B)
pub const ENTITY_DELTA_RECORD_BYTES: usize = 20;

/// Scale factor for centimeter quantization (`100` units per meter).
pub const CM_PER_METER: f32 = 100.0;
/// Inverse scale factor for centimeter dequantization (`0.01` meters per unit).
pub const METERS_PER_CM: f32 = 0.01;
/// Maximum positive relative offset per axis representable in `i16` centimeters (`327.67` m).
pub const MAX_DELTA_METERS: f32 = 327.67;

/// Client-to-server wire opcodes (`0x01..=0x04`).
pub mod client_opcode {
    pub const MOVE_INPUT: u8 = 0x01;
    pub const JUMP: u8 = 0x02;
    pub const CAST_SKILL: u8 = 0x03;
    pub const PING: u8 = 0x04;
}

/// Server-to-client wire opcodes (`0x81..=0x84`).
pub mod server_opcode {
    pub const WORLD_DELTA_BATCH: u8 = 0x81;
    pub const COMBAT_HIT: u8 = 0x82;
    pub const ZONE_HANDOFF: u8 = 0x83;
    pub const PONG: u8 = 0x84;
}

/// Errors produced during wire framing, quantization, or bounds validation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProtoError {
    #[error("truncated wire frame: expected at least {expected} bytes, got {actual}")]
    TruncatedFrame { expected: usize, actual: usize },

    #[error("invalid protocol magic/version byte: expected 0x{expected:02X}, got 0x{actual:02X}")]
    InvalidVersion { expected: u8, actual: u8 },

    #[error("invalid wire opcode: 0x{0:02X}")]
    InvalidOpcode(u8),

    #[error("frame payload too large: {size} bytes exceeds max {max} bytes")]
    PayloadTooLarge { size: usize, max: usize },

    #[error("trailing bytes after frame payload: expected {expected}, actual {actual}")]
    TrailingBytes { expected: usize, actual: usize },

    #[error("invalid {kind} enum discriminant: {value}")]
    InvalidEnumValue { kind: &'static str, value: u8 },

    #[error("non-finite float (NaN or Infinity) cannot be encoded on the wire")]
    NonFiniteFloat,

    #[error("quantized coordinate out of representable range: {value_cm} cm")]
    CoordinateOutOfRange { value_cm: i64 },

    #[error(
        "world delta entity offset out of i16 range on axis {axis}: {delta_cm} cm (max ±32767 cm)"
    )]
    DeltaOutOfRange { axis: &'static str, delta_cm: i64 },

    #[error(
        "world delta entity count mismatch: declared {declared} records ({declared_bytes} B), payload has {actual_bytes} B"
    )]
    EntityCountMismatch {
        declared: usize,
        declared_bytes: usize,
        actual_bytes: usize,
    },
}

/// Compact 2-bit wire representation of `world_schema::PvpFlagState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum PvpFlagState {
    #[default]
    Neutral = 0,
    Flagged = 1,
    Chaotic = 2,
}

impl TryFrom<u8> for PvpFlagState {
    type Error = ProtoError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Neutral),
            1 => Ok(Self::Flagged),
            2 => Ok(Self::Chaotic),
            other => Err(ProtoError::InvalidEnumValue {
                kind: "PvpFlagState",
                value: other,
            }),
        }
    }
}

/// Compact 3-bit wire representation of `world_schema::ProfessionUniform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum ProfessionUniform {
    #[default]
    CombatArmor = 0,
    MinersOutfit = 1,
    LumberjackGear = 2,
    SkinnersGear = 3,
    BlacksmithApron = 4,
    WeaversRobes = 5,
}

impl TryFrom<u8> for ProfessionUniform {
    type Error = ProtoError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::CombatArmor),
            1 => Ok(Self::MinersOutfit),
            2 => Ok(Self::LumberjackGear),
            3 => Ok(Self::SkinnersGear),
            4 => Ok(Self::BlacksmithApron),
            5 => Ok(Self::WeaversRobes),
            other => Err(ProtoError::InvalidEnumValue {
                kind: "ProfessionUniform",
                value: other,
            }),
        }
    }
}

/// Compact wire representation of `world_schema::StarterSkill`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum StarterSkill {
    FighterStrike = 0,
    MageBolt = 1,
}

impl TryFrom<u8> for StarterSkill {
    type Error = ProtoError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::FighterStrike),
            1 => Ok(Self::MageBolt),
            other => Err(ProtoError::InvalidEnumValue {
                kind: "StarterSkill",
                value: other,
            }),
        }
    }
}

/// Bit-packed 2-byte entity state:
/// - Byte 0: `bits 0..=1` `PvpFlagState`, `bits 2..=4` `ProfessionUniform`, `bit 5` `is_jumping`, `bits 6..=7` reserved (0).
/// - Byte 1: `hp_byte` (`0..=255` normalized HP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PackedEntityState {
    pub pvp_flag: PvpFlagState,
    pub uniform: ProfessionUniform,
    pub is_jumping: bool,
    pub hp_byte: u8,
}

impl PackedEntityState {
    /// Wire byte length of a packed entity state.
    pub const WIRE_SIZE: usize = 2;

    /// Pack `PvpFlagState`, `ProfessionUniform`, `is_jumping`, and `hp_byte` into 2 bytes.
    #[inline]
    pub const fn pack(self) -> [u8; 2] {
        let mut flags: u8 = (self.pvp_flag as u8) & 0b0000_0011;
        flags |= ((self.uniform as u8) & 0b0000_0111) << 2;
        if self.is_jumping {
            flags |= 1 << 5;
        }
        [flags, self.hp_byte]
    }

    /// Unpack 2 wire bytes back into `PackedEntityState` with strict enum validation.
    #[inline]
    pub fn unpack(bytes: [u8; 2]) -> Result<Self, ProtoError> {
        let flags = bytes[0];
        let pvp_flag = PvpFlagState::try_from(flags & 0b0000_0011)?;
        let uniform = ProfessionUniform::try_from((flags >> 2) & 0b0000_0111)?;
        let is_jumping = (flags & (1 << 5)) != 0;
        Ok(Self {
            pvp_flag,
            uniform,
            is_jumping,
            hp_byte: bytes[1],
        })
    }

    /// Quantize a normalized `0.0..=1.0` HP fraction into `0..=255`.
    #[inline]
    pub fn hp_byte_from_fraction(fraction: f32) -> u8 {
        if !fraction.is_finite() {
            return 0;
        }
        (fraction.clamp(0.0, 1.0) * 255.0).round() as u8
    }

    /// Convert `hp_byte` back to a normalized `0.0..=1.0` fraction.
    #[inline]
    pub fn hp_fraction(self) -> f32 {
        self.hp_byte as f32 / 255.0
    }
}

/// Decoded fixed 4-byte frame header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    pub version: u8,
    pub opcode: u8,
    pub payload_len: u16,
}

/// Quantize meters to `i32` centimeters (`±21,474 km` range, `0.005 m` max error).
#[inline]
pub fn quantize_cm_i32(meters: f32) -> Result<i32, ProtoError> {
    if !meters.is_finite() {
        return Err(ProtoError::NonFiniteFloat);
    }
    let cm = (meters as f64 * CM_PER_METER as f64).round();
    if cm < i32::MIN as f64 || cm > i32::MAX as f64 {
        return Err(ProtoError::CoordinateOutOfRange {
            value_cm: cm.clamp(i64::MIN as f64, i64::MAX as f64) as i64,
        });
    }
    Ok(cm as i32)
}

/// Dequantize `i32` centimeters back to meters.
#[inline]
pub fn dequantize_cm_i32(cm: i32) -> f32 {
    cm as f32 * METERS_PER_CM
}

/// Quantize a 3D meter vector into `[i32; 3]` centimeters.
#[inline]
pub fn quantize_vec3_cm_i32(pos: [f32; 3]) -> Result<[i32; 3], ProtoError> {
    Ok([
        quantize_cm_i32(pos[0])?,
        quantize_cm_i32(pos[1])?,
        quantize_cm_i32(pos[2])?,
    ])
}

/// Dequantize `[i32; 3]` centimeters back into a 3D meter vector.
#[inline]
pub fn dequantize_vec3_cm_i32(cm: [i32; 3]) -> [f32; 3] {
    [
        dequantize_cm_i32(cm[0]),
        dequantize_cm_i32(cm[1]),
        dequantize_cm_i32(cm[2]),
    ]
}

/// Validate that a 3D world position has finite components within the wire protocol's
/// representable centimeter bounds (`±21,474,836.47 m`, identical to `CompactBinary`).
#[inline]
pub fn validate_position_bounds(pos: [f32; 3]) -> Result<(), ProtoError> {
    quantize_vec3_cm_i32(pos).map(|_| ())
}

/// Quantize a relative meter offset to `i16` centimeters (`±327.67 m` range).
#[inline]
pub fn quantize_delta_cm_i16(axis: &'static str, delta_meters: f32) -> Result<i16, ProtoError> {
    if !delta_meters.is_finite() {
        return Err(ProtoError::NonFiniteFloat);
    }
    let cm = (delta_meters as f64 * CM_PER_METER as f64).round();
    if cm < i16::MIN as f64 || cm > i16::MAX as f64 {
        return Err(ProtoError::DeltaOutOfRange {
            axis,
            delta_cm: cm.clamp(i64::MIN as f64, i64::MAX as f64) as i64,
        });
    }
    Ok(cm as i16)
}

/// Dequantize an `i16` centimeter delta back to meters.
#[inline]
pub fn dequantize_delta_cm_i16(cm: i16) -> f32 {
    cm as f32 * METERS_PER_CM
}

/// Quantize a radian yaw angle into `u16` (`0..=65535` spanning `0..2π`).
#[inline]
pub fn quantize_yaw_u16(yaw_rad: f32) -> Result<u16, ProtoError> {
    if !yaw_rad.is_finite() {
        return Err(ProtoError::NonFiniteFloat);
    }
    let normalized = yaw_rad.rem_euclid(TAU);
    let scaled = ((normalized as f64 / TAU as f64) * 65536.0).round() as u32;
    Ok((scaled & 0xFFFF) as u16)
}

/// Dequantize a `u16` wire yaw back to radians in `[0, 2π)`.
#[inline]
pub fn dequantize_yaw_u16(yaw_q: u16) -> f32 {
    (yaw_q as f32 / 65536.0) * TAU
}

/// Quantize 24-hour world clock (`0.0..24.0`) to `u16`.
#[inline]
pub fn quantize_world_hour_u16(hour: f32) -> Result<u16, ProtoError> {
    if !hour.is_finite() {
        return Err(ProtoError::NonFiniteFloat);
    }
    let norm = hour.rem_euclid(24.0);
    Ok(((norm / 24.0) * 65535.0).round().clamp(0.0, 65535.0) as u16)
}

/// Dequantize a `u16` wire world clock back to `0.0..=24.0`.
#[inline]
pub fn dequantize_world_hour_u16(q: u16) -> f32 {
    (q as f32 / 65535.0) * 24.0
}

/// Compact 20-byte per-entity delta record transmitted inside `WorldDeltaBatch`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompactEntityDelta {
    pub entity_id: u64,
    pub position: [f32; 3],
    pub yaw: f32,
    pub state: PackedEntityState,
    pub zone_id: u16,
}

/// Client-to-server binary wire packets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BinaryClientPacket {
    MoveInput {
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
    Ping {
        client_time_ms: u64,
        nonce: u32,
    },
}

/// Server-to-client binary wire packets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum BinaryServerPacket {
    WorldDeltaBatch {
        tick: u64,
        world_hour: f32,
        zone_id: u16,
        anchor_pos: [f32; 3],
        entities: Vec<CompactEntityDelta>,
    },
    CombatHit {
        attacker_id: u64,
        target_id: u64,
        skill: StarterSkill,
        damage: f32,
        target_hp_byte: u8,
        lethal_kill: bool,
        attacker_pvp: PvpFlagState,
    },
    ZoneHandoff {
        entity_id: u64,
        from_zone: u16,
        to_zone: u16,
        spawn_pos: [f32; 3],
        handoff_token: u64,
    },
    Pong {
        client_time_ms: u64,
        server_time_ms: u64,
        nonce: u32,
    },
}

/// Zero-copy view over an encoded `WorldDeltaBatch` frame's payload.
///
/// Allows reading batch metadata and iterating over all 20-byte `CompactEntityDelta`
/// records directly from the incoming `&[u8]` buffer without allocating a `Vec`.
#[derive(Debug, Clone, Copy)]
pub struct WorldDeltaBatchView<'a> {
    pub tick: u64,
    pub world_hour: f32,
    pub zone_id: u16,
    anchor_cm: [i32; 3],
    pub entity_count: usize,
    records_slice: &'a [u8],
}

impl<'a> WorldDeltaBatchView<'a> {
    /// Dequantized world anchor position in meters.
    #[inline]
    pub fn anchor_pos(&self) -> [f32; 3] {
        dequantize_vec3_cm_i32(self.anchor_cm)
    }

    /// Zero-allocation iterator decoding 20-byte entity records directly from the frame slice.
    #[inline]
    pub fn records(&self) -> EntityDeltaIter<'a> {
        EntityDeltaIter {
            anchor_pos: self.anchor_pos(),
            remaining: self.records_slice,
        }
    }
}

/// Zero-copy iterator over 20-byte entity records in a `WorldDeltaBatchView`.
pub struct EntityDeltaIter<'a> {
    anchor_pos: [f32; 3],
    remaining: &'a [u8],
}

impl Iterator for EntityDeltaIter<'_> {
    type Item = Result<CompactEntityDelta, ProtoError>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining.len() < ENTITY_DELTA_RECORD_BYTES {
            return None;
        }
        let (rec, rest) = self.remaining.split_at(ENTITY_DELTA_RECORD_BYTES);
        self.remaining = rest;
        Some(decode_entity_delta_slice(rec, self.anchor_pos))
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let count = self.remaining.len() / ENTITY_DELTA_RECORD_BYTES;
        (count, Some(count))
    }
}

/// Zero-copy slice cursor over `&'a [u8]`.
struct SliceReader<'a> {
    buf: &'a [u8],
    offset: usize,
}

impl<'a> SliceReader<'a> {
    #[inline]
    const fn new(buf: &'a [u8]) -> Self {
        Self { buf, offset: 0 }
    }

    #[inline]
    fn read_bytes<const N: usize>(&mut self) -> Result<[u8; N], ProtoError> {
        let end = self.offset.saturating_add(N);
        if end > self.buf.len() {
            return Err(ProtoError::TruncatedFrame {
                expected: end,
                actual: self.buf.len(),
            });
        }
        let mut arr = [0u8; N];
        arr.copy_from_slice(&self.buf[self.offset..end]);
        self.offset = end;
        Ok(arr)
    }

    #[inline]
    fn read_u8(&mut self) -> Result<u8, ProtoError> {
        Ok(self.read_bytes::<1>()?[0])
    }

    #[inline]
    fn read_u16(&mut self) -> Result<u16, ProtoError> {
        Ok(u16::from_le_bytes(self.read_bytes::<2>()?))
    }

    #[inline]
    fn read_i16(&mut self) -> Result<i16, ProtoError> {
        Ok(i16::from_le_bytes(self.read_bytes::<2>()?))
    }

    #[inline]
    fn read_u32(&mut self) -> Result<u32, ProtoError> {
        Ok(u32::from_le_bytes(self.read_bytes::<4>()?))
    }

    #[inline]
    fn read_i32(&mut self) -> Result<i32, ProtoError> {
        Ok(i32::from_le_bytes(self.read_bytes::<4>()?))
    }

    #[inline]
    fn read_u64(&mut self) -> Result<u64, ProtoError> {
        Ok(u64::from_le_bytes(self.read_bytes::<8>()?))
    }

    #[inline]
    fn read_f32(&mut self) -> Result<f32, ProtoError> {
        let v = f32::from_le_bytes(self.read_bytes::<4>()?);
        if !v.is_finite() {
            return Err(ProtoError::NonFiniteFloat);
        }
        Ok(v)
    }

    #[inline]
    fn read_vec3_cm_i32(&mut self) -> Result<[f32; 3], ProtoError> {
        let x = self.read_i32()?;
        let y = self.read_i32()?;
        let z = self.read_i32()?;
        Ok(dequantize_vec3_cm_i32([x, y, z]))
    }

    #[inline]
    fn remaining_slice(&self) -> &'a [u8] {
        &self.buf[self.offset..]
    }

    #[inline]
    fn ensure_empty(&self) -> Result<(), ProtoError> {
        if self.offset != self.buf.len() {
            return Err(ProtoError::TrailingBytes {
                expected: self.offset,
                actual: self.buf.len(),
            });
        }
        Ok(())
    }
}

/// Zero-copy frame extractor: validates magic/version, payload size cap, and bounds,
/// returning `(header, payload_slice, remaining_stream_bytes)`.
#[inline]
pub fn extract_frame<'a>(buf: &'a [u8]) -> Result<(FrameHeader, &'a [u8], &'a [u8]), ProtoError> {
    if buf.len() < FRAME_HEADER_LEN {
        return Err(ProtoError::TruncatedFrame {
            expected: FRAME_HEADER_LEN,
            actual: buf.len(),
        });
    }
    let version = buf[0];
    if version != PROTOCOL_MAGIC_VERSION {
        return Err(ProtoError::InvalidVersion {
            expected: PROTOCOL_MAGIC_VERSION,
            actual: version,
        });
    }
    let opcode = buf[1];
    let payload_len = u16::from_le_bytes([buf[2], buf[3]]);
    let payload_usize = payload_len as usize;
    if payload_usize > MAX_PAYLOAD_BYTES {
        return Err(ProtoError::PayloadTooLarge {
            size: payload_usize,
            max: MAX_PAYLOAD_BYTES,
        });
    }
    let total_len = FRAME_HEADER_LEN + payload_usize;
    if buf.len() < total_len {
        return Err(ProtoError::TruncatedFrame {
            expected: total_len,
            actual: buf.len(),
        });
    }
    let header = FrameHeader {
        version,
        opcode,
        payload_len,
    };
    Ok((header, &buf[FRAME_HEADER_LEN..total_len], &buf[total_len..]))
}

/// Decode a single complete frame buffer, ensuring it does not exceed `MAX_FRAME_BYTES`
/// and has no trailing unconsumed bytes.
#[inline]
fn extract_single_frame<'a>(frame: &'a [u8]) -> Result<(FrameHeader, &'a [u8]), ProtoError> {
    if frame.len() > MAX_FRAME_BYTES {
        return Err(ProtoError::PayloadTooLarge {
            size: frame.len().saturating_sub(FRAME_HEADER_LEN),
            max: MAX_PAYLOAD_BYTES,
        });
    }
    let (header, payload, rest) = extract_frame(frame)?;
    if !rest.is_empty() {
        return Err(ProtoError::TrailingBytes {
            expected: FRAME_HEADER_LEN + header.payload_len as usize,
            actual: frame.len(),
        });
    }
    Ok((header, payload))
}

/// Write `[u8 magic_version][u8 opcode][u16 payload_len][payload...]` using a closure
/// that appends the payload directly into `out`, validating `MAX_PAYLOAD_BYTES`.
fn encode_framed_into<F>(out: &mut Vec<u8>, opcode: u8, write_payload: F) -> Result<(), ProtoError>
where
    F: FnOnce(&mut Vec<u8>) -> Result<(), ProtoError>,
{
    let header_pos = out.len();
    out.extend_from_slice(&[PROTOCOL_MAGIC_VERSION, opcode, 0, 0]);
    let payload_start = out.len();
    if let Err(err) = write_payload(out) {
        out.truncate(header_pos);
        return Err(err);
    }
    let payload_len = out.len() - payload_start;
    if payload_len > MAX_PAYLOAD_BYTES {
        out.truncate(header_pos);
        return Err(ProtoError::PayloadTooLarge {
            size: payload_len,
            max: MAX_PAYLOAD_BYTES,
        });
    }
    let len_bytes = (payload_len as u16).to_le_bytes();
    out[header_pos + 2] = len_bytes[0];
    out[header_pos + 3] = len_bytes[1];
    Ok(())
}

#[inline]
fn push_vec3_cm_i32(out: &mut Vec<u8>, pos: [f32; 3]) -> Result<(), ProtoError> {
    let [x, y, z] = quantize_vec3_cm_i32(pos)?;
    out.extend_from_slice(&x.to_le_bytes());
    out.extend_from_slice(&y.to_le_bytes());
    out.extend_from_slice(&z.to_le_bytes());
    Ok(())
}

#[inline]
fn decode_entity_delta_slice(
    rec: &[u8],
    anchor_pos: [f32; 3],
) -> Result<CompactEntityDelta, ProtoError> {
    let mut r = SliceReader::new(rec);
    let entity_id = r.read_u64()?;
    let dx_cm = r.read_i16()?;
    let dy_cm = r.read_i16()?;
    let dz_cm = r.read_i16()?;
    let yaw_q = r.read_u16()?;
    let packed_bytes = r.read_bytes::<2>()?;
    let zone_id = r.read_u16()?;
    let state = PackedEntityState::unpack(packed_bytes)?;

    Ok(CompactEntityDelta {
        entity_id,
        position: [
            anchor_pos[0] + dequantize_delta_cm_i16(dx_cm),
            anchor_pos[1] + dequantize_delta_cm_i16(dy_cm),
            anchor_pos[2] + dequantize_delta_cm_i16(dz_cm),
        ],
        yaw: dequantize_yaw_u16(yaw_q),
        state,
        zone_id,
    })
}

/// Zero-copy parse of a `WorldDeltaBatch` frame into a borrowing `WorldDeltaBatchView`.
pub fn decode_world_delta_view<'a>(frame: &'a [u8]) -> Result<WorldDeltaBatchView<'a>, ProtoError> {
    let (header, payload) = extract_single_frame(frame)?;
    if header.opcode != server_opcode::WORLD_DELTA_BATCH {
        return Err(ProtoError::InvalidOpcode(header.opcode));
    }
    parse_world_delta_view_payload(payload)
}

fn parse_world_delta_view_payload<'a>(
    payload: &'a [u8],
) -> Result<WorldDeltaBatchView<'a>, ProtoError> {
    if payload.len() < WORLD_DELTA_HEADER_BYTES {
        return Err(ProtoError::TruncatedFrame {
            expected: WORLD_DELTA_HEADER_BYTES,
            actual: payload.len(),
        });
    }
    let mut r = SliceReader::new(payload);
    let tick = r.read_u64()?;
    let world_hour = dequantize_world_hour_u16(r.read_u16()?);
    let zone_id = r.read_u16()?;
    let anchor_cm = [r.read_i32()?, r.read_i32()?, r.read_i32()?];
    let entity_count = r.read_u16()? as usize;

    let records_slice = r.remaining_slice();
    let declared_bytes = entity_count.saturating_mul(ENTITY_DELTA_RECORD_BYTES);
    if declared_bytes != records_slice.len() {
        return Err(ProtoError::EntityCountMismatch {
            declared: entity_count,
            declared_bytes,
            actual_bytes: records_slice.len(),
        });
    }

    Ok(WorldDeltaBatchView {
        tick,
        world_hour,
        zone_id,
        anchor_cm,
        entity_count,
        records_slice,
    })
}

impl BinaryClientPacket {
    /// Wire opcode for this client packet variant.
    #[inline]
    pub const fn opcode(&self) -> u8 {
        match self {
            Self::MoveInput { .. } => client_opcode::MOVE_INPUT,
            Self::Jump { .. } => client_opcode::JUMP,
            Self::CastSkill { .. } => client_opcode::CAST_SKILL,
            Self::Ping { .. } => client_opcode::PING,
        }
    }

    /// Encode this packet as a complete framed byte buffer.
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let mut out = Vec::with_capacity(32);
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// Append this packet's framed bytes into `out`.
    pub fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), ProtoError> {
        encode_framed_into(out, self.opcode(), |buf| match self {
            Self::MoveInput {
                seq,
                timestamp_ms,
                position,
                yaw,
                is_sprinting,
            } => {
                buf.extend_from_slice(&seq.to_le_bytes());
                buf.extend_from_slice(&timestamp_ms.to_le_bytes());
                push_vec3_cm_i32(buf, *position)?;
                buf.extend_from_slice(&quantize_yaw_u16(*yaw)?.to_le_bytes());
                buf.push(u8::from(*is_sprinting));
                Ok(())
            }
            Self::Jump {
                seq,
                timestamp_ms,
                position,
                yaw,
            } => {
                buf.extend_from_slice(&seq.to_le_bytes());
                buf.extend_from_slice(&timestamp_ms.to_le_bytes());
                push_vec3_cm_i32(buf, *position)?;
                buf.extend_from_slice(&quantize_yaw_u16(*yaw)?.to_le_bytes());
                Ok(())
            }
            Self::CastSkill {
                skill,
                target_entity,
                aim_yaw,
            } => {
                buf.push(*skill as u8);
                match target_entity {
                    Some(id) => {
                        buf.push(1);
                        buf.extend_from_slice(&id.to_le_bytes());
                    }
                    None => {
                        buf.push(0);
                        buf.extend_from_slice(&0u64.to_le_bytes());
                    }
                }
                buf.extend_from_slice(&quantize_yaw_u16(*aim_yaw)?.to_le_bytes());
                Ok(())
            }
            Self::Ping {
                client_time_ms,
                nonce,
            } => {
                buf.extend_from_slice(&client_time_ms.to_le_bytes());
                buf.extend_from_slice(&nonce.to_le_bytes());
                Ok(())
            }
        })
    }

    /// Decode a complete client frame directly from a borrowed byte slice.
    pub fn decode(frame: &[u8]) -> Result<Self, ProtoError> {
        let (header, payload) = extract_single_frame(frame)?;
        let mut r = SliceReader::new(payload);
        let pkt = match header.opcode {
            client_opcode::MOVE_INPUT => {
                let seq = r.read_u32()?;
                let timestamp_ms = r.read_u64()?;
                let position = r.read_vec3_cm_i32()?;
                let yaw = dequantize_yaw_u16(r.read_u16()?);
                let flags = r.read_u8()?;
                Self::MoveInput {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                    is_sprinting: (flags & 1) != 0,
                }
            }
            client_opcode::JUMP => {
                let seq = r.read_u32()?;
                let timestamp_ms = r.read_u64()?;
                let position = r.read_vec3_cm_i32()?;
                let yaw = dequantize_yaw_u16(r.read_u16()?);
                Self::Jump {
                    seq,
                    timestamp_ms,
                    position,
                    yaw,
                }
            }
            client_opcode::CAST_SKILL => {
                let skill = StarterSkill::try_from(r.read_u8()?)?;
                let has_target = r.read_u8()?;
                let raw_target = r.read_u64()?;
                let target_entity = if has_target != 0 {
                    Some(raw_target)
                } else {
                    None
                };
                let aim_yaw = dequantize_yaw_u16(r.read_u16()?);
                Self::CastSkill {
                    skill,
                    target_entity,
                    aim_yaw,
                }
            }
            client_opcode::PING => {
                let client_time_ms = r.read_u64()?;
                let nonce = r.read_u32()?;
                Self::Ping {
                    client_time_ms,
                    nonce,
                }
            }
            other => return Err(ProtoError::InvalidOpcode(other)),
        };
        r.ensure_empty()?;
        Ok(pkt)
    }
}

impl BinaryServerPacket {
    /// Wire opcode for this server packet variant.
    #[inline]
    pub const fn opcode(&self) -> u8 {
        match self {
            Self::WorldDeltaBatch { .. } => server_opcode::WORLD_DELTA_BATCH,
            Self::CombatHit { .. } => server_opcode::COMBAT_HIT,
            Self::ZoneHandoff { .. } => server_opcode::ZONE_HANDOFF,
            Self::Pong { .. } => server_opcode::PONG,
        }
    }

    /// Encode this packet as a complete framed byte buffer.
    pub fn encode(&self) -> Result<Vec<u8>, ProtoError> {
        let cap = match self {
            Self::WorldDeltaBatch { entities, .. } => {
                FRAME_HEADER_LEN
                    + WORLD_DELTA_HEADER_BYTES
                    + entities.len().saturating_mul(ENTITY_DELTA_RECORD_BYTES)
            }
            _ => 64,
        };
        let mut out = Vec::with_capacity(cap.min(MAX_FRAME_BYTES));
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// Append this packet's framed bytes into `out`.
    pub fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), ProtoError> {
        encode_framed_into(out, self.opcode(), |buf| match self {
            Self::WorldDeltaBatch {
                tick,
                world_hour,
                zone_id,
                anchor_pos,
                entities,
            } => {
                let payload_needed = WORLD_DELTA_HEADER_BYTES
                    .saturating_add(entities.len().saturating_mul(ENTITY_DELTA_RECORD_BYTES));
                if payload_needed > MAX_PAYLOAD_BYTES || entities.len() > u16::MAX as usize {
                    return Err(ProtoError::PayloadTooLarge {
                        size: payload_needed,
                        max: MAX_PAYLOAD_BYTES,
                    });
                }

                let anchor_cm = quantize_vec3_cm_i32(*anchor_pos)?;
                let anchor_q = dequantize_vec3_cm_i32(anchor_cm);

                buf.extend_from_slice(&tick.to_le_bytes());
                buf.extend_from_slice(&quantize_world_hour_u16(*world_hour)?.to_le_bytes());
                buf.extend_from_slice(&zone_id.to_le_bytes());
                for c in anchor_cm {
                    buf.extend_from_slice(&c.to_le_bytes());
                }
                buf.extend_from_slice(&(entities.len() as u16).to_le_bytes());

                for ent in entities {
                    // Delta against quantized anchor prevents double quantization error.
                    let dx = quantize_delta_cm_i16("x", ent.position[0] - anchor_q[0])?;
                    let dy = quantize_delta_cm_i16("y", ent.position[1] - anchor_q[1])?;
                    let dz = quantize_delta_cm_i16("z", ent.position[2] - anchor_q[2])?;
                    let yaw_q = quantize_yaw_u16(ent.yaw)?;
                    let packed = ent.state.pack();

                    buf.extend_from_slice(&ent.entity_id.to_le_bytes());
                    buf.extend_from_slice(&dx.to_le_bytes());
                    buf.extend_from_slice(&dy.to_le_bytes());
                    buf.extend_from_slice(&dz.to_le_bytes());
                    buf.extend_from_slice(&yaw_q.to_le_bytes());
                    buf.extend_from_slice(&packed);
                    buf.extend_from_slice(&ent.zone_id.to_le_bytes());
                }
                Ok(())
            }
            Self::CombatHit {
                attacker_id,
                target_id,
                skill,
                damage,
                target_hp_byte,
                lethal_kill,
                attacker_pvp,
            } => {
                if !damage.is_finite() {
                    return Err(ProtoError::NonFiniteFloat);
                }
                let mut flags = (*skill as u8) & 0x01;
                if *lethal_kill {
                    flags |= 1 << 1;
                }
                flags |= ((*attacker_pvp as u8) & 0b11) << 2;

                buf.extend_from_slice(&attacker_id.to_le_bytes());
                buf.extend_from_slice(&target_id.to_le_bytes());
                buf.extend_from_slice(&damage.to_le_bytes());
                buf.push(flags);
                buf.push(*target_hp_byte);
                Ok(())
            }
            Self::ZoneHandoff {
                entity_id,
                from_zone,
                to_zone,
                spawn_pos,
                handoff_token,
            } => {
                buf.extend_from_slice(&entity_id.to_le_bytes());
                buf.extend_from_slice(&from_zone.to_le_bytes());
                buf.extend_from_slice(&to_zone.to_le_bytes());
                push_vec3_cm_i32(buf, *spawn_pos)?;
                buf.extend_from_slice(&handoff_token.to_le_bytes());
                Ok(())
            }
            Self::Pong {
                client_time_ms,
                server_time_ms,
                nonce,
            } => {
                buf.extend_from_slice(&client_time_ms.to_le_bytes());
                buf.extend_from_slice(&server_time_ms.to_le_bytes());
                buf.extend_from_slice(&nonce.to_le_bytes());
                Ok(())
            }
        })
    }

    /// Decode a complete server frame directly from a borrowed byte slice.
    pub fn decode(frame: &[u8]) -> Result<Self, ProtoError> {
        let (header, payload) = extract_single_frame(frame)?;
        match header.opcode {
            server_opcode::WORLD_DELTA_BATCH => {
                let view = parse_world_delta_view_payload(payload)?;
                let mut entities = Vec::with_capacity(view.entity_count);
                for item in view.records() {
                    entities.push(item?);
                }
                Ok(Self::WorldDeltaBatch {
                    tick: view.tick,
                    world_hour: view.world_hour,
                    zone_id: view.zone_id,
                    anchor_pos: view.anchor_pos(),
                    entities,
                })
            }
            server_opcode::COMBAT_HIT => {
                let mut r = SliceReader::new(payload);
                let attacker_id = r.read_u64()?;
                let target_id = r.read_u64()?;
                let damage = r.read_f32()?;
                let flags = r.read_u8()?;
                let target_hp_byte = r.read_u8()?;
                r.ensure_empty()?;

                let skill = StarterSkill::try_from(flags & 0x01)?;
                let lethal_kill = (flags & (1 << 1)) != 0;
                let attacker_pvp = PvpFlagState::try_from((flags >> 2) & 0b11)?;
                Ok(Self::CombatHit {
                    attacker_id,
                    target_id,
                    skill,
                    damage,
                    target_hp_byte,
                    lethal_kill,
                    attacker_pvp,
                })
            }
            server_opcode::ZONE_HANDOFF => {
                let mut r = SliceReader::new(payload);
                let entity_id = r.read_u64()?;
                let from_zone = r.read_u16()?;
                let to_zone = r.read_u16()?;
                let spawn_pos = r.read_vec3_cm_i32()?;
                let handoff_token = r.read_u64()?;
                r.ensure_empty()?;
                Ok(Self::ZoneHandoff {
                    entity_id,
                    from_zone,
                    to_zone,
                    spawn_pos,
                    handoff_token,
                })
            }
            server_opcode::PONG => {
                let mut r = SliceReader::new(payload);
                let client_time_ms = r.read_u64()?;
                let server_time_ms = r.read_u64()?;
                let nonce = r.read_u32()?;
                r.ensure_empty()?;
                Ok(Self::Pong {
                    client_time_ms,
                    server_time_ms,
                    nonce,
                })
            }
            other => Err(ProtoError::InvalidOpcode(other)),
        }
    }
}
