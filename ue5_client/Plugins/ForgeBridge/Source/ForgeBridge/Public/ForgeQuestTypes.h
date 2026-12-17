// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "ForgeQuestTypes.generated.h"

/** Overhead quest status indicator rendered above Valenford quest-giver NPCs. */
UENUM(BlueprintType)
enum class EForgeQuestMarker : uint8
{
	None                    = 0 UMETA(DisplayName = "None"),
	AvailableGoldBang       = 1 UMETA(DisplayName = "Available (Gold !)"),
	ClassBranchPurpleBang   = 2 UMETA(DisplayName = "Class & Lore Branch (Purple !)"),
	InProgressSilverQuestion = 3 UMETA(DisplayName = "In Progress (Silver ?)"),
	ReadyToTurnInGoldQuestion = 4 UMETA(DisplayName = "Ready to Turn In (Gold ?)")
};

/** Four equal Lv. 1-60 progression paths across Veldris. */
UENUM(BlueprintType)
enum class EForgeLevelingPath : uint8
{
	LivingTownCampaign         = 0 UMETA(DisplayName = "Living Town Campaign"),
	WildernessGrindAndDungeons = 1 UMETA(DisplayName = "Wilderness Grind & Dungeons"),
	ArtisanTradeFrontier       = 2 UMETA(DisplayName = "Artisan & Trade Frontier"),
	ContestedPvpAndTavern      = 3 UMETA(DisplayName = "Contested PvP & Tavern")
};

/** SWTOR-inspired dialogue wheel tone and tactical ethos. */
UENUM(BlueprintType)
enum class EForgeDialogueTone : uint8
{
	VanguardNoble       = 0 UMETA(DisplayName = "Vanguard Noble"),
	BoldTactical        = 1 UMETA(DisplayName = "Bold Tactical"),
	CompassionateArcane = 2 UMETA(DisplayName = "Compassionate Arcane")
};

/** Single selectable option on the 3-choice SWTOR-style dialogue wheel. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeDialogueChoice
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	int32 ChoiceIndex = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString WheelLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString SpokenReply;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	EForgeDialogueTone Tone = EForgeDialogueTone::VanguardNoble;

	/** Role alignment tag such as "[Tank]", "[DPS]", or "[Heals]". */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString RoleHint;

	/** Machine-readable action identifier executed when this wheel choice is picked. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString ActionTag;
};

/** Active SWTOR-style NPC dialogue frame with spoken prompt and up to 3 wheel choices. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeSwtorDialogue
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcTitle;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString QuestId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString QuestTitle;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcSpokenLine;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	TArray<FForgeDialogueChoice> Choices;
};

/** Live world-projected state for one tracked Valenford Plaza quest-giver NPC. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeQuestNpcInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString NpcTitle;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FVector WorldLocation = FVector::ZeroVector;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	EForgeQuestMarker Marker = EForgeQuestMarker::None;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString QuestId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString QuestTitle;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString QuestObjectiveSummary;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	bool bIsInRange = false;

	/** Optional world destination for the active objective (for compass / waypoint projection). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FVector ObjectiveWorldLocation = FVector::ZeroVector;

	/** Human-readable Valenford zone name for the active objective. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString ObjectiveZoneName;

	/** Planar/3D distance in centimeters from the queried player location. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	float DistanceToPlayerCm = 0.0f;
};

/** Descriptor and cumulative XP earned along one of the four Lv. 1-60 Veldris leveling paths. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeLevelingPathInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	EForgeLevelingPath PathKind = EForgeLevelingPath::LivingTownCampaign;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString PathName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString LevelRangeSummary;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	FString AreasAndActivities;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests")
	int32 XpEarnedOnPath = 0;
};

/** Persistent local progression, Valenford living-town prosperity, and Tank/DPS/Heals affinity state. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgePlayerProgressionState
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "1", ClampMax = "60"))
	int32 Level = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 CurrentLevelXp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "1"))
	int32 NextLevelXp = 500;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 TotalXp = 0;

	/** Living-town prosperity index for Valenford (rises as frontier restoration quests are completed). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 ValenfordProsperity = 40;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 TankAffinity = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 DpsAffinity = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Quests", meta = (ClampMin = "0"))
	int32 HealsAffinity = 0;
};
