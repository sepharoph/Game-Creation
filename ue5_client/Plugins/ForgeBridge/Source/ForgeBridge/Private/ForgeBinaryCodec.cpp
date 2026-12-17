// Copyright Veldris Open Forge. MIT License.

#include "ForgeBinaryCodec.h"

#include <bit>
#include <cmath>
#include <limits>

namespace
{
	FORCEINLINE void AppendU8(TArray<uint8>& Out, uint8 Value)
	{
		Out.Add(Value);
	}

	FORCEINLINE void AppendU16LE(TArray<uint8>& Out, uint16 Value)
	{
		Out.Add(static_cast<uint8>(Value & 0xFFu));
		Out.Add(static_cast<uint8>((Value >> 8) & 0xFFu));
	}

	FORCEINLINE void AppendU32LE(TArray<uint8>& Out, uint32 Value)
	{
		Out.Add(static_cast<uint8>(Value & 0xFFu));
		Out.Add(static_cast<uint8>((Value >> 8) & 0xFFu));
		Out.Add(static_cast<uint8>((Value >> 16) & 0xFFu));
		Out.Add(static_cast<uint8>((Value >> 24) & 0xFFu));
	}

	FORCEINLINE void AppendI32LE(TArray<uint8>& Out, int32 Value)
	{
		AppendU32LE(Out, static_cast<uint32>(Value));
	}

	FORCEINLINE void AppendU64LE(TArray<uint8>& Out, uint64 Value)
	{
		Out.Add(static_cast<uint8>(Value & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 8) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 16) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 24) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 32) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 40) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 48) & 0xFFull));
		Out.Add(static_cast<uint8>((Value >> 56) & 0xFFull));
	}

	FORCEINLINE uint16 ReadU16LEUnchecked(const uint8* Ptr)
	{
		return static_cast<uint16>(
			static_cast<uint16>(Ptr[0]) |
			(static_cast<uint16>(Ptr[1]) << 8));
	}

	/** Bounds-checked little-endian slice cursor mirroring Rust `SliceReader`. */
	class FBinarySliceReader
	{
	public:
		FBinarySliceReader(const uint8* InData, int32 InLength)
			: Data(InData)
			, Length(InLength)
			, Offset(0)
		{
		}

		bool ReadU8(uint8& OutValue)
		{
			if (Offset + 1 > Length)
			{
				return false;
			}
			OutValue = Data[Offset++];
			return true;
		}

		bool ReadU16(uint16& OutValue)
		{
			if (Offset + 2 > Length)
			{
				return false;
			}
			OutValue = ReadU16LEUnchecked(Data + Offset);
			Offset += 2;
			return true;
		}

		bool ReadI16(int16& OutValue)
		{
			uint16 Raw = 0;
			if (!ReadU16(Raw))
			{
				return false;
			}
			OutValue = static_cast<int16>(Raw);
			return true;
		}

		bool ReadU32(uint32& OutValue)
		{
			if (Offset + 4 > Length)
			{
				return false;
			}
			const uint8* P = Data + Offset;
			OutValue =
				static_cast<uint32>(P[0]) |
				(static_cast<uint32>(P[1]) << 8) |
				(static_cast<uint32>(P[2]) << 16) |
				(static_cast<uint32>(P[3]) << 24);
			Offset += 4;
			return true;
		}

		bool ReadI32(int32& OutValue)
		{
			uint32 Raw = 0;
			if (!ReadU32(Raw))
			{
				return false;
			}
			OutValue = static_cast<int32>(Raw);
			return true;
		}

		bool ReadU64(uint64& OutValue)
		{
			if (Offset + 8 > Length)
			{
				return false;
			}
			const uint8* P = Data + Offset;
			OutValue =
				static_cast<uint64>(P[0]) |
				(static_cast<uint64>(P[1]) << 8) |
				(static_cast<uint64>(P[2]) << 16) |
				(static_cast<uint64>(P[3]) << 24) |
				(static_cast<uint64>(P[4]) << 32) |
				(static_cast<uint64>(P[5]) << 40) |
				(static_cast<uint64>(P[6]) << 48) |
				(static_cast<uint64>(P[7]) << 56);
			Offset += 8;
			return true;
		}

		bool ReadFiniteF32(float& OutValue)
		{
			uint32 Bits = 0;
			if (!ReadU32(Bits))
			{
				return false;
			}
			const float Decoded = std::bit_cast<float>(Bits);
			if (!FMath::IsFinite(Decoded))
			{
				return false;
			}
			OutValue = Decoded;
			return true;
		}

		int32 Remaining() const
		{
			return Length - Offset;
		}

	private:
		const uint8* Data;
		int32 Length;
		int32 Offset;
	};

	void SetErrorReason(FString* OutErrorReason, const FString& Message)
	{
		if (OutErrorReason)
		{
			*OutErrorReason = Message;
		}
	}
}

