// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"

/**
 * Wire constants matching Rust `engine/crates/net_proto/src/codec.rs` 100% bit-for-bit.
 *
 * Frame layout (all multi-byte integers are little-endian):
 *   [u8 magic_version (0xA1)][u8 opcode][u16 payload_len][payload...]
 */
namespace ForgeBinaryProto
{
	inline constexpr uint8 FRAME_MAGIC = 0xA0u;
	inline constexpr uint8 PROTOCOL_VERSION = 0x01u;
	inline constexpr uint8 PROTOCOL_MAGIC_VERSION = 0xA1u;

	static_assert(
		(FRAME_MAGIC | PROTOCOL_VERSION) == PROTOCOL_MAGIC_VERSION,
		"PROTOCOL_MAGIC_VERSION must equal FRAME_MAGIC | PROTOCOL_VERSION (0xA1)");

	inline constexpr int32 FRAME_HEADER_LEN = 4;
	inline constexpr int32 MAX_FRAME_BYTES = 64 * 1024;
	inline constexpr int32 MAX_PAYLOAD_BYTES = MAX_FRAME_BYTES - FRAME_HEADER_LEN;

	inline constexpr int32 WORLD_DELTA_HEADER_BYTES = 26;
	inline constexpr int32 ENTITY_DELTA_RECORD_BYTES = 20;
	inline constexpr int32 COMBAT_HIT_PAYLOAD_BYTES = 22;
	inline constexpr int32 ZONE_HANDOFF_PAYLOAD_BYTES = 32;
	inline constexpr int32 PONG_PAYLOAD_BYTES = 20;

	inline constexpr float CM_PER_METER = 100.0f;
	inline constexpr float METERS_PER_CM = 0.01f;
	inline constexpr float MAX_DELTA_METERS = 327.67f;
	inline constexpr float TAU_RADIANS = 6.28318530717958647692528676655900577f;

	/** Client-to-server wire opcodes (`0x01..=0x04`). */
	namespace ClientOpcode
	{
		inline constexpr uint8 MOVE_INPUT = 0x01u;
		inline constexpr uint8 JUMP = 0x02u;
		inline constexpr uint8 CAST_SKILL = 0x03u;
		inline constexpr uint8 PING = 0x04u;
	}

	/** Server-to-client wire opcodes (`0x81..=0x84`). */
	namespace ServerOpcode
	{
		inline constexpr uint8 WORLD_DELTA_BATCH = 0x81u;
		inline constexpr uint8 COMBAT_HIT = 0x82u;
		inline constexpr uint8 ZONE_HANDOFF = 0x83u;
		inline constexpr uint8 PONG = 0x84u;
	}
}

/** Matches Rust `net_proto::codec::PvpFlagState`. */
enum class EForgeBinaryPvpFlag : uint8
{
	Neutral = 0,
	Flagged = 1,
	Chaotic = 2
};

/** Matches Rust `net_proto::codec::ProfessionUniform`. */
enum class EForgeBinaryUniform : uint8
{
	CombatArmor = 0,
	MinersOutfit = 1,
	LumberjackGear = 2,
	SkinnersGear = 3,
	BlacksmithApron = 4,
	WeaversRobes = 5
};

/** Matches Rust `net_proto::codec::StarterSkill`. */
enum class EForgeBinaryStarterSkill : uint8
{
	FighterStrike = 0,
	MageBolt = 1
};

/** Matches Rust `net_proto::codec::PackedEntityState` (2 wire bytes). */
struct FORGEBRIDGE_API FForgePackedEntityState
{
	EForgeBinaryPvpFlag PvpFlag = EForgeBinaryPvpFlag::Neutral;
	EForgeBinaryUniform Uniform = EForgeBinaryUniform::CombatArmor;
	bool bIsJumping = false;
	uint8 HpByte = 255u;
};

/** Matches Rust `net_proto::codec::CompactEntityDelta` (20-byte wire record). */
struct FORGEBRIDGE_API FForgeBinaryEntityDelta
{
	uint64 EntityId = 0;
	/** Raw Rust Y-up coordinates in meters. */
	FVector PositionMeters = FVector::ZeroVector;
	/** Converted Unreal Z-up coordinates in centimeters. */
	FVector UnrealLocation = FVector::ZeroVector;
	float Yaw = 0.0f;
	FForgePackedEntityState State;
	uint16 ZoneId = 0;
};

/** Decoded `WorldDeltaBatch` (`0x81`) server frame. */
struct FORGEBRIDGE_API FForgeBinaryWorldDeltaBatch
{
	uint64 Tick = 0;
	float WorldHour = 12.0f;
	uint16 ZoneId = 0;
	FVector AnchorPosMeters = FVector::ZeroVector;
	FVector AnchorUnrealLocation = FVector::ZeroVector;
	TArray<FForgeBinaryEntityDelta> Entities;
};

/** Decoded `CombatHit` (`0x82`) server frame. */
struct FORGEBRIDGE_API FForgeBinaryCombatHit
{
	uint64 AttackerId = 0;
	uint64 TargetId = 0;
	EForgeBinaryStarterSkill Skill = EForgeBinaryStarterSkill::FighterStrike;
	float Damage = 0.0f;
	uint8 TargetHpByte = 0u;
	bool bLethalKill = false;
	EForgeBinaryPvpFlag AttackerPvp = EForgeBinaryPvpFlag::Neutral;
};

/** Decoded `ZoneHandoff` (`0x83`) server frame. */
struct FORGEBRIDGE_API FForgeBinaryZoneHandoff
{
	uint64 EntityId = 0;
	uint16 FromZone = 0;
	uint16 ToZone = 0;
	FVector SpawnPosMeters = FVector::ZeroVector;
	FVector SpawnUnrealLocation = FVector::ZeroVector;
	uint64 HandoffToken = 0;
};

