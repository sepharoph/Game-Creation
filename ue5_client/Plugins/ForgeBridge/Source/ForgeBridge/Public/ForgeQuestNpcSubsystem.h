// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "ForgeQuestTypes.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "ForgeQuestNpcSubsystem.generated.h"

class AActor;
class UWorld;

DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeQuestStateChanged, const FString&, QuestId);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeProgressionUpdated, const FForgePlayerProgressionState&, Progression);

/**
 * GameInstance subsystem managing the 4 interactive Valenford Plaza quest-giver NPCs,
 * SWTOR-inspired 3-choice dialogue wheels, live objective zone completion, Lv. 1-60
 * leveling paths, Valenford Prosperity, and Tank/DPS/Heals role affinity.
 */
UCLASS(BlueprintType)
class FORGEBRIDGE_API UForgeQuestNpcSubsystem : public UGameInstanceSubsystem
{
	GENERATED_BODY()

public:
	//~ Begin USubsystem Interface
	virtual void Initialize(FSubsystemCollectionBase& Collection) override;
	virtual void Deinitialize() override;
	//~ End USubsystem Interface

	/**
	 * Return all 4 Valenford Plaza quest-giver NPCs with live world coordinates (synced from
	 * ValenfordNPC-tagged actors when loaded), overhead quest marker, and range status.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	TArray<FForgeQuestNpcInfo> GetTrackedNpcs(const FVector& PlayerLocation, float InteractRangeCm = 650.0f) const;

	/** Open SWTOR dialogue with the closest Valenford quest-giver within InteractRangeCm. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	bool TryInteractWithNearestNpc(const FVector& PlayerLocation, FForgeSwtorDialogue& OutDialogue, float InteractRangeCm = 650.0f);

	/** Open SWTOR dialogue directly with a specific NPC by NpcId (e.g. "captain_elara"). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	bool TryInteractWithNpcById(const FString& NpcId, FForgeSwtorDialogue& OutDialogue);

	/**
	 * Execute the player's selected choice on the active SWTOR dialogue wheel:
	 * accepts quests (! -> Silver ?), advances field objectives or lore follow-ups,
	 * or turns in completed quests (Gold ? -> Completed) with XP, level-up,
	 * Valenford Prosperity, and Tank/DPS/Heals affinity rewards.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	bool SelectDialogueChoice(
		int32 ChoiceIndex,
		FString& OutResultToast,
		FForgeSwtorDialogue& OutNextDialogue,
		bool& bOutKeepDialogueOpen);

	/** Close any currently open SWTOR NPC dialogue session. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	void CloseActiveDialogue();

	/** Return true while a SWTOR dialogue wheel session is open. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	bool IsDialogueOpen() const { return bDialogueOpen; }

	/** Return a copy of the currently active SWTOR dialogue payload. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	FForgeSwtorDialogue GetActiveDialogue() const { return ActiveDialogue; }

	/** Return current hero Lv. 1-60 progression, Valenford Prosperity, and role affinities. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	FForgePlayerProgressionState GetPlayerProgression() const { return Progression; }

	/** Return all four Lv. 1-60 Veldris leveling paths with cumulative XP earned on each. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	TArray<FForgeLevelingPathInfo> GetAllLevelingPaths() const { return LevelingPaths; }

	/** Return concise HUD tracker lines for all currently accepted or ready-to-turn-in quests. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	TArray<FString> GetActiveQuestSummaries() const;

	/**
	 * Check if PlayerLocation has entered an active quest's Valenford world zone
	 * (Timber Forest, Ironhollow Ore Outcrop, Valenford Plaza Guild Hall Steps, or Highspire Gate).
	 * When matched, advances the quest from Silver ? to Gold ? ready-to-turn-in and fills OutToast.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	bool CompleteActiveObjectiveNearPlayer(const FVector& PlayerLocation, FString& OutToast);

	/** Force an immediate re-scan of live ValenfordNPC actors in the current world. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Quests")
	void RefreshLiveNpcLocations();

	/** Return dominant dialogue role ethos ("Tank", "DPS", "Heals", or "Balanced"). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	FString GetDominantRoleAffinity() const;

	/** Return how many of the 4 Valenford Plaza quests have been completed. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Quests")
	int32 GetCompletedQuestCount() const;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Quests|Events")
	FOnForgeQuestStateChanged OnQuestStateChanged;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Quests|Events")
	FOnForgeProgressionUpdated OnProgressionUpdated;

private:
	enum class EInternalQuestStage : uint8
	{
		Available = 0,
		InProgress = 1,
		ReadyToTurnIn = 2,
		Completed = 3
	};

	struct FNpcQuestRecord
	{
		FString NpcId;
		FString NpcName;
		FString NpcTitle;
		FString ExpectedActorLabel;
		FString ActorNameKeyword;
		FVector DefaultWorldLocation = FVector::ZeroVector;
		EForgeQuestMarker AvailableMarker = EForgeQuestMarker::AvailableGoldBang;
		EInternalQuestStage Stage = EInternalQuestStage::Available;

		FString QuestId;
		FString QuestTitle;
		EForgeLevelingPath LevelingPath = EForgeLevelingPath::LivingTownCampaign;

		FString AvailableSummary;
		FString InProgressSummary;
		FString ReadyToTurnInSummary;
		FString CompletedSummary;

		FString ObjectiveZoneName;
		FVector ObjectiveLocation = FVector::ZeroVector;
		float ObjectiveRadiusCm = 1100.0f;

		bool bHasSecondaryObjectiveZone = false;
		FString SecondaryObjectiveZoneName;
		FVector SecondaryObjectiveLocation = FVector::ZeroVector;
		float SecondaryObjectiveRadiusCm = 1000.0f;

		FString ObjectiveCompletionToast;
		int32 RewardXp = 500;
		int32 ProsperityDelta = 15;
	};

	void InitializeValenfordNpcs();
	void InitializeLevelingPaths();
	void SyncLiveNpcActorsIfNeeded(bool bForceRescan = false) const;
	FVector ResolveNpcWorldLocation(int32 RecordIndex) const;
	EForgeQuestMarker ComputeMarkerForRecord(const FNpcQuestRecord& Record) const;
	FString GetObjectiveSummaryForRecord(const FNpcQuestRecord& Record) const;

	int32 FindNpcRecordIndexById(const FString& InNpcId) const;
	FForgeSwtorDialogue BuildDialogueForNpc(const FNpcQuestRecord& Record, int32 BeatIndex) const;
	void ApplyAffinityFromTone(EForgeDialogueTone Tone, int32 Points);
	int32 AwardExperienceAndProsperity(int32 XpAmount, int32 ProsperityDelta, EForgeLevelingPath PathKind);
	static int32 ComputeXpRequiredForLevel(int32 CurrentLevel);

	TArray<FNpcQuestRecord> NpcRecords;
	TArray<FForgeLevelingPathInfo> LevelingPaths;
	FForgePlayerProgressionState Progression;

	bool bDialogueOpen = false;
	FForgeSwtorDialogue ActiveDialogue;
	int32 ActiveNpcRecordIndex = INDEX_NONE;
	int32 ActiveDialogueBeat = 0;

	mutable TArray<TWeakObjectPtr<AActor>> CachedNpcActors;
	mutable TWeakObjectPtr<UWorld> LastSyncedWorld;
	mutable double LastActorSyncWorldTime = -100.0;
};
