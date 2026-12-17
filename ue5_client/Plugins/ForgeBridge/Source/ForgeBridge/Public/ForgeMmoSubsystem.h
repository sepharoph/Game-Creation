// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "Tickable.h"
#include "ForgeMmoSubsystem.generated.h"

class FSocket;
class FJsonObject;
class FJsonValue;
struct FForgeDecodedBinaryServerPacket;

/** Wire serialization codec negotiated with the Rust `:8000` MMO Gateway. */
UENUM(BlueprintType)
enum class EForgeWireCodec : uint8
{
	CompactBinary UMETA(DisplayName = "Compact Binary (0xA1)"),
	JsonNdjson    UMETA(DisplayName = "JSON NDJSON")
};

/** Matches Rust `world_schema::BaseArchetype`. */
UENUM(BlueprintType)
enum class EForgeArchetype : uint8
{
	Fighter UMETA(DisplayName = "Fighter"),
	Mage    UMETA(DisplayName = "Mage")
};

/** Matches Rust `world_schema::StarterSkill`. */
UENUM(BlueprintType)
enum class EForgeStarterSkill : uint8
{
	FighterStrike UMETA(DisplayName = "Fighter Strike"),
	MageBolt      UMETA(DisplayName = "Mage Bolt")
};

/** Matches Rust `world_schema::ProfessionUniform`. */
UENUM(BlueprintType)
enum class EForgeProfessionUniform : uint8
{
	CombatArmor     UMETA(DisplayName = "Combat Armor"),
	MinersOutfit    UMETA(DisplayName = "Miner's Outfit"),
	LumberjackGear  UMETA(DisplayName = "Lumberjack Gear"),
	SkinnersGear    UMETA(DisplayName = "Skinner's Gear"),
	BlacksmithApron UMETA(DisplayName = "Blacksmith Apron"),
	WeaversRobes    UMETA(DisplayName = "Weaver's Robes")
};

/** Matches Rust `world_schema::PvpFlagState` variant kind. */
UENUM(BlueprintType)
enum class EForgePvpFlagKind : uint8
{
	Neutral UMETA(DisplayName = "Neutral (White)"),
	Flagged UMETA(DisplayName = "Flagged (Purple)"),
	Chaotic UMETA(DisplayName = "Chaotic PK (Red)")
};

/** Matches Rust `core_ecs::EntityId` (`{ "id": u64, "generation": u32 }`). */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeEntityId
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int64 Id = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 Generation = 0;

	bool IsValid() const
	{
		return Id > 0;
	}
};

/** Matches Rust `net_mmo::ZoneDescriptor`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeZoneDescriptor
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 Id = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FString Name;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	bool bIsSafeTown = true;
};

/** Matches Rust `world_schema::PvpFlagState` (Serde externally tagged enum). */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgePvpFlagState
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	EForgePvpFlagKind Kind = EForgePvpFlagKind::Neutral;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float RemainingSecs = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 Karma = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 PkCount = 0;
};

/** Matches Rust `net_mmo::ReplicatedPlayer`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeReplicatedPlayer
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgeEntityId Entity;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FString Name;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 ZoneId = 0;

	/** Raw Rust Vec3 position in meters (Y-up). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FVector PositionMeters = FVector::ZeroVector;

	/** Converted Unreal world location in centimeters (Z-up). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FVector UnrealLocation = FVector::ZeroVector;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float Yaw = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	EForgeProfessionUniform Uniform = EForgeProfessionUniform::CombatArmor;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgePvpFlagState PvpState;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float HpFraction = 1.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int32 OreMined = 0;
};

/** Matches Rust `net_mmo::ServerMessage::WorldDelta`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeWorldDelta
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	int64 Tick = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float WorldHour = 12.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgeZoneDescriptor Zone;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	bool bHasSafeScale = false;

	/** Converted Unreal scale (X, Z, Y from Rust Y-up Vec3) ready for `SetActorScale3D`. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FVector SafeScale = FVector::OneVector;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	TArray<FForgeReplicatedPlayer> NearbyPlayers;
};

/** Matches Rust `sim_kernel::CombatOutcome`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeCombatOutcome
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgeEntityId Attacker;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgeEntityId Target;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	EForgeStarterSkill Skill = EForgeStarterSkill::FighterStrike;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float Damage = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float TargetHpRemaining = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	bool bLethalKill = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	FForgePvpFlagState AttackerPvpState;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	float KillerDropChance = 0.0f;
};

DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeConnectionChanged, bool, bConnected, const FString&, StatusMessage);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeWelcome, const FForgeEntityId&, Entity, const FForgeZoneDescriptor&, Zone);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeZoneHandoff, const FForgeZoneDescriptor&, FromZone, const FForgeZoneDescriptor&, ToZone);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeWorldDelta, const FForgeWorldDelta&, Delta);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeCombatEvent, const FForgeCombatOutcome&, Outcome);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeActionNotice, bool, bOk, const FString&, Message);

/**
 * GameInstance subsystem managing a non-blocking TCP bridge (CompactBinary `0xA1` by default,
 * with full JSON NDJSON fallback) to the Rust authoritative Multi-Zone MMO server (`tcp://127.0.0.1:8000`).
 */