// ---- Coordinate Conversions ----

FVector FForgeBinaryCodec::RustMetersToUnrealCm(const FVector& RustPosMeters)
{
	return FVector(
		RustPosMeters.X * static_cast<double>(ForgeBinaryProto::CM_PER_METER),
		RustPosMeters.Z * static_cast<double>(ForgeBinaryProto::CM_PER_METER),
		RustPosMeters.Y * static_cast<double>(ForgeBinaryProto::CM_PER_METER));
}

FVector FForgeBinaryCodec::UnrealCmToRustMeters(const FVector& UnrealCm)
{
	return FVector(
		UnrealCm.X * static_cast<double>(ForgeBinaryProto::METERS_PER_CM),
		UnrealCm.Z * static_cast<double>(ForgeBinaryProto::METERS_PER_CM),
		UnrealCm.Y * static_cast<double>(ForgeBinaryProto::METERS_PER_CM));
}

// ---- Quantization & Bit-Packing ----

bool FForgeBinaryCodec::QuantizeCmI32(float Meters, int32& OutCm)
{
	if (!FMath::IsFinite(Meters))
	{
		return false;
	}

	const double Cm = std::round(
		static_cast<double>(Meters) * static_cast<double>(ForgeBinaryProto::CM_PER_METER));
	if (Cm < static_cast<double>(std::numeric_limits<int32>::min()) ||
		Cm > static_cast<double>(std::numeric_limits<int32>::max()))
	{
		return false;
	}

	OutCm = static_cast<int32>(Cm);
	return true;
}

float FForgeBinaryCodec::DequantizeCmI32(int32 Cm)
{
	return static_cast<float>(Cm) * ForgeBinaryProto::METERS_PER_CM;
}

bool FForgeBinaryCodec::QuantizeDeltaCmI16(float DeltaMeters, int16& OutCm)
{
	if (!FMath::IsFinite(DeltaMeters))
	{
		return false;
	}

	const double Cm = std::round(
		static_cast<double>(DeltaMeters) * static_cast<double>(ForgeBinaryProto::CM_PER_METER));
	if (Cm < static_cast<double>(std::numeric_limits<int16>::min()) ||
		Cm > static_cast<double>(std::numeric_limits<int16>::max()))
	{
		return false;
	}

	OutCm = static_cast<int16>(Cm);
	return true;
}

float FForgeBinaryCodec::DequantizeDeltaCmI16(int16 Cm)
{
	return static_cast<float>(Cm) * ForgeBinaryProto::METERS_PER_CM;
}

bool FForgeBinaryCodec::QuantizeYawU16(float YawRadians, uint16& OutQuantized)
{
	if (!FMath::IsFinite(YawRadians))
	{
		return false;
	}

	// Matches Rust `yaw_rad.rem_euclid(TAU)` + `((normalized as f64 / TAU as f64) * 65536.0).round() as u32 & 0xFFFF`.
	const float Remainder = std::fmod(YawRadians, ForgeBinaryProto::TAU_RADIANS);
	const float Normalized = (Remainder < 0.0f) ? (Remainder + ForgeBinaryProto::TAU_RADIANS) : Remainder;
	const double ScaledDouble = std::round(
		(static_cast<double>(Normalized) / static_cast<double>(ForgeBinaryProto::TAU_RADIANS)) * 65536.0);
	const uint32 Scaled = static_cast<uint32>(ScaledDouble);
	OutQuantized = static_cast<uint16>(Scaled & 0xFFFFu);
	return true;
}

float FForgeBinaryCodec::DequantizeYawU16(uint16 QuantizedYaw)
{
	return (static_cast<float>(QuantizedYaw) / 65536.0f) * ForgeBinaryProto::TAU_RADIANS;
}

