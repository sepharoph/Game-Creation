// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "ForgeHousingTypes.generated.h"

/** Open-world estate, Guild Hall, and Castle Vault classifications. */
UENUM(BlueprintType)
enum class EForgePropertyKind : uint8
{
	Cottage              = 0 UMETA(DisplayName = "Cottage"),
	Townhouse            = 1 UMETA(DisplayName = "Townhouse"),
	Manor                = 2 UMETA(DisplayName = "Manor"),
	PurchasableGuildHall = 3 UMETA(DisplayName = "Purchasable Guild Hall"),
	ConquerableGuildHall = 4 UMETA(DisplayName = "Conquerable Guild Hall"),
	CastleVault          = 5 UMETA(DisplayName = "Castle Vault")
};

/**
 * Hireable NPC guard tier protecting an estate, Guild Hall, or Castle Vault.
 * Remains `UnknownHidden` for non-owners until combat erupts (fog-of-war security rule).
 */
UENUM(BlueprintType)
enum class EForgeHenchmanTier : uint8
{
	UnknownHidden    = 0 UMETA(DisplayName = "Unknown (Hidden)"),
	MilitiaWatch     = 1 UMETA(DisplayName = "Militia Watch"),
	VeteranMercenary = 2 UMETA(DisplayName = "Veteran Mercenary"),
	ArcaneSentinel   = 3 UMETA(DisplayName = "Arcane Sentinel"),
	ShadowBaneElite  = 4 UMETA(DisplayName = "Shadow-Bane Elite")
};

/** Stealth progression tier used during house/vault infiltration checks. */
UENUM(BlueprintType)
enum class EForgeStealthTier : uint8
{
	None   = 0 UMETA(DisplayName = "None"),
	Basic  = 1 UMETA(DisplayName = "Basic Stealth"),
	Master = 2 UMETA(DisplayName = "Master Stealth")
};

/** Skyrim-style physical safe lock difficulty tiers. */
UENUM(BlueprintType)
enum class EForgeLockDifficulty : uint8
{
	Simple     = 0 UMETA(DisplayName = "Simple"),
	Sturdy     = 1 UMETA(DisplayName = "Sturdy"),
	Reinforced = 2 UMETA(DisplayName = "Reinforced"),
	Masterwork = 3 UMETA(DisplayName = "Masterwork"),
	GrandVault = 4 UMETA(DisplayName = "Grand Vault")
};

/**
 * Safe-zone Town Banker capacity snapshot.
 * Strict gold and slot caps naturally drive wealthy players into open-world real estate.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeBankerState
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker")
	int64 GoldStored = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker")
	int64 GoldCap = 10000;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker", meta = (ClampMin = "0"))
	int32 ItemSlotsUsed = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker", meta = (ClampMin = "0"))
	int32 ItemSlotCap = 40;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker")
	bool bAtGoldCap = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Banker")
	bool bAtSlotCap = false;
};

/**
 * Client-visible estate guard metadata enforcing the fog-of-war security rule.
 * `RevealedTier` stays `UnknownHidden` until the server confirms owner access or combat reveal.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgePublicGuardInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Guards")
	FString GuardId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Guards")
	FString DisplayName = TEXT("Estate Guard");

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Guards")
	bool bTierRevealed = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Guards")
	EForgeHenchmanTier RevealedTier = EForgeHenchmanTier::UnknownHidden;
};

/**
 * Authoritative feedback from a Skyrim-style safe lockpicking attempt.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeLockpickFeedback
{
	GENERATED_BODY()

	/** Cylinder turn progress in [0.0, 1.0]. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float RotationProgress = 0.0f;

	/** Remaining lockpick durability in [0.0, 100.0]. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking", meta = (ClampMin = "0.0", ClampMax = "100.0"))
	float PickDurability = 100.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking")
	bool bPickBroke = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking")
	bool bUnlocked = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking")
	bool bCriminalFlagTriggered = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking", meta = (ClampMin = "0"))
	int32 KarmaPenalty = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Lockpicking")
	FString StatusMessage;
};

/**
 * Real-time 3D expansion preview for an estate Physical Safe / Vault.
 * `Scale3D` uses Unreal Z-up axes ready for `SetActorScale3D`.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeEstateSafePreview
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Safe")
	int64 GoldStored = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Safe", meta = (ClampMin = "0.0"))
	float FootprintSquareMeters = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Safe", meta = (ClampMin = "0.0"))
	float MaxRoomFootprintSquareMeters = 0.0f;

	/** Unreal Z-up 3D scale (X=width, Y=depth, Z=height) matching Rust `housing_sim::PhysicalSafe`. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Safe")
	FVector Scale3D = FVector::OneVector;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Housing|Safe")
	bool bExceedsRoomCapacity = false;
};