/** Decoded `Pong` (`0x84`) server frame. */
struct FORGEBRIDGE_API FForgeBinaryPong
{
	uint64 ClientTimeMs = 0;
	uint64 ServerTimeMs = 0;
	uint32 Nonce = 0;
};

/** Discriminant for `FForgeDecodedBinaryServerPacket`. */
enum class EForgeBinaryServerPacketType : uint8
{
	None = 0,
	WorldDeltaBatch,
	CombatHit,
	ZoneHandoff,
	Pong
};

/** Result of decoding a single framed server packet from an inbound TCP stream buffer. */
struct FORGEBRIDGE_API FForgeDecodedBinaryServerPacket
{
	EForgeBinaryServerPacketType Type = EForgeBinaryServerPacketType::None;
	FForgeBinaryWorldDeltaBatch WorldDelta;
	FForgeBinaryCombatHit CombatHit;
	FForgeBinaryZoneHandoff ZoneHandoff;
	FForgeBinaryPong Pong;

	void Reset()
	{
		Type = EForgeBinaryServerPacketType::None;
		WorldDelta = FForgeBinaryWorldDeltaBatch();
		CombatHit = FForgeBinaryCombatHit();
		ZoneHandoff = FForgeBinaryZoneHandoff();
		Pong = FForgeBinaryPong();
	}
};

/** Stream frame decode status returned by `FForgeBinaryCodec::TryDecodeNextServerFrame`. */
enum class EForgeBinaryDecodeStatus : uint8
{
	/** Fewer bytes than required for a complete frame; InboundBuffer is untouched. */
	Incomplete = 0,
	/** One complete frame was decoded and its exact bytes were consumed from InboundBuffer. */
	Complete = 1,
	/** Malformed magic/version, oversized frame (>64 KB), invalid opcode, or corrupt payload. */
	ProtocolError = 2
};

/**
 * Pure C++20 bit-exact encoder/decoder for the Veldris CompactBinary MMO wire protocol.
 * Parity verified byte-for-byte against `engine/crates/net_proto/src/codec.rs`.
 */
class FORGEBRIDGE_API FForgeBinaryCodec
{
public:
	// ---- Coordinate Conversions (Rust Y-up meters <-> Unreal Z-up cm) ----

	static FVector RustMetersToUnrealCm(const FVector& RustPosMeters);
	static FVector UnrealCmToRustMeters(const FVector& UnrealCm);

	// ---- Quantization & Bit-Packing (Bit-Exact with Rust net_proto::codec) ----

	static bool QuantizeCmI32(float Meters, int32& OutCm);
	static float DequantizeCmI32(int32 Cm);

	static bool QuantizeDeltaCmI16(float DeltaMeters, int16& OutCm);
	static float DequantizeDeltaCmI16(int16 Cm);

	static bool QuantizeYawU16(float YawRadians, uint16& OutQuantized);
	static float DequantizeYawU16(uint16 QuantizedYaw);

	static bool QuantizeWorldHourU16(float WorldHour, uint16& OutQuantized);
	static float DequantizeWorldHourU16(uint16 QuantizedHour);

	static uint8 HpByteFromFraction(float Fraction);
	static float HpFractionFromByte(uint8 HpByte);

	static void PackEntityState(const FForgePackedEntityState& State, uint8& OutByte0, uint8& OutByte1);
	static bool UnpackEntityState(uint8 Byte0, uint8 Byte1, FForgePackedEntityState& OutState);

	// ---- Client-to-Server Binary Frame Encoders (Appends Complete LE Frame to OutFrame) ----

	/** Encodes `MoveInput` (opcode `0x01`, 31 total bytes) in Rust Y-up meters. */
	static bool EncodeMoveInput(
		uint32 Seq,
		uint64 TimestampMs,
		const FVector& RustPositionMeters,
		float YawRadians,
		bool bIsSprinting,
		TArray<uint8>& OutFrame);

	/** Encodes `Jump` (opcode `0x02`, 30 total bytes) in Rust Y-up meters. */
	static bool EncodeJump(
		uint32 Seq,
		uint64 TimestampMs,
		const FVector& RustPositionMeters,
		float YawRadians,
		TArray<uint8>& OutFrame);

	/** Encodes `CastSkill` (opcode `0x03`, 16 total bytes). */
	static bool EncodeCastSkill(
		EForgeBinaryStarterSkill Skill,
		bool bHasTarget,
		uint64 TargetEntityId,
		float AimYawRadians,
		TArray<uint8>& OutFrame);

	/** Encodes `Ping` (opcode `0x04`, 16 total bytes). */
	static bool EncodePing(
		uint64 ClientTimeMs,
		uint32 Nonce,
		TArray<uint8>& OutFrame);

	// ---- Server-to-Client Stream Frame Decoder ----

	/**
	 * Attempts to decode one complete binary server frame from the head of `InboundBuffer`.
	 * - Returns `Incomplete` without modifying `InboundBuffer` when waiting on partial TCP reads.
	 * - Returns `Complete` after populating `OutPacket` and consuming the exact frame bytes.
	 * - Returns `ProtocolError` on invalid magic/version, >64 KB ceiling, unknown opcode, or corrupt payload.
	 */
	static EForgeBinaryDecodeStatus TryDecodeNextServerFrame(
		TArray<uint8>& InboundBuffer,
		FForgeDecodedBinaryServerPacket& OutPacket,
		FString* OutErrorReason = nullptr);
};