bool FForgeBinaryCodec::QuantizeWorldHourU16(float WorldHour, uint16& OutQuantized)
{
	if (!FMath::IsFinite(WorldHour))
	{
		return false;
	}

	const float Remainder = std::fmod(WorldHour, 24.0f);
	const float Normalized = (Remainder < 0.0f) ? (Remainder + 24.0f) : Remainder;
	const float Rounded = std::round((Normalized / 24.0f) * 65535.0f);
	OutQuantized = static_cast<uint16>(FMath::Clamp(Rounded, 0.0f, 65535.0f));
	return true;
}

float FForgeBinaryCodec::DequantizeWorldHourU16(uint16 QuantizedHour)
{
	return (static_cast<float>(QuantizedHour) / 65535.0f) * 24.0f;
}

uint8 FForgeBinaryCodec::HpByteFromFraction(float Fraction)
{
	if (!FMath::IsFinite(Fraction))
	{
		return 0u;
	}
	return static_cast<uint8>(std::round(FMath::Clamp(Fraction, 0.0f, 1.0f) * 255.0f));
}

float FForgeBinaryCodec::HpFractionFromByte(uint8 HpByte)
{
	return static_cast<float>(HpByte) / 255.0f;
}

void FForgeBinaryCodec::PackEntityState(const FForgePackedEntityState& State, uint8& OutByte0, uint8& OutByte1)
{
	uint8 Flags = static_cast<uint8>(State.PvpFlag) & 0x03u;
	Flags |= static_cast<uint8>((static_cast<uint8>(State.Uniform) & 0x07u) << 2);
	if (State.bIsJumping)
	{
		Flags |= static_cast<uint8>(1u << 5);
	}
	OutByte0 = Flags;
	OutByte1 = State.HpByte;
}

bool FForgeBinaryCodec::UnpackEntityState(uint8 Byte0, uint8 Byte1, FForgePackedEntityState& OutState)
{
	const uint8 RawPvp = Byte0 & 0x03u;
	if (RawPvp > 2u)
	{
		return false;
	}

	const uint8 RawUniform = static_cast<uint8>((Byte0 >> 2) & 0x07u);
	if (RawUniform > 5u)
	{
		return false;
	}

	OutState.PvpFlag = static_cast<EForgeBinaryPvpFlag>(RawPvp);
	OutState.Uniform = static_cast<EForgeBinaryUniform>(RawUniform);
	OutState.bIsJumping = (Byte0 & static_cast<uint8>(1u << 5)) != 0u;
	OutState.HpByte = Byte1;
	return true;
}

// ---- Client-to-Server Binary Frame Encoders ----

bool FForgeBinaryCodec::EncodeMoveInput(
	uint32 Seq,
	uint64 TimestampMs,
	const FVector& RustPositionMeters,
	float YawRadians,
	bool bIsSprinting,
	TArray<uint8>& OutFrame)
{
	int32 PosXCm = 0;
	int32 PosYCm = 0;
	int32 PosZCm = 0;
	uint16 YawQ = 0;

	if (!QuantizeCmI32(static_cast<float>(RustPositionMeters.X), PosXCm) ||
		!QuantizeCmI32(static_cast<float>(RustPositionMeters.Y), PosYCm) ||
		!QuantizeCmI32(static_cast<float>(RustPositionMeters.Z), PosZCm) ||
		!QuantizeYawU16(YawRadians, YawQ))
	{
		return false;
	}

	constexpr uint16 PayloadLen = 27u; // 4 (seq) + 8 (timestamp_ms) + 12 (pos_cm) + 2 (yaw_q) + 1 (flags)
	OutFrame.Reserve(OutFrame.Num() + ForgeBinaryProto::FRAME_HEADER_LEN + static_cast<int32>(PayloadLen));

	AppendU8(OutFrame, ForgeBinaryProto::PROTOCOL_MAGIC_VERSION);
	AppendU8(OutFrame, ForgeBinaryProto::ClientOpcode::MOVE_INPUT);
	AppendU16LE(OutFrame, PayloadLen);

	AppendU32LE(OutFrame, Seq);
	AppendU64LE(OutFrame, TimestampMs);
	AppendI32LE(OutFrame, PosXCm);
	AppendI32LE(OutFrame, PosYCm);
	AppendI32LE(OutFrame, PosZCm);
	AppendU16LE(OutFrame, YawQ);
	AppendU8(OutFrame, bIsSprinting ? 1u : 0u);
	return true;
}