UCLASS(BlueprintType)
class FORGEBRIDGE_API UForgeMmoSubsystem : public UGameInstanceSubsystem, public FTickableGameObject
{
	GENERATED_BODY()

public:
	//~ Begin USubsystem Interface
	virtual void Initialize(FSubsystemCollectionBase& Collection) override;
	virtual void Deinitialize() override;
	//~ End USubsystem Interface

	//~ Begin FTickableGameObject Interface
	virtual void Tick(float DeltaTime) override;
	virtual TStatId GetStatId() const override;
	virtual bool IsTickable() const override;
	virtual ETickableTickType GetTickableTickType() const override;
	virtual UWorld* GetTickableGameObjectWorld() const override;
	//~ End FTickableGameObject Interface

	/** Open a non-blocking TCP connection to the Rust mmo_server (default 127.0.0.1:8000, CompactBinary). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO")
	bool ConnectToServer(FString Host = TEXT("127.0.0.1"), int32 Port = 8000);

	/** Open a non-blocking TCP connection to the Rust mmo_server using an explicit wire codec. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO")
	bool ConnectToServerWithCodec(
		FString Host = TEXT("127.0.0.1"),
		int32 Port = 8000,
		EForgeWireCodec Codec = EForgeWireCodec::CompactBinary);

	/** Close the active TCP connection and reset session state. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO")
	void Disconnect();

	/** True when the TCP socket is connected and ready for I/O. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	bool IsConnected() const { return bIsConnected; }

	/** True after receiving a JSON Welcome or initial binary server response (Pong/WorldDelta/ZoneHandoff). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	bool HasJoined() const { return LocalEntityId.IsValid() || bHasJoinedBinarySession; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	FForgeEntityId GetLocalEntityId() const { return LocalEntityId; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	FForgeZoneDescriptor GetCurrentZone() const { return CurrentZone; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	FForgeWorldDelta GetLatestWorldDelta() const { return LatestWorldDelta; }

	// ---- Wire Codec & Bandwidth Telemetry ----

	/** Returns the active wire serialization codec (`CompactBinary` or `JsonNdjson`). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Telemetry")
	EForgeWireCodec GetActiveWireCodec() const { return ActiveWireCodec; }

	/** Returns `"CompactBinary"` or `"JsonNdjson"` for HUD/telemetry display. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Telemetry")
	FString GetActiveWireCodecLabel() const;

	/** Total wire bytes received from the TCP socket during the current/last session. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Telemetry")
	int64 GetTotalBytesReceived() const { return TotalBytesReceived; }

	/** Total wire bytes transmitted on the TCP socket during the current/last session. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Telemetry")
	int64 GetTotalBytesSent() const { return TotalBytesSent; }

	// ---- Outbound ClientMessage Commands (CompactBinary & JSON NDJSON) ----

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendJoin(const FString& PlayerName, EForgeArchetype Archetype);

	/** Send raw Rust-space coordinates in meters (Y-up) and yaw in radians. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendMoveInput(const FVector& RustPositionMeters, float YawRadians);

	/** Send raw Rust-space coordinates with explicit sprint flag (used by CompactBinary movement anti-cheat). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendMoveInputWithSprint(const FVector& RustPositionMeters, float YawRadians, bool bIsSprinting);

	/** Convenience helper converting Unreal cm (Z-up) and degrees to Rust meters (Y-up) and radians. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendMoveInputFromUnreal(const FVector& UnrealLocationCm, float UnrealYawDegrees);

	/** Convenience helper converting Unreal cm (Z-up) and degrees to Rust meters (Y-up) and radians with explicit sprint flag. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendMoveInputFromUnrealWithSprint(const FVector& UnrealLocationCm, float UnrealYawDegrees, bool bIsSprinting);

	/** Send a binary Jump packet (`0x02`) in Rust meters (falls back to MoveInput in JsonNdjson mode). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendJump(const FVector& RustPositionMeters, float YawRadians);

	/** Convenience helper sending a Jump packet from Unreal cm (Z-up) and degrees. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendJumpFromUnreal(const FVector& UnrealLocationCm, float UnrealYawDegrees);

	/** Send a binary Ping packet (`0x04`) to measure RTT and confirm CompactBinary negotiation. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendPing();

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendEquipUniform(EForgeProfessionUniform Uniform);

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendAttemptMine();

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendCastStarterSkill(EForgeStarterSkill Skill, bool bHasExplicitTarget, FForgeEntityId TargetEntity);

	/** Convenience Blueprint wrapper that casts a starter skill with server auto-targeting (`target: null`). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendCastStarterSkillAutoTarget(EForgeStarterSkill Skill);

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendAdvanceClock(float Hours);

	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO|Messages")
	bool SendDepositSafe(int64 Gold);

	// ---- Coordinate Conversion Helpers ----

	/** Converts Rust meters (X east, Y up, Z north/south) to Unreal cm (X, Y, Z up). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Math")
	static FVector RustMetersToUnrealCm(const FVector& RustPosMeters);

	/** Converts Unreal cm (X, Y, Z up) to Rust meters (X, Y up, Z). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO|Math")
	static FVector UnrealCmToRustMeters(const FVector& UnrealCm);

	// ---- Blueprint Delegates ----

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeConnectionChanged OnConnectionChanged;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeWelcome OnWelcome;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeZoneHandoff OnZoneHandoff;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeWorldDelta OnWorldDelta;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeCombatEvent OnCombatEvent;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|MMO|Events")
	FOnForgeActionNotice OnActionNotice;

private:
	void CloseSocketInternal();
	bool EnqueueJsonObject(const TSharedRef<FJsonObject>& JsonObj);
	bool EnqueueBinaryFrame(const TArray<uint8>& FrameBytes);
	void FlushOutboundBuffer();
	void PollInboundSocket();
	void ProcessNdjsonLine(const FString& Line);
	void ProcessDecodedBinaryPacket(const FForgeDecodedBinaryServerPacket& Packet);
	void SendInitialBinaryNegotiationFrames();
	void HandleSocketError(const FString& Reason);
	uint64 GetMonotonicTimestampMs();

	static FForgeZoneDescriptor MakeZoneDescriptorFromId(uint16 ZoneId);
	static FString ArchetypeToString(EForgeArchetype Archetype);
	static FString StarterSkillToString(EForgeStarterSkill Skill);
	static EForgeStarterSkill StringToStarterSkill(const FString& Value);
	static FString UniformToString(EForgeProfessionUniform Uniform);
	static EForgeProfessionUniform StringToUniform(const FString& Value);

	static TSharedRef<FJsonObject> MakeEntityIdJson(const FForgeEntityId& Entity);
	static bool ParseEntityIdJson(const TSharedPtr<FJsonObject>& Obj, FForgeEntityId& OutEntity);
	static bool ParseZoneJson(const TSharedPtr<FJsonObject>& Obj, FForgeZoneDescriptor& OutZone);
	static bool ParseVec3Json(const TSharedPtr<FJsonValue>& Val, FVector& OutVec);
	static void ParsePvpStateJson(const TSharedPtr<FJsonValue>& Val, FForgePvpFlagState& OutState);
	static bool ParseReplicatedPlayerJson(const TSharedPtr<FJsonObject>& Obj, FForgeReplicatedPlayer& OutPlayer);
	static bool ParseCombatOutcomeJson(const TSharedPtr<FJsonObject>& Obj, FForgeCombatOutcome& OutOutcome);

	FSocket* Socket = nullptr;
	bool bInitialized = false;
	bool bIsConnecting = false;
	bool bIsConnected = false;

	EForgeWireCodec ActiveWireCodec = EForgeWireCodec::CompactBinary;
	bool bHasJoinedBinarySession = false;
	bool bSentBinaryNegotiation = false;

	uint32 MoveSequenceCounter = 0;
	uint32 PingNonceCounter = 0;
	uint64 LastTimestampMs = 0;
	FVector LastSentRustPositionMeters = FVector::ZeroVector;
	float LastSentYawRadians = 0.0f;

	int64 TotalBytesSent = 0;
	int64 TotalBytesReceived = 0;

	FString ConnectedHost;
	int32 ConnectedPort = 8000;

	FForgeEntityId LocalEntityId;
	FForgeZoneDescriptor CurrentZone;
	FForgeWorldDelta LatestWorldDelta;

	TArray<uint8> PendingOutboundBytes;
	TArray<uint8> InboundByteBuffer;
	TArray<uint8> BinaryInboundBuffer;
};