bool FForgeBinaryCodec::EncodeJump(
	uint32 Seq,
	uint64 TimestampMs,
	const FVector& RustPositionMeters,
	float YawRadians,
	TArray<uint8>& OutFrame)
{
	int32 PosXCm = 0;
	int32 PosYCm = 0;
	int32 PosZCm = 0;
	uint16 YawQ = 0;

	if (!QuantizeCmI32(static_cast<float>(RustPositionMeters.X), PosXCm) ||
		!QuantizeCmI32(static_cast<float>(RustPositionMeters.Y), PosYCm) ||
		!QuantizeCmI32(static_cast<float>(RustPositionMeters.Z), PosZCm) ||
		!QuantizeYawU16(YawRadians, YawQ))
	{
		return false;
	}

	constexpr uint16 PayloadLen = 26u; // 4 (seq) + 8 (timestamp_ms) + 12 (pos_cm) + 2 (yaw_q)
	OutFrame.Reserve(OutFrame.Num() + ForgeBinaryProto::FRAME_HEADER_LEN + static_cast<int32>(PayloadLen));

	AppendU8(OutFrame, ForgeBinaryProto::PROTOCOL_MAGIC_VERSION);
	AppendU8(OutFrame, ForgeBinaryProto::ClientOpcode::JUMP);
	AppendU16LE(OutFrame, PayloadLen);

	AppendU32LE(OutFrame, Seq);
	AppendU64LE(OutFrame, TimestampMs);
	AppendI32LE(OutFrame, PosXCm);
	AppendI32LE(OutFrame, PosYCm);
	AppendI32LE(OutFrame, PosZCm);
	AppendU16LE(OutFrame, YawQ);
	return true;
}

bool FForgeBinaryCodec::EncodeCastSkill(
	EForgeBinaryStarterSkill Skill,
	bool bHasTarget,
	uint64 TargetEntityId,
	float AimYawRadians,
	TArray<uint8>& OutFrame)
{
	const uint8 RawSkill = static_cast<uint8>(Skill);
	if (RawSkill > 1u)
	{
		return false;
	}

	uint16 AimYawQ = 0;
	if (!QuantizeYawU16(AimYawRadians, AimYawQ))
	{
		return false;
	}

	constexpr uint16 PayloadLen = 12u; // 1 (skill) + 1 (has_target) + 8 (target_entity) + 2 (aim_yaw_q)
	OutFrame.Reserve(OutFrame.Num() + ForgeBinaryProto::FRAME_HEADER_LEN + static_cast<int32>(PayloadLen));

	AppendU8(OutFrame, ForgeBinaryProto::PROTOCOL_MAGIC_VERSION);
	AppendU8(OutFrame, ForgeBinaryProto::ClientOpcode::CAST_SKILL);
	AppendU16LE(OutFrame, PayloadLen);

	AppendU8(OutFrame, RawSkill);
	AppendU8(OutFrame, bHasTarget ? 1u : 0u);
	AppendU64LE(OutFrame, bHasTarget ? TargetEntityId : 0ull);
	AppendU16LE(OutFrame, AimYawQ);
	return true;
}

bool FForgeBinaryCodec::EncodePing(
	uint64 ClientTimeMs,
	uint32 Nonce,
	TArray<uint8>& OutFrame)
{
	constexpr uint16 PayloadLen = 12u; // 8 (client_time_ms) + 4 (nonce)
	OutFrame.Reserve(OutFrame.Num() + ForgeBinaryProto::FRAME_HEADER_LEN + static_cast<int32>(PayloadLen));

	AppendU8(OutFrame, ForgeBinaryProto::PROTOCOL_MAGIC_VERSION);
	AppendU8(OutFrame, ForgeBinaryProto::ClientOpcode::PING);
	AppendU16LE(OutFrame, PayloadLen);

	AppendU64LE(OutFrame, ClientTimeMs);
	AppendU32LE(OutFrame, Nonce);
	return true;
}

// ---- Server-to-Client Stream Frame Decoder ----

EForgeBinaryDecodeStatus FForgeBinaryCodec::TryDecodeNextServerFrame(
	TArray<uint8>& InboundBuffer,
	FForgeDecodedBinaryServerPacket& OutPacket,
	FString* OutErrorReason)
{
	OutPacket.Reset();

	const int32 BufferedBytes = InboundBuffer.Num();
	if (BufferedBytes < ForgeBinaryProto::FRAME_HEADER_LEN)
	{
		return EForgeBinaryDecodeStatus::Incomplete;
	}

	const uint8* RawBuf = InboundBuffer.GetData();
	const uint8 MagicVersion = RawBuf[0];
	if (MagicVersion != ForgeBinaryProto::PROTOCOL_MAGIC_VERSION)
	{
		SetErrorReason(
			OutErrorReason,
			FString::Printf(
				TEXT("Invalid protocol magic/version byte: expected 0x%02X, got 0x%02X"),
				static_cast<uint32>(ForgeBinaryProto::PROTOCOL_MAGIC_VERSION),
				static_cast<uint32>(MagicVersion)));
		return EForgeBinaryDecodeStatus::ProtocolError;
	}

	const uint8 Opcode = RawBuf[1];
	const uint16 PayloadLenU16 = ReadU16LEUnchecked(RawBuf + 2);
	const int32 PayloadLen = static_cast<int32>(PayloadLenU16);
	if (PayloadLen > ForgeBinaryProto::MAX_PAYLOAD_BYTES)
	{
		SetErrorReason(
			OutErrorReason,
			FString::Printf(
				TEXT("Frame payload too large: %d bytes exceeds max %d bytes"),
				PayloadLen,
				ForgeBinaryProto::MAX_PAYLOAD_BYTES));
		return EForgeBinaryDecodeStatus::ProtocolError;
	}

	const int32 TotalFrameLen = ForgeBinaryProto::FRAME_HEADER_LEN + PayloadLen;
	if (BufferedBytes < TotalFrameLen)
	{
		return EForgeBinaryDecodeStatus::Incomplete;
	}

	FBinarySliceReader Reader(RawBuf + ForgeBinaryProto::FRAME_HEADER_LEN, PayloadLen);

	switch (Opcode)
	{
	case ForgeBinaryProto::ServerOpcode::WORLD_DELTA_BATCH:
	{
		if (PayloadLen < ForgeBinaryProto::WORLD_DELTA_HEADER_BYTES)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("Truncated WorldDeltaBatch header: expected >= %d bytes, got %d"),
					ForgeBinaryProto::WORLD_DELTA_HEADER_BYTES,
					PayloadLen));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		uint64 Tick = 0;
		uint16 WorldHourQ = 0;
		uint16 ZoneId = 0;
		int32 AnchorXCm = 0;
		int32 AnchorYCm = 0;
		int32 AnchorZCm = 0;
		uint16 EntityCountU16 = 0;

		if (!Reader.ReadU64(Tick) ||
			!Reader.ReadU16(WorldHourQ) ||
			!Reader.ReadU16(ZoneId) ||
			!Reader.ReadI32(AnchorXCm) ||
			!Reader.ReadI32(AnchorYCm) ||
			!Reader.ReadI32(AnchorZCm) ||
			!Reader.ReadU16(EntityCountU16))
		{
			SetErrorReason(OutErrorReason, TEXT("Failed to read WorldDeltaBatch header"));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		const int32 EntityCount = static_cast<int32>(EntityCountU16);
		const int32 DeclaredRecordBytes = EntityCount * ForgeBinaryProto::ENTITY_DELTA_RECORD_BYTES;
		const int32 RemainingBytes = Reader.Remaining();
		if (DeclaredRecordBytes != RemainingBytes)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("WorldDeltaBatch entity count mismatch: declared %d records (%d B), payload has %d B"),
					EntityCount,
					DeclaredRecordBytes,
					RemainingBytes));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		const float AnchorX = DequantizeCmI32(AnchorXCm);
		const float AnchorY = DequantizeCmI32(AnchorYCm);
		const float AnchorZ = DequantizeCmI32(AnchorZCm);

		FForgeBinaryWorldDeltaBatch& Batch = OutPacket.WorldDelta;
		Batch.Tick = Tick;
		Batch.WorldHour = DequantizeWorldHourU16(WorldHourQ);
		Batch.ZoneId = ZoneId;
		Batch.AnchorPosMeters = FVector(
			static_cast<double>(AnchorX),
			static_cast<double>(AnchorY),
			static_cast<double>(AnchorZ));
		Batch.AnchorUnrealLocation = RustMetersToUnrealCm(Batch.AnchorPosMeters);
		Batch.Entities.Reset(EntityCount);

		for (int32 Idx = 0; Idx < EntityCount; ++Idx)
		{
			uint64 EntityId = 0;
			int16 DxCm = 0;
			int16 DyCm = 0;
			int16 DzCm = 0;
			uint16 YawQ = 0;
			uint8 Packed0 = 0;
			uint8 Packed1 = 0;
			uint16 EntityZoneId = 0;

			if (!Reader.ReadU64(EntityId) ||
				!Reader.ReadI16(DxCm) ||
				!Reader.ReadI16(DyCm) ||
				!Reader.ReadI16(DzCm) ||
				!Reader.ReadU16(YawQ) ||
				!Reader.ReadU8(Packed0) ||
				!Reader.ReadU8(Packed1) ||
				!Reader.ReadU16(EntityZoneId))
			{
				SetErrorReason(OutErrorReason, TEXT("Truncated CompactEntityDelta record"));
				return EForgeBinaryDecodeStatus::ProtocolError;
			}

			FForgePackedEntityState UnpackedState;
			if (!UnpackEntityState(Packed0, Packed1, UnpackedState))
			{
				SetErrorReason(
					OutErrorReason,
					FString::Printf(
						TEXT("Invalid PackedEntityState flags byte: 0x%02X"),
						static_cast<uint32>(Packed0)));
				return EForgeBinaryDecodeStatus::ProtocolError;
			}

			const float PosX = AnchorX + DequantizeDeltaCmI16(DxCm);
			const float PosY = AnchorY + DequantizeDeltaCmI16(DyCm);
			const float PosZ = AnchorZ + DequantizeDeltaCmI16(DzCm);

			FForgeBinaryEntityDelta Delta;
			Delta.EntityId = EntityId;
			Delta.PositionMeters = FVector(
				static_cast<double>(PosX),
				static_cast<double>(PosY),
				static_cast<double>(PosZ));
			Delta.UnrealLocation = RustMetersToUnrealCm(Delta.PositionMeters);
			Delta.Yaw = DequantizeYawU16(YawQ);
			Delta.State = UnpackedState;
			Delta.ZoneId = EntityZoneId;
			Batch.Entities.Add(Delta);
		}

		OutPacket.Type = EForgeBinaryServerPacketType::WorldDeltaBatch;
		break;
	}

	case ForgeBinaryProto::ServerOpcode::COMBAT_HIT:
	{
		if (PayloadLen != ForgeBinaryProto::COMBAT_HIT_PAYLOAD_BYTES)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("Invalid CombatHit payload length: expected %d bytes, got %d"),
					ForgeBinaryProto::COMBAT_HIT_PAYLOAD_BYTES,
					PayloadLen));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		uint64 AttackerId = 0;
		uint64 TargetId = 0;
		float Damage = 0.0f;
		uint8 Flags = 0;
		uint8 TargetHpByte = 0;

		if (!Reader.ReadU64(AttackerId) ||
			!Reader.ReadU64(TargetId) ||
			!Reader.ReadFiniteF32(Damage) ||
			!Reader.ReadU8(Flags) ||
			!Reader.ReadU8(TargetHpByte))
		{
			SetErrorReason(OutErrorReason, TEXT("Failed to decode CombatHit payload (or non-finite damage)"));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		const uint8 RawSkill = Flags & 0x01u;
		const bool bLethalKill = (Flags & static_cast<uint8>(1u << 1)) != 0u;
		const uint8 RawPvp = static_cast<uint8>((Flags >> 2) & 0x03u);
		if (RawPvp > 2u)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("Invalid CombatHit PvpFlagState discriminant: %u"),
					static_cast<uint32>(RawPvp)));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		FForgeBinaryCombatHit& Hit = OutPacket.CombatHit;
		Hit.AttackerId = AttackerId;
		Hit.TargetId = TargetId;
		Hit.Skill = static_cast<EForgeBinaryStarterSkill>(RawSkill);
		Hit.Damage = Damage;
		Hit.TargetHpByte = TargetHpByte;
		Hit.bLethalKill = bLethalKill;
		Hit.AttackerPvp = static_cast<EForgeBinaryPvpFlag>(RawPvp);

		OutPacket.Type = EForgeBinaryServerPacketType::CombatHit;
		break;
	}

	case ForgeBinaryProto::ServerOpcode::ZONE_HANDOFF:
	{
		if (PayloadLen != ForgeBinaryProto::ZONE_HANDOFF_PAYLOAD_BYTES)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("Invalid ZoneHandoff payload length: expected %d bytes, got %d"),
					ForgeBinaryProto::ZONE_HANDOFF_PAYLOAD_BYTES,
					PayloadLen));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		uint64 EntityId = 0;
		uint16 FromZone = 0;
		uint16 ToZone = 0;
		int32 SpawnXCm = 0;
		int32 SpawnYCm = 0;
		int32 SpawnZCm = 0;
		uint64 HandoffToken = 0;

		if (!Reader.ReadU64(EntityId) ||
			!Reader.ReadU16(FromZone) ||
			!Reader.ReadU16(ToZone) ||
			!Reader.ReadI32(SpawnXCm) ||
			!Reader.ReadI32(SpawnYCm) ||
			!Reader.ReadI32(SpawnZCm) ||
			!Reader.ReadU64(HandoffToken))
		{
			SetErrorReason(OutErrorReason, TEXT("Failed to decode ZoneHandoff payload"));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		FForgeBinaryZoneHandoff& Handoff = OutPacket.ZoneHandoff;
		Handoff.EntityId = EntityId;
		Handoff.FromZone = FromZone;
		Handoff.ToZone = ToZone;
		Handoff.SpawnPosMeters = FVector(
			static_cast<double>(DequantizeCmI32(SpawnXCm)),
			static_cast<double>(DequantizeCmI32(SpawnYCm)),
			static_cast<double>(DequantizeCmI32(SpawnZCm)));
		Handoff.SpawnUnrealLocation = RustMetersToUnrealCm(Handoff.SpawnPosMeters);
		Handoff.HandoffToken = HandoffToken;

		OutPacket.Type = EForgeBinaryServerPacketType::ZoneHandoff;
		break;
	}

	case ForgeBinaryProto::ServerOpcode::PONG:
	{
		if (PayloadLen != ForgeBinaryProto::PONG_PAYLOAD_BYTES)
		{
			SetErrorReason(
				OutErrorReason,
				FString::Printf(
					TEXT("Invalid Pong payload length: expected %d bytes, got %d"),
					ForgeBinaryProto::PONG_PAYLOAD_BYTES,
					PayloadLen));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		uint64 ClientTimeMs = 0;
		uint64 ServerTimeMs = 0;
		uint32 Nonce = 0;

		if (!Reader.ReadU64(ClientTimeMs) ||
			!Reader.ReadU64(ServerTimeMs) ||
			!Reader.ReadU32(Nonce))
		{
			SetErrorReason(OutErrorReason, TEXT("Failed to decode Pong payload"));
			return EForgeBinaryDecodeStatus::ProtocolError;
		}

		FForgeBinaryPong& Pong = OutPacket.Pong;
		Pong.ClientTimeMs = ClientTimeMs;
		Pong.ServerTimeMs = ServerTimeMs;
		Pong.Nonce = Nonce;

		OutPacket.Type = EForgeBinaryServerPacketType::Pong;
		break;
	}

	default:
		SetErrorReason(
			OutErrorReason,
			FString::Printf(
				TEXT("Unknown server binary opcode: 0x%02X"),
				static_cast<uint32>(Opcode)));
		return EForgeBinaryDecodeStatus::ProtocolError;
	}

	// Consume the exact decoded frame bytes from the head of the stream buffer.
	if (TotalFrameLen == BufferedBytes)
	{
		InboundBuffer.Reset();
	}
	else
	{
		InboundBuffer.RemoveAt(0, TotalFrameLen, EAllowShrinking::No);
	}

	return EForgeBinaryDecodeStatus::Complete;
}
