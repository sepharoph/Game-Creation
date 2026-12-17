// Copyright Veldris Open Forge. MIT License.

#include "ForgeQuestNpcSubsystem.h"
#include "ForgeBridgeModule.h"

#include "Engine/GameInstance.h"
#include "Engine/World.h"
#include "EngineUtils.h"
#include "GameFramework/Actor.h"

namespace
{
	constexpr int32 GMaxVeldrisLevel = 60;
	constexpr double GActorRescanCooldownSeconds = 2.0;
	constexpr double GFallbackMatchMaxDistanceCm = 450.0;

	FForgeDialogueChoice MakeChoice(
		int32 InIndex,
		const TCHAR* InWheelLabel,
		const TCHAR* InSpokenReply,
		EForgeDialogueTone InTone,
		const TCHAR* InRoleHint,
		const TCHAR* InActionTag)
	{
		FForgeDialogueChoice Choice;
		Choice.ChoiceIndex = InIndex;
		Choice.WheelLabel = InWheelLabel;
		Choice.SpokenReply = InSpokenReply;
		Choice.Tone = InTone;
		Choice.RoleHint = InRoleHint;
		Choice.ActionTag = InActionTag;
		return Choice;
	}
}

void UForgeQuestNpcSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);

	Progression = FForgePlayerProgressionState();
	Progression.Level = 1;
	Progression.CurrentLevelXp = 0;
	Progression.NextLevelXp = ComputeXpRequiredForLevel(1);
	Progression.TotalXp = 0;
	Progression.ValenfordProsperity = 40;
	Progression.TankAffinity = 0;
	Progression.DpsAffinity = 0;
	Progression.HealsAffinity = 0;

	bDialogueOpen = false;
	ActiveDialogue = FForgeSwtorDialogue();
	ActiveNpcRecordIndex = INDEX_NONE;
	ActiveDialogueBeat = 0;

	InitializeValenfordNpcs();
	InitializeLevelingPaths();

	CachedNpcActors.Reset();
	CachedNpcActors.SetNum(NpcRecords.Num());
	LastSyncedWorld.Reset();
	LastActorSyncWorldTime = -100.0;

	SyncLiveNpcActorsIfNeeded(true);

	UE_LOG(LogForgeBridge, Log,
		TEXT("ForgeQuestNpcSubsystem initialized (%d Valenford Plaza NPCs, %d Lv. 1-60 Leveling Paths, Prosperity=%d)."),
		NpcRecords.Num(),
		LevelingPaths.Num(),
		Progression.ValenfordProsperity);
}

void UForgeQuestNpcSubsystem::Deinitialize()
{
	CloseActiveDialogue();
	CachedNpcActors.Reset();
	LastSyncedWorld.Reset();
	NpcRecords.Reset();
	LevelingPaths.Reset();

	Super::Deinitialize();
}

void UForgeQuestNpcSubsystem::InitializeValenfordNpcs()
{
	NpcRecords.Reset();
	NpcRecords.Reserve(4);

	// 1. Captain Elara — Valenford Watch Commander
	// Exact build_valenford_level.py spec: ("NPC_CaptainElara_WestGateGuard", "KallariDeathLotus", -1020.0, -340.0, 155.0)
	{
		FNpcQuestRecord Elara;
		Elara.NpcId = TEXT("captain_elara");
		Elara.NpcName = TEXT("Captain Elara");
		Elara.NpcTitle = TEXT("Valenford Watch Commander");
		Elara.ExpectedActorLabel = TEXT("NPC_CaptainElara_WestGateGuard");
		Elara.ActorNameKeyword = TEXT("CaptainElara");
		Elara.DefaultWorldLocation = FVector(-1020.0, -340.0, 0.0);
		Elara.AvailableMarker = EForgeQuestMarker::AvailableGoldBang;
		Elara.Stage = EInternalQuestStage::Available;
		Elara.QuestId = TEXT("Q_VALENFORD_BRIDGE_WATCH");
		Elara.QuestTitle = TEXT("Rebuild the Old River Bridge & Rally the Watch");
		Elara.LevelingPath = EForgeLevelingPath::LivingTownCampaign;
		Elara.AvailableSummary = TEXT("Speak with Captain Elara at the West Gate to restore Valenford's Old River Bridge.");
		Elara.InProgressSummary = TEXT("Survey the Western Timber Forest clearing for seasoned Scots Pine bridge beams, then return to Captain Elara.");
		Elara.ReadyToTurnInSummary = TEXT("Bridge timbers marked & Watch rallied -- return to Captain Elara (Gold ?).");
		Elara.CompletedSummary = TEXT("Old River Bridge restoration underway; Valenford's Watch stands reinforced.");
		Elara.ObjectiveZoneName = TEXT("Western Timber Forest Clearing");
		Elara.ObjectiveLocation = FVector(-1650.0, -1750.0, 0.0);
		Elara.ObjectiveRadiusCm = 1200.0f;
		Elara.bHasSecondaryObjectiveZone = true;
		Elara.SecondaryObjectiveZoneName = TEXT("Northern Timber Forest Edge");
		Elara.SecondaryObjectiveLocation = FVector(-1650.0, 1750.0, 0.0);
		Elara.SecondaryObjectiveRadiusCm = 1200.0f;
		Elara.ObjectiveCompletionToast = TEXT("Objective Complete: Seasoned Scots Pine beams secured in the Timber Forest -- return to Captain Elara!");
		Elara.RewardXp = 650;
		Elara.ProsperityDelta = 25;
		NpcRecords.Add(MoveTemp(Elara));
	}

	// 2. Blacksmith Torin — Master Forge-Smith
	// Exact build_valenford_level.py spec: ("NPC_BlacksmithTorin_MasterSmith", "Kallari", 1280.0, -860.0, 118.0)
	{
		FNpcQuestRecord Torin;
		Torin.NpcId = TEXT("blacksmith_torin");
		Torin.NpcName = TEXT("Blacksmith Torin");
		Torin.NpcTitle = TEXT("Master Forge-Smith");
		Torin.ExpectedActorLabel = TEXT("NPC_BlacksmithTorin_MasterSmith");
		Torin.ActorNameKeyword = TEXT("BlacksmithTorin");
		Torin.DefaultWorldLocation = FVector(1280.0, -860.0, 0.0);
		Torin.AvailableMarker = EForgeQuestMarker::AvailableGoldBang;
		Torin.Stage = EInternalQuestStage::Available;
		Torin.QuestId = TEXT("Q_IRONHOLLOW_ORE_CART");
		Torin.QuestTitle = TEXT("Ironhollow Ore Cart & Forge Reinforcements");
		Torin.LevelingPath = EForgeLevelingPath::ArtisanTradeFrontier;
		Torin.AvailableSummary = TEXT("Speak with Blacksmith Torin near the Artisan Forge Hall to begin the Lv. 1-60 Artisan Path.");
		Torin.InProgressSummary = TEXT("Inspect the Ironhollow Ore Outcrop northeast of Valenford Plaza to secure the stalled ore cart.");
		Torin.ReadyToTurnInSummary = TEXT("Ironhollow volcanic iron secured -- return to Blacksmith Torin (Gold ?).");
		Torin.CompletedSummary = TEXT("Ironhollow ore shipments restored; Valenford's Forge & Artisan Guild are roaring.");
		Torin.ObjectiveZoneName = TEXT("Ironhollow Ore Outcrop");
		Torin.ObjectiveLocation = FVector(1800.0, 3200.0, 0.0);
		Torin.ObjectiveRadiusCm = 1350.0f;
		Torin.ObjectiveCompletionToast = TEXT("Objective Complete: Inspected Ironhollow volcanic ore veins & freed the ore cart -- return to Blacksmith Torin!");
		Torin.RewardXp = 600;
		Torin.ProsperityDelta = 15;
		NpcRecords.Add(MoveTemp(Torin));
	}

	// 3. Chronicler Maelis — Keeper of the 5,000-Year Archive
	// Exact build_valenford_level.py spec: ("NPC_ChroniclerMaelis_MonumentKeeper", "Kallari", 170.0, -460.0, 35.0)
	{
		FNpcQuestRecord Maelis;
		Maelis.NpcId = TEXT("chronicler_maelis");
		Maelis.NpcName = TEXT("Chronicler Maelis");
		Maelis.NpcTitle = TEXT("Keeper of the 5,000-Year Archive");
		Maelis.ExpectedActorLabel = TEXT("NPC_ChroniclerMaelis_MonumentKeeper");
		Maelis.ActorNameKeyword = TEXT("ChroniclerMaelis");
		Maelis.DefaultWorldLocation = FVector(170.0, -460.0, 0.0);
		Maelis.AvailableMarker = EForgeQuestMarker::ClassBranchPurpleBang;
		Maelis.Stage = EInternalQuestStage::Available;
		Maelis.QuestId = TEXT("Q_ECHOES_OF_HIGHSPIRE");
		Maelis.QuestTitle = TEXT("Echoes of Highspire & the Four Paths to Sixty");
		Maelis.LevelingPath = EForgeLevelingPath::WildernessGrindAndDungeons;
		Maelis.AvailableSummary = TEXT("Consult Chronicler Maelis at Lord Vaelor's Monument about Veldris's Four Paths to Lv. 60 and the 46 Lore Books.");
		Maelis.InProgressSummary = TEXT("Cross Valenford Plaza to the Guild Hall of the Dawn steps to attune the Archive Waystone.");
		Maelis.ReadyToTurnInSummary = TEXT("Archive Waystone attuned -- return to Chronicler Maelis (Gold ?).");
		Maelis.CompletedSummary = TEXT("5,000-Year Archive Codex unlocked; all four Lv. 1-60 paths charted across Veldris.");
		Maelis.ObjectiveZoneName = TEXT("Valenford Plaza -- Guild Hall of the Dawn");
		Maelis.ObjectiveLocation = FVector(420.0, 1180.0, 0.0);
		Maelis.ObjectiveRadiusCm = 950.0f;
		Maelis.ObjectiveCompletionToast = TEXT("Objective Complete: Attuned the Guild Hall Archive Waystone in Valenford Plaza -- return to Chronicler Maelis!");
		Maelis.RewardXp = 550;
		Maelis.ProsperityDelta = 10;
		NpcRecords.Add(MoveTemp(Maelis));
	}

	// 4. Sentinel Varen — Tavern & Border Marshal
	// Exact build_valenford_level.py spec: ("NPC_SentinelVaren_HighspireGuard", "KallariDeathLotus", 2060.0, 360.0, -150.0)
	{
		FNpcQuestRecord Varen;
		Varen.NpcId = TEXT("sentinel_varen");
		Varen.NpcName = TEXT("Sentinel Varen");
		Varen.NpcTitle = TEXT("Tavern & Border Marshal");
		Varen.ExpectedActorLabel = TEXT("NPC_SentinelVaren_HighspireGuard");
		Varen.ActorNameKeyword = TEXT("SentinelVaren");
		Varen.DefaultWorldLocation = FVector(2060.0, 360.0, 0.0);
		Varen.AvailableMarker = EForgeQuestMarker::AvailableGoldBang;
		Varen.Stage = EInternalQuestStage::Available;
		Varen.QuestId = TEXT("Q_FIVE_THOUSANDTH_MARK");
		Varen.QuestTitle = TEXT("The Five-Thousandth Mark & Border Skirmishes");
		Varen.LevelingPath = EForgeLevelingPath::ContestedPvpAndTavern;
		Varen.AvailableSummary = TEXT("Meet Sentinel Varen at the East Archway to register for 5000-start ELO Tavern Games & Border Skirmishes.");
		Varen.InProgressSummary = TEXT("Scout the Highspire Citadel Gate down the Royal Road (or visit the Gilded Stag Tavern Terrace) to log your marshal mark.");
		Varen.ReadyToTurnInSummary = TEXT("Marshal Seal logged -- return to Sentinel Varen (Gold ?).");
		Varen.CompletedSummary = TEXT("Registered on the 5,000-Start ELO Ledger & Highspire Border Watch.");
		Varen.ObjectiveZoneName = TEXT("Highspire Citadel Gate");
		Varen.ObjectiveLocation = FVector(6600.0, 0.0, 0.0);
		Varen.ObjectiveRadiusCm = 1450.0f;
		Varen.bHasSecondaryObjectiveZone = true;
		Varen.SecondaryObjectiveZoneName = TEXT("Gilded Stag Tavern Terrace");
		Varen.SecondaryObjectiveLocation = FVector(160.0, -1480.0, 0.0);
		Varen.SecondaryObjectiveRadiusCm = 750.0f;
		Varen.ObjectiveCompletionToast = TEXT("Objective Complete: Marshal Seal logged for the 5000-Start ELO circuit -- return to Sentinel Varen!");
		Varen.RewardXp = 700;
		Varen.ProsperityDelta = 10;
		NpcRecords.Add(MoveTemp(Varen));
	}
}

void UForgeQuestNpcSubsystem::InitializeLevelingPaths()
{
	LevelingPaths.Reset();
	LevelingPaths.Reserve(4);

	{
		FForgeLevelingPathInfo Path;
		Path.PathKind = EForgeLevelingPath::LivingTownCampaign;
		Path.PathName = TEXT("Living Town Campaign");
		Path.LevelRangeSummary = TEXT("Lv. 1-60 | Story & Settlement Restoration");
		Path.AreasAndActivities = TEXT("Valenford Safe-Zone Plaza, Old River Bridge Restoration, Highspire Petitions, SWTOR Choice Chains & Town Prosperity");
		Path.XpEarnedOnPath = 0;
		LevelingPaths.Add(MoveTemp(Path));
	}

	{
		FForgeLevelingPathInfo Path;
		Path.PathKind = EForgeLevelingPath::WildernessGrindAndDungeons;
		Path.PathName = TEXT("Wilderness Grind & Dungeons");
		Path.LevelRangeSummary = TEXT("Lv. 1-60 | Open-World Combat, Delving & 46 Lore Books");
		Path.AreasAndActivities = TEXT("Highspire Frontier, Ancient Ruins, 5-Player Dungeons, World Bosses & 46 Collectible 10+ Page Archive Books");
		Path.XpEarnedOnPath = 0;
		LevelingPaths.Add(MoveTemp(Path));
	}

	{
		FForgeLevelingPathInfo Path;
		Path.PathKind = EForgeLevelingPath::ArtisanTradeFrontier;
		Path.PathName = TEXT("Artisan & Trade Frontier");
		Path.LevelRangeSummary = TEXT("Lv. 1-60 | Mining, Blacksmithing, Lumberjacking & Trade");
		Path.AreasAndActivities = TEXT("Ironhollow Ore Outcrop, Scots Pine Lumberjack Forest, Master Forge Contracts & Guild Supply Caravans");
		Path.XpEarnedOnPath = 0;
		LevelingPaths.Add(MoveTemp(Path));
	}

	{
		FForgeLevelingPathInfo Path;
		Path.PathKind = EForgeLevelingPath::ContestedPvpAndTavern;
		Path.PathName = TEXT("Contested PvP & Tavern ELO");
		Path.LevelRangeSummary = TEXT("Lv. 1-60 | 5000-Start ELO Mini-Games & Border Skirmishes");
		Path.AreasAndActivities = TEXT("Gilded Stag Tavern 5000-Start ELO Matches, Highspire Border Skirmishes, Rating-Unlocked Skins & Olympiad Arena");
		Path.XpEarnedOnPath = 0;
		LevelingPaths.Add(MoveTemp(Path));
	}
}

void UForgeQuestNpcSubsystem::RefreshLiveNpcLocations()
{
	SyncLiveNpcActorsIfNeeded(true);
}

void UForgeQuestNpcSubsystem::SyncLiveNpcActorsIfNeeded(bool bForceRescan) const
{
	const UGameInstance* GameInst = GetGameInstance();
	UWorld* CurrentWorld = IsValid(GameInst) ? GameInst->GetWorld() : GetWorld();
	if (!IsValid(CurrentWorld))
	{
		return;
	}

	const bool bWorldChanged = (LastSyncedWorld.Get() != CurrentWorld);
	if (bWorldChanged)
	{
		LastSyncedWorld = CurrentWorld;
		LastActorSyncWorldTime = -100.0;
		CachedNpcActors.Reset();
		CachedNpcActors.SetNum(NpcRecords.Num());
	}

	bool bAllCachedActorsValid = (CachedNpcActors.Num() == NpcRecords.Num());
	if (bAllCachedActorsValid)
	{
		for (const TWeakObjectPtr<AActor>& ActorPtr : CachedNpcActors)
		{
			if (!ActorPtr.IsValid())
			{
				bAllCachedActorsValid = false;
				break;
			}
		}
	}

	if (!bForceRescan && !bWorldChanged && bAllCachedActorsValid)
	{
		return;
	}

	const double CurrentWorldTime = CurrentWorld->GetTimeSeconds();
	if (!bForceRescan && !bWorldChanged && (CurrentWorldTime - LastActorSyncWorldTime) < GActorRescanCooldownSeconds)
	{
		return;
	}

	LastActorSyncWorldTime = CurrentWorldTime;

	TArray<AActor*> TaggedNpcActors;
	const FName ValenfordNpcTag(TEXT("ValenfordNPC"));

	for (TActorIterator<AActor> ActorIt(CurrentWorld); ActorIt; ++ActorIt)
	{
		AActor* Candidate = *ActorIt;
		if (IsValid(Candidate) && Candidate->ActorHasTag(ValenfordNpcTag))
		{
			TaggedNpcActors.Add(Candidate);
		}
	}

	if (TaggedNpcActors.IsEmpty())
	{
		return;
	}

	TArray<bool> ActorClaimed;
	ActorClaimed.Init(false, TaggedNpcActors.Num());

	// Pass 1: Match by editor label or runtime actor name keyword.
	for (int32 RecordIdx = 0; RecordIdx < NpcRecords.Num(); ++RecordIdx)
	{
		const FNpcQuestRecord& Record = NpcRecords[RecordIdx];
		for (int32 ActorIdx = 0; ActorIdx < TaggedNpcActors.Num(); ++ActorIdx)
		{
			if (ActorClaimed[ActorIdx])
			{
				continue;
			}

			AActor* Candidate = TaggedNpcActors[ActorIdx];
			bool bNameMatch = false;

#if WITH_EDITOR
			const FString ActorLabel = Candidate->GetActorLabel();
			if (ActorLabel.Equals(Record.ExpectedActorLabel, ESearchCase::IgnoreCase)
				|| ActorLabel.Contains(Record.ActorNameKeyword, ESearchCase::IgnoreCase))
			{
				bNameMatch = true;
			}
#endif
			if (!bNameMatch)
			{
				const FString ObjectName = Candidate->GetName();
				if (ObjectName.Contains(Record.ExpectedActorLabel, ESearchCase::IgnoreCase)
					|| ObjectName.Contains(Record.ActorNameKeyword, ESearchCase::IgnoreCase))
				{
					bNameMatch = true;
				}
			}

			if (bNameMatch)
			{
				CachedNpcActors[RecordIdx] = Candidate;
				ActorClaimed[ActorIdx] = true;
				break;
			}
		}
	}

	// Pass 2: Fallback planar proximity match for packaged builds where editor labels are stripped.
	for (int32 RecordIdx = 0; RecordIdx < NpcRecords.Num(); ++RecordIdx)
	{
		if (CachedNpcActors[RecordIdx].IsValid())
		{
			continue;
		}

		const FNpcQuestRecord& Record = NpcRecords[RecordIdx];
		int32 BestActorIdx = INDEX_NONE;
		double BestDist2D = GFallbackMatchMaxDistanceCm;

		for (int32 ActorIdx = 0; ActorIdx < TaggedNpcActors.Num(); ++ActorIdx)
		{
			if (ActorClaimed[ActorIdx])
			{
				continue;
			}

			const double Dist2D = FVector::Dist2D(TaggedNpcActors[ActorIdx]->GetActorLocation(), Record.DefaultWorldLocation);
			if (Dist2D < BestDist2D)
			{
				BestDist2D = Dist2D;
				BestActorIdx = ActorIdx;
			}
		}

		if (BestActorIdx != INDEX_NONE)
		{
			CachedNpcActors[RecordIdx] = TaggedNpcActors[BestActorIdx];
			ActorClaimed[BestActorIdx] = true;
		}
	}
}

FVector UForgeQuestNpcSubsystem::ResolveNpcWorldLocation(int32 RecordIndex) const
{
	if (!NpcRecords.IsValidIndex(RecordIndex))
	{
		return FVector::ZeroVector;
	}

	if (CachedNpcActors.IsValidIndex(RecordIndex))
	{
		if (const AActor* LiveActor = CachedNpcActors[RecordIndex].Get())
		{
			return LiveActor->GetActorLocation();
		}
	}

	return NpcRecords[RecordIndex].DefaultWorldLocation;
}

EForgeQuestMarker UForgeQuestNpcSubsystem::ComputeMarkerForRecord(const FNpcQuestRecord& Record) const
{
	switch (Record.Stage)
	{
	case EInternalQuestStage::Available:
		return Record.AvailableMarker;
	case EInternalQuestStage::InProgress:
		return EForgeQuestMarker::InProgressSilverQuestion;
	case EInternalQuestStage::ReadyToTurnIn:
		return EForgeQuestMarker::ReadyToTurnInGoldQuestion;
	case EInternalQuestStage::Completed:
	default:
		return EForgeQuestMarker::None;
	}
}

FString UForgeQuestNpcSubsystem::GetObjectiveSummaryForRecord(const FNpcQuestRecord& Record) const
{
	switch (Record.Stage)
	{
	case EInternalQuestStage::Available:
		return Record.AvailableSummary;
	case EInternalQuestStage::InProgress:
		return Record.InProgressSummary;
	case EInternalQuestStage::ReadyToTurnIn:
		return Record.ReadyToTurnInSummary;
	case EInternalQuestStage::Completed:
	default:
		return Record.CompletedSummary;
	}
}

TArray<FForgeQuestNpcInfo> UForgeQuestNpcSubsystem::GetTrackedNpcs(const FVector& PlayerLocation, float InteractRangeCm) const
{
	SyncLiveNpcActorsIfNeeded(false);

	const double SafeRangeCm = static_cast<double>(FMath::Max(InteractRangeCm, 50.0f));
	TArray<FForgeQuestNpcInfo> Result;
	Result.Reserve(NpcRecords.Num());

	for (int32 Index = 0; Index < NpcRecords.Num(); ++Index)
	{
		const FNpcQuestRecord& Record = NpcRecords[Index];
		const FVector LiveLocation = ResolveNpcWorldLocation(Index);
		const double PlanarDistanceCm = FVector::Dist2D(PlayerLocation, LiveLocation);

		FForgeQuestNpcInfo Info;
		Info.NpcId = Record.NpcId;
		Info.NpcName = Record.NpcName;
		Info.NpcTitle = Record.NpcTitle;
		Info.WorldLocation = LiveLocation;
		Info.Marker = ComputeMarkerForRecord(Record);
		Info.QuestId = Record.QuestId;
		Info.QuestTitle = Record.QuestTitle;
		Info.QuestObjectiveSummary = GetObjectiveSummaryForRecord(Record);
		Info.bIsInRange = (PlanarDistanceCm <= SafeRangeCm);
		Info.ObjectiveWorldLocation = (Record.Stage == EInternalQuestStage::InProgress) ? Record.ObjectiveLocation : LiveLocation;
		Info.ObjectiveZoneName = Record.ObjectiveZoneName;
		Info.DistanceToPlayerCm = static_cast<float>(PlanarDistanceCm);

		Result.Add(MoveTemp(Info));
	}

	return Result;
}

bool UForgeQuestNpcSubsystem::TryInteractWithNearestNpc(const FVector& PlayerLocation, FForgeSwtorDialogue& OutDialogue, float InteractRangeCm)
{
	SyncLiveNpcActorsIfNeeded(false);

	const double SafeRangeCm = static_cast<double>(FMath::Max(InteractRangeCm, 50.0f));
	int32 BestIndex = INDEX_NONE;
	double BestDistanceCm = SafeRangeCm;

	for (int32 Index = 0; Index < NpcRecords.Num(); ++Index)
	{
		const double DistanceCm = FVector::Dist2D(PlayerLocation, ResolveNpcWorldLocation(Index));
		if (DistanceCm <= BestDistanceCm)
		{
			BestDistanceCm = DistanceCm;
			BestIndex = Index;
		}
	}

	if (BestIndex == INDEX_NONE)
	{
		return false;
	}

	ActiveNpcRecordIndex = BestIndex;
	ActiveDialogueBeat = 0;
	ActiveDialogue = BuildDialogueForNpc(NpcRecords[BestIndex], ActiveDialogueBeat);
	bDialogueOpen = true;
	OutDialogue = ActiveDialogue;

	UE_LOG(LogForgeBridge, Log, TEXT("Opened SWTOR dialogue with %s (Quest=%s, Distance=%.1fcm)."),
		*NpcRecords[BestIndex].NpcName,
		*NpcRecords[BestIndex].QuestId,
		BestDistanceCm);
	return true;
}

bool UForgeQuestNpcSubsystem::TryInteractWithNpcById(const FString& NpcId, FForgeSwtorDialogue& OutDialogue)
{
	SyncLiveNpcActorsIfNeeded(false);

	const int32 FoundIndex = FindNpcRecordIndexById(NpcId);
	if (FoundIndex == INDEX_NONE)
	{
		return false;
	}

	ActiveNpcRecordIndex = FoundIndex;
	ActiveDialogueBeat = 0;
	ActiveDialogue = BuildDialogueForNpc(NpcRecords[FoundIndex], ActiveDialogueBeat);
	bDialogueOpen = true;
	OutDialogue = ActiveDialogue;

	UE_LOG(LogForgeBridge, Log, TEXT("Opened SWTOR dialogue by ID with %s (Quest=%s)."),
		*NpcRecords[FoundIndex].NpcName,
		*NpcRecords[FoundIndex].QuestId);
	return true;
}

bool UForgeQuestNpcSubsystem::SelectDialogueChoice(
	int32 ChoiceIndex,
	FString& OutResultToast,
	FForgeSwtorDialogue& OutNextDialogue,
	bool& bOutKeepDialogueOpen)
{
	OutResultToast.Reset();
	OutNextDialogue = FForgeSwtorDialogue();
	bOutKeepDialogueOpen = false;

	if (!bDialogueOpen || !NpcRecords.IsValidIndex(ActiveNpcRecordIndex))
	{
		return false;
	}

	const FForgeDialogueChoice* ChosenOption = nullptr;
	for (const FForgeDialogueChoice& Option : ActiveDialogue.Choices)
	{
		if (Option.ChoiceIndex == ChoiceIndex)
		{
			ChosenOption = &Option;
			break;
		}
	}

	if (ChosenOption == nullptr && ActiveDialogue.Choices.IsValidIndex(ChoiceIndex))
	{
		ChosenOption = &ActiveDialogue.Choices[ChoiceIndex];
	}

	if (ChosenOption == nullptr)
	{
		return false;
	}

	FNpcQuestRecord& Record = NpcRecords[ActiveNpcRecordIndex];
	const FString Action = ChosenOption->ActionTag;
	const EForgeDialogueTone SelectedTone = ChosenOption->Tone;
	const FString BroadcastQuestId = Record.QuestId;

	if (Action.Equals(TEXT("ACCEPT_QUEST"), ESearchCase::IgnoreCase))
	{
		Record.Stage = EInternalQuestStage::InProgress;
		ApplyAffinityFromTone(SelectedTone, 10);

		OutResultToast = FString::Printf(
			TEXT("Quest Accepted: %s -- Head to %s (or report back to %s)."),
			*Record.QuestTitle,
			*Record.ObjectiveZoneName,
			*Record.NpcName);

		CloseActiveDialogue();
		OnQuestStateChanged.Broadcast(BroadcastQuestId);
		OnProgressionUpdated.Broadcast(Progression);
		return true;
	}

	if (Action.Equals(TEXT("EXPLORE_LORE"), ESearchCase::IgnoreCase))
	{
		ApplyAffinityFromTone(SelectedTone, 5);
		ActiveDialogueBeat = 1;
		ActiveDialogue = BuildDialogueForNpc(Record, ActiveDialogueBeat);
		OutNextDialogue = ActiveDialogue;
		bOutKeepDialogueOpen = true;

		OutResultToast = FString::Printf(
			TEXT("%s shares deeper insight into %s."),
			*Record.NpcName,
			*Record.QuestTitle);

		OnProgressionUpdated.Broadcast(Progression);
		return true;
	}

	if (Action.Equals(TEXT("ADVANCE_STAGE"), ESearchCase::IgnoreCase))
	{
		Record.Stage = EInternalQuestStage::ReadyToTurnIn;
		ApplyAffinityFromTone(SelectedTone, 5);

		ActiveDialogueBeat = 0;
		ActiveDialogue = BuildDialogueForNpc(Record, ActiveDialogueBeat);
		OutNextDialogue = ActiveDialogue;
		bOutKeepDialogueOpen = true;

		OutResultToast = FString::Printf(
			TEXT("Objective Complete: %s is ready to turn in (Gold ?)!"),
			*Record.QuestTitle);

		OnQuestStateChanged.Broadcast(Record.QuestId);
		OnProgressionUpdated.Broadcast(Progression);
		return true;
	}

	if (Action.Equals(TEXT("ASK_DIRECTIONS"), ESearchCase::IgnoreCase))
	{
		OutResultToast = FString::Printf(
			TEXT("Waypoint: %s -- %s"),
			*Record.ObjectiveZoneName,
			*Record.InProgressSummary);

		CloseActiveDialogue();
		return true;
	}

	if (Action.Equals(TEXT("COMPLETE_TURNIN"), ESearchCase::IgnoreCase))
	{
		Record.Stage = EInternalQuestStage::Completed;
		ApplyAffinityFromTone(SelectedTone, 15);

		const int32 LevelsGained = AwardExperienceAndProsperity(
			Record.RewardXp,
			Record.ProsperityDelta,
			Record.LevelingPath);

		if (LevelsGained > 0)
		{
			OutResultToast = FString::Printf(
				TEXT("LEVEL UP! Lv. %d | Completed '%s' (+%d XP, Valenford Prosperity +%d -> %d)"),
				Progression.Level,
				*Record.QuestTitle,
				Record.RewardXp,
				Record.ProsperityDelta,
				Progression.ValenfordProsperity);
		}
		else
		{
			OutResultToast = FString::Printf(
				TEXT("Quest Completed: '%s' (+%d XP, Valenford Prosperity +%d -> %d)"),
				*Record.QuestTitle,
				Record.RewardXp,
				Record.ProsperityDelta,
				Progression.ValenfordProsperity);
		}

		CloseActiveDialogue();
		OnQuestStateChanged.Broadcast(BroadcastQuestId);
		OnProgressionUpdated.Broadcast(Progression);
		return true;
	}

	if (Action.Equals(TEXT("POST_QUEST_BRIEF"), ESearchCase::IgnoreCase))
	{
		ApplyAffinityFromTone(SelectedTone, 2);
		OutResultToast = FString::Printf(
			TEXT("%s: \"%s\" (Valenford Prosperity: %d | Role Ethos: %s)"),
			*Record.NpcName,
			*Record.CompletedSummary,
			Progression.ValenfordProsperity,
			*GetDominantRoleAffinity());

		CloseActiveDialogue();
		OnProgressionUpdated.Broadcast(Progression);
		return true;
	}

	// Default fallback: CLOSE_DIALOGUE
	OutResultToast = FString::Printf(TEXT("Ended conversation with %s."), *Record.NpcName);
	CloseActiveDialogue();
	return true;
}

void UForgeQuestNpcSubsystem::CloseActiveDialogue()
{
	bDialogueOpen = false;
	ActiveNpcRecordIndex = INDEX_NONE;
	ActiveDialogueBeat = 0;
	ActiveDialogue = FForgeSwtorDialogue();
}

TArray<FString> UForgeQuestNpcSubsystem::GetActiveQuestSummaries() const
{
	TArray<FString> Summaries;
	for (const FNpcQuestRecord& Record : NpcRecords)
	{
		if (Record.Stage == EInternalQuestStage::InProgress)
		{
			Summaries.Add(FString::Printf(
				TEXT("[?] %s: %s"),
				*Record.QuestTitle,
				*Record.InProgressSummary));
		}
		else if (Record.Stage == EInternalQuestStage::ReadyToTurnIn)
		{
			Summaries.Add(FString::Printf(
				TEXT("[GOLD ?] %s: %s"),
				*Record.QuestTitle,
				*Record.ReadyToTurnInSummary));
		}
	}
	return Summaries;
}

bool UForgeQuestNpcSubsystem::CompleteActiveObjectiveNearPlayer(const FVector& PlayerLocation, FString& OutToast)
{
	OutToast.Reset();

	for (FNpcQuestRecord& Record : NpcRecords)
	{
		if (Record.Stage != EInternalQuestStage::InProgress)
		{
			continue;
		}

		const double PrimaryDist2D = FVector::Dist2D(PlayerLocation, Record.ObjectiveLocation);
		const bool bInsidePrimary = (PrimaryDist2D <= static_cast<double>(Record.ObjectiveRadiusCm));

		bool bInsideSecondary = false;
		if (Record.bHasSecondaryObjectiveZone)
		{
			const double SecondaryDist2D = FVector::Dist2D(PlayerLocation, Record.SecondaryObjectiveLocation);
			bInsideSecondary = (SecondaryDist2D <= static_cast<double>(Record.SecondaryObjectiveRadiusCm));
		}

		if (bInsidePrimary || bInsideSecondary)
		{
			Record.Stage = EInternalQuestStage::ReadyToTurnIn;
			OutToast = Record.ObjectiveCompletionToast;

			UE_LOG(LogForgeBridge, Log, TEXT("Field objective completed for %s (%s) -> ReadyToTurnIn (Gold ?)."),
				*Record.QuestId,
				*Record.NpcName);

			OnQuestStateChanged.Broadcast(Record.QuestId);
			return true;
		}
	}

	return false;
}

FString UForgeQuestNpcSubsystem::GetDominantRoleAffinity() const
{
	if (Progression.TankAffinity == 0 && Progression.DpsAffinity == 0 && Progression.HealsAffinity == 0)
	{
		return TEXT("Balanced");
	}

	if (Progression.TankAffinity >= Progression.DpsAffinity && Progression.TankAffinity >= Progression.HealsAffinity)
	{
		return TEXT("Tank");
	}
	if (Progression.DpsAffinity >= Progression.TankAffinity && Progression.DpsAffinity >= Progression.HealsAffinity)
	{
		return TEXT("DPS");
	}
	return TEXT("Heals");
}

int32 UForgeQuestNpcSubsystem::GetCompletedQuestCount() const
{
	int32 Count = 0;
	for (const FNpcQuestRecord& Record : NpcRecords)
	{
		if (Record.Stage == EInternalQuestStage::Completed)
		{
			++Count;
		}
	}
	return Count;
}

int32 UForgeQuestNpcSubsystem::FindNpcRecordIndexById(const FString& InNpcId) const
{
	const FString Trimmed = InNpcId.TrimStartAndEnd();
	if (Trimmed.IsEmpty())
	{
		return INDEX_NONE;
	}

	for (int32 Index = 0; Index < NpcRecords.Num(); ++Index)
	{
		const FNpcQuestRecord& Record = NpcRecords[Index];
		if (Record.NpcId.Equals(Trimmed, ESearchCase::IgnoreCase)
			|| Record.NpcName.Equals(Trimmed, ESearchCase::IgnoreCase)
			|| Record.ExpectedActorLabel.Equals(Trimmed, ESearchCase::IgnoreCase))
		{
			return Index;
		}
	}

	return INDEX_NONE;
}

void UForgeQuestNpcSubsystem::ApplyAffinityFromTone(EForgeDialogueTone Tone, int32 Points)
{
	const int32 SafePoints = FMath::Max(Points, 0);
	switch (Tone)
	{
	case EForgeDialogueTone::VanguardNoble:
		Progression.TankAffinity += SafePoints;
		break;
	case EForgeDialogueTone::BoldTactical:
		Progression.DpsAffinity += SafePoints;
		break;
	case EForgeDialogueTone::CompassionateArcane:
		Progression.HealsAffinity += SafePoints;
		break;
	default:
		break;
	}
}

int32 UForgeQuestNpcSubsystem::AwardExperienceAndProsperity(int32 XpAmount, int32 ProsperityDelta, EForgeLevelingPath PathKind)
{
	const int32 SafeXp = FMath::Max(XpAmount, 0);
	const int32 SafeProsperity = FMath::Max(ProsperityDelta, 0);

	Progression.ValenfordProsperity += SafeProsperity;
	Progression.TotalXp += SafeXp;

	for (FForgeLevelingPathInfo& PathInfo : LevelingPaths)
	{
		if (PathInfo.PathKind == PathKind)
		{
			PathInfo.XpEarnedOnPath += SafeXp;
			break;
		}
	}

	int32 LevelsGained = 0;
	if (Progression.Level < GMaxVeldrisLevel)
	{
		Progression.CurrentLevelXp += SafeXp;
		while (Progression.Level < GMaxVeldrisLevel && Progression.CurrentLevelXp >= Progression.NextLevelXp)
		{
			Progression.CurrentLevelXp -= Progression.NextLevelXp;
			Progression.Level += 1;
			++LevelsGained;
			Progression.NextLevelXp = ComputeXpRequiredForLevel(Progression.Level);
		}
	}

	if (Progression.Level >= GMaxVeldrisLevel)
	{
		Progression.Level = GMaxVeldrisLevel;
		Progression.NextLevelXp = ComputeXpRequiredForLevel(GMaxVeldrisLevel);
		Progression.CurrentLevelXp = Progression.NextLevelXp;
	}

	return LevelsGained;
}

int32 UForgeQuestNpcSubsystem::ComputeXpRequiredForLevel(int32 CurrentLevel)
{
	const int32 ClampedLevel = FMath::Clamp(CurrentLevel, 1, GMaxVeldrisLevel);
	const int32 ZeroBased = ClampedLevel - 1;
	return 500 + (ZeroBased * 250) + (ZeroBased * ZeroBased * 15);
}

FForgeSwtorDialogue UForgeQuestNpcSubsystem::BuildDialogueForNpc(const FNpcQuestRecord& Record, int32 BeatIndex) const
{
	FForgeSwtorDialogue Dialogue;
	Dialogue.NpcId = Record.NpcId;
	Dialogue.NpcName = Record.NpcName;
	Dialogue.NpcTitle = Record.NpcTitle;
	Dialogue.QuestId = Record.QuestId;
	Dialogue.QuestTitle = Record.QuestTitle;

	// ---- 1. Captain Elara ----
	if (Record.NpcId.Equals(TEXT("captain_elara"), ESearchCase::IgnoreCase))
	{
		if (Record.Stage == EInternalQuestStage::Available)
		{
			if (BeatIndex == 0)
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Well met at the West Gate, traveler. Spring melt tore the Old River Bridge apart, and Highspire supply wagons are stranded beyond the pines. "
					"If we rally the Watch and mark fresh Scots Pine beams in the Timber Forest, Valenford will thrive again.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("I will hold the line and secure the timbers."),
					TEXT("Valenford's people come first. I'll inspect the Timber Forest and shield your work crews."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("Point me to the forest -- I move fast."),
					TEXT("Give me the survey coordinates. I'll clear the timber road and have those bridge beams tagged before dusk."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("How has the collapse affected the townsfolk?"),
					TEXT("Before I depart, tell me how the families and healers in the valley are holding up."),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("EXPLORE_LORE")));
			}
			else
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Every cartload we restore lifts Valenford's Prosperity -- merchants reopen stalls, lanterns burn brighter along the Royal Road, "
					"and our Watch recruits gain shelter. Every choice you make leaves a mark on this living town.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("I will restore the bridge for Valenford."),
					TEXT("Then no one in this valley will be left stranded. Count on my aid, Captain."),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("The Watch has my shield. Consider it done."),
					TEXT("Valenford stands unbroken. I'm heading for the Western Timber Forest now."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("I'll return once I've surveyed the plaza."),
					TEXT("Let me orient myself in Valenford first, Captain. I'll be back shortly."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("CLOSE_DIALOGUE")));
			}
		}
		else if (Record.Stage == EInternalQuestStage::InProgress)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"Have you reached the Western Timber Forest clearing yet? Look for the felled Scots Pine stumps just south of the West Archway.");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("I've rallied the West Gate Watch and cleared the approach."),
				TEXT("The perimeter is secure and your logging crews have a safe lane to haul the beams."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Marked the timber trail -- ready to report in."),
				TEXT("Scouted the ridge and signaled the lumberjacks. The bridge beams are ready for transport."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Remind me where the Timber Forest clearing lies."),
				TEXT("Point me back toward the Scots Pine clearings and I'll inspect them firsthand."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("ASK_DIRECTIONS")));
		}
		else if (Record.Stage == EInternalQuestStage::ReadyToTurnIn)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"Outstanding work! The lumberjacks are already hauling seasoned pine to the Old River Bridge, and cheers are echoing across Valenford Plaza. "
				"How should we direct the Watch's gratitude?");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("Fortify the gatehouse and train new sentries."),
				TEXT("Put the surplus into our walls and watchmen. A strong shield keeps the frontier safe."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Push our patrols out toward Highspire Road."),
				TEXT("Take the initiative -- keep the Royal Road clear of raiders so caravans never stall again."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Share provisions with the plaza's artisans and travelers."),
				TEXT("Open the granaries and warm the hearths. Prosperity belongs to every soul in Valenford."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("COMPLETE_TURNIN")));
		}
		else
		{
			Dialogue.NpcSpokenLine = FString::Printf(
				TEXT("The Old River Bridge stands proud again, and Valenford's Prosperity has risen to %d! "
					"Highspire Citadel itself is taking notice of your Living Town Campaign."),
				Progression.ValenfordProsperity);
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("How fares the frontier watch?"),
				TEXT("Keep me apprised of any threats along the Royal Road, Captain."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Any other leads for a rising vanguard?"),
				TEXT("I'll check with Torin, Maelis, and Varen to push further toward Level 60."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Stay safe out here, Captain."),
				TEXT("May golden light watch over Valenford's gates."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("CLOSE_DIALOGUE")));
		}
		return Dialogue;
	}

	// ---- 2. Blacksmith Torin ----
	if (Record.NpcId.Equals(TEXT("blacksmith_torin"), ESearchCase::IgnoreCase))
	{
		if (Record.Stage == EInternalQuestStage::Available)
		{
			if (BeatIndex == 0)
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Hear that anvil ring cold? Our Ironhollow Ore Cart snapped an axle up at the northeastern Ore Outcrop! "
					"In Veldris, a master Miner, Blacksmith, or Lumberjack can climb all the way from Level 1 to Level 60 through pure craft and trade.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("I'll haul that iron back myself."),
					TEXT("No wagon stays stranded on my watch. I'll march up to Ironhollow and brace the axle."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("I'll strike the veins and reinforce your forge."),
					TEXT("Good steel wins battles. I'll head to Ironhollow Ore Outcrop and get your furnace roaring."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("Tell me about the 1-60 Artisan Frontier path."),
					TEXT("Can an artisan truly forge a legend to Level 60 without living by the sword?"),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("EXPLORE_LORE")));
			}
			else
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Aye! Mining volcanic iron at Ironhollow, felling Scots Pine in the Lumberjack Forest, and tempering masterwork gear at Valenford's Forge "
					"grant full Lv. 1-60 XP, guild contracts, and town prosperity -- equal to any dungeon delve.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("Sign me up for the Artisan Frontier."),
					TEXT("Craft that sustains a community is noble work. I'll recover the Ironhollow ore cart."),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("I'll temper Valenford's armor myself."),
					TEXT("Point me toward the Ironhollow trailhead brazier -- I'm on my way."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("I'll stop by the forge later."),
					TEXT("Keep the coals warm, Torin. I'll return shortly."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("CLOSE_DIALOGUE")));
			}
		}
		else if (Record.Stage == EInternalQuestStage::InProgress)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"The Ironhollow Ore Outcrop lies northeast of the plaza past the glowing trailhead brazier. Any word on our volcanic iron cart?");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("I've braced the cart and escorted the ore bearers."),
				TEXT("The cart's rolling down the ridge now -- your forge reinforcements are on site."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Cracked a rich volcanic seam and logged the load."),
				TEXT("Pure Ironhollow ore, ready for smelting. Let's fire the bellows."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Where is the Ironhollow trailhead again?"),
				TEXT("Give me the bearings to the northeastern mining cove."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("ASK_DIRECTIONS")));
		}
		else if (Record.Stage == EInternalQuestStage::ReadyToTurnIn)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"By the First Anvil, look at the luster on this Ironhollow ore! Valenford's Forge is back at full heat. "
				"What shall we strike first from this shipment?");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("Tower shields and bridge ironwork."),
				TEXT("Temper heavy iron clasps for the bridge and shields for the gate guard."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Frontier blades and miner's pickaxes."),
				TEXT("Forge keen steel for scouts and reinforced picks for every Ironhollow miner."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Lantern frames, tools, and hearth fittings."),
				TEXT("Outfit the healers, carpenters, and tavern hearth so the whole plaza thrives."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("COMPLETE_TURNIN")));
		}
		else
		{
			Dialogue.NpcSpokenLine = TEXT(
				"The forge fire hasn't burned this bright in ten winters! Remember: Mining, Blacksmithing, and Lumberjacking can carry you all the way to Level 60.");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("How is the Ironhollow supply holding?"),
				TEXT("Glad to see the Artisan Forge Hall humming again, Torin."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Keep forging stronger steel."),
				TEXT("I'll bring back rarer veins as I explore deeper into Veldris."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Farewell, Master Smith."),
				TEXT("May your hammer strike true."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("CLOSE_DIALOGUE")));
		}
		return Dialogue;
	}

	// ---- 3. Chronicler Maelis ----
	if (Record.NpcId.Equals(TEXT("chronicler_maelis"), ESearchCase::IgnoreCase))
	{
		if (Record.Stage == EInternalQuestStage::Available)
		{
			if (BeatIndex == 0)
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Peace upon you beside Lord Vaelor's Monument. Five thousand years of Veldris history echo down this road to Highspire Citadel -- "
					"preserved across 46 collectible ten-page Lore Books and Four Equal Paths to Level 60.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("I will walk the path of the Stalwart Vanguard."),
					TEXT("History remembers those who stood firm. I'll attune the Guild Hall Archive Waystone."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("Chart the wilds and dungeons -- I seek battle."),
					TEXT("Show me the Four Paths to Sixty and the Highspire echoes. I'll attune the Waystone."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("Tell me of the 46 Lore Books & Four Paths."),
					TEXT("I wish to study the 5,000-Year Archive and understand every calling before I choose."),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("EXPLORE_LORE")));
			}
			else
			{
				Dialogue.NpcSpokenLine = TEXT(
					"Four paths lead equally to Level 60: Living Town Campaigns, Wilderness Grind & Dungeons, the Artisan Trade Frontier, "
					"and Contested Border PvP & Tavern ELO. Scattered across Veldris lie 46 ten-page Lore Books chronicling every age since the First Oath.");
				Dialogue.Choices.Add(MakeChoice(
					0,
					TEXT("I will preserve the Archive and walk my path."),
					TEXT("Knowledge heals what war divides. I'll cross Valenford Plaza to attune the Guild Hall Waystone."),
					EForgeDialogueTone::CompassionateArcane,
					TEXT("[Heals]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					1,
					TEXT("I swear to guard the 5,000-Year Legacy."),
					TEXT("Count me among the Archive's protectors. I'll attune the Waystone now."),
					EForgeDialogueTone::VanguardNoble,
					TEXT("[Tank]"),
					TEXT("ACCEPT_QUEST")));
				Dialogue.Choices.Add(MakeChoice(
					2,
					TEXT("I need a moment to reflect."),
					TEXT("Thank you, Chronicler. I'll return once I've explored the monument."),
					EForgeDialogueTone::BoldTactical,
					TEXT("[DPS]"),
					TEXT("CLOSE_DIALOGUE")));
			}
		}
		else if (Record.Stage == EInternalQuestStage::InProgress)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"Step north across Valenford Plaza to the Guild Hall of the Dawn steps to attune the Archive Waystone and record your calling.");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("I have sworn the Oath of the Shield at the Plaza."),
				TEXT("The Archive resonates with the Vanguard's resolve. Let us record the chronicle."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("I have traced the Highspire ley-lines across the square."),
				TEXT("The Four Paths to Sixty are clear before me. Ready to bind the Codex."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("ADVANCE_STAGE")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("Where is the Guild Hall of the Dawn?"),
				TEXT("Guide me toward the Archive Waystone on the northern terrace."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("ASK_DIRECTIONS")));
		}
		else if (Record.Stage == EInternalQuestStage::ReadyToTurnIn)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"The Archive Waystone sings! Your name is now inscribed beside the 46 Chronicles of Veldris. "
				"Which pillar of the Trinity calls loudest to your spirit?");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("The Unbroken Bulwark -- Defender of Allies."),
				TEXT("Inscribe my name under the Vanguard's Shield. I'll stand between danger and the innocent."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("The Decisive Blade -- Breaker of Sieges."),
				TEXT("Inscribe my name under the Vanguard's Edge. I'll shatter every threat in Veldris."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("COMPLETE_TURNIN")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("The Mending Flame -- Keeper of Life & Lore."),
				TEXT("Inscribe my name under the Arcane Mender. I'll sustain allies and recover all 46 Lore Books."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("COMPLETE_TURNIN")));
		}
		else
		{
			Dialogue.NpcSpokenLine = FString::Printf(
				TEXT("Your chronicle shines in the 5,000-Year Archive (Dominant Ethos: %s). "
					"Seek out all 46 ten-page Lore Books across Veldris as you journey toward Level 60!"),
				*GetDominantRoleAffinity());
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("Review the Four Paths to Sixty."),
				TEXT("Remind me of the opportunities open across Veldris."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("How many Lore Books await discovery?"),
				TEXT("Forty-six ten-page volumes hidden from Valenford to Highspire -- I'll find them all."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("POST_QUEST_BRIEF")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("May the Archive endure, Maelis."),
				TEXT("Walk in the light of the First Oath."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("CLOSE_DIALOGUE")));
		}
		return Dialogue;
	}

	// ---- 4. Sentinel Varen ----
	if (Record.Stage == EInternalQuestStage::Available)
	{
		if (BeatIndex == 0)
		{
			Dialogue.NpcSpokenLine = TEXT(
				"Hail at the East Archway, challenger! Past this gate lies the sunlit Royal Road to Highspire Citadel -- and back south sits the Gilded Stag Tavern, "
				"where every contender begins at the Five-Thousandth Mark (5000 ELO) to earn prestige skins and Border Skirmish honors.");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("I'll patrol to Highspire Gate and test my steel."),
				TEXT("A disciplined frontier needs strong sentinels. I'll march to Highspire Gate and log the patrol."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("ACCEPT_QUEST")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("Put my name on the 5000 ELO ledger right now."),
				TEXT("Competitive tavern matches and border skirmishes? That's my proving ground. I'm in!"),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("ACCEPT_QUEST")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("How does the 5000-Start ELO system work?"),
				TEXT("Tell me how Tavern Mini-Games and rating-unlocked skins reward skillful play."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("EXPLORE_LORE")));
		}
		else
		{
			Dialogue.NpcSpokenLine = TEXT(
				"Every hero enters the Gilded Stag Tavern circuit at 5000 ELO -- no pay-to-win shortcuts, pure mastery! "
				"Climb the ladder in Tavern Mini-Games or Highspire Border Skirmishes to unlock ceremonial armor skins, titles, and full Lv. 1-60 XP.");
			Dialogue.Choices.Add(MakeChoice(
				0,
				TEXT("A fair proving ground -- sign me up!"),
				TEXT("Skill and sportsmanship above all. I'll log my marshal mark at Highspire Gate or the Tavern."),
				EForgeDialogueTone::CompassionateArcane,
				TEXT("[Heals]"),
				TEXT("ACCEPT_QUEST")));
			Dialogue.Choices.Add(MakeChoice(
				1,
				TEXT("I'll defend the Highspire border approach."),
				TEXT("Consider the East Road secured. I'll report back once I've reached Highspire Gate."),
				EForgeDialogueTone::VanguardNoble,
				TEXT("[Tank]"),
				TEXT("ACCEPT_QUEST")));
			Dialogue.Choices.Add(MakeChoice(
				2,
				TEXT("I'll register after exploring Valenford."),
				TEXT("Hold my spot on the 5000-Start ledger, Marshal. I'll return soon."),
				EForgeDialogueTone::BoldTactical,
				TEXT("[DPS]"),
				TEXT("CLOSE_DIALOGUE")));
		}
	}
	else if (Record.Stage == EInternalQuestStage::InProgress)
	{
		Dialogue.NpcSpokenLine = TEXT(
			"March east down the Royal Road to Highspire Citadel Gate -- or visit the Gilded Stag Tavern Terrace south of the plaza -- to log your 5000-Start Marshal Seal.");
		Dialogue.Choices.Add(MakeChoice(
			0,
			TEXT("Border patrol complete -- Highspire approach is clear."),
			TEXT("I've inspected the flank walls and checked in with the road pickets."),
			EForgeDialogueTone::VanguardNoble,
			TEXT("[Tank]"),
			TEXT("ADVANCE_STAGE")));
		Dialogue.Choices.Add(MakeChoice(
			1,
			TEXT("Tavern ledger signed -- ready for competitive play!"),
			TEXT("My 5000 ELO mark is inked and I'm ready to claim my first rating honors."),
			EForgeDialogueTone::BoldTactical,
			TEXT("[DPS]"),
			TEXT("ADVANCE_STAGE")));
		Dialogue.Choices.Add(MakeChoice(
			2,
			TEXT("Point me toward Highspire Gate or the Tavern."),
			TEXT("Give me the bearings so I can scout the road firsthand."),
			EForgeDialogueTone::CompassionateArcane,
			TEXT("[Heals]"),
			TEXT("ASK_DIRECTIONS")));
	}
	else if (Record.Stage == EInternalQuestStage::ReadyToTurnIn)
	{
		Dialogue.NpcSpokenLine = TEXT(
			"Well fought and well marched! Your name is now officially seated at the Five-Thousandth Mark (5000 ELO) for Tavern Mini-Games and Highspire Border Skirmishes. "
			"How will you make your reputation?");
		Dialogue.Choices.Add(MakeChoice(
			0,
			TEXT("As an immovable anchor in team skirmishes."),
			TEXT("Hold the objective, protect the backline, and wear the Warden's ELO crest with pride."),
			EForgeDialogueTone::VanguardNoble,
			TEXT("[Tank]"),
			TEXT("COMPLETE_TURNIN")));
		Dialogue.Choices.Add(MakeChoice(
			1,
			TEXT("By climbing the 5000+ ELO ladder to Grandmaster."),
			TEXT("Every duel and Tavern match is a step toward the mythic rating-unlocked skins."),
			EForgeDialogueTone::BoldTactical,
			TEXT("[DPS]"),
			TEXT("COMPLETE_TURNIN")));
		Dialogue.Choices.Add(MakeChoice(
			2,
			TEXT("By keeping allies standing in every border clash."),
			TEXT("A decisive mend turns the tide of any skirmish or Olympiad match."),
			EForgeDialogueTone::CompassionateArcane,
			TEXT("[Heals]"),
			TEXT("COMPLETE_TURNIN")));
	}
	else
	{
		Dialogue.NpcSpokenLine = TEXT(
			"Your Marshal Seal is stamped at 5000 ELO! Challenge rivals in the Gilded Stag Tavern or rally squads outside Highspire Gate for rating-unlocked skins.");
		Dialogue.Choices.Add(MakeChoice(
			0,
			TEXT("Any skirmishes reported along Highspire?"),
			TEXT("Keep me posted if the border needs an anchor, Marshal."),
			EForgeDialogueTone::VanguardNoble,
			TEXT("[Tank]"),
			TEXT("POST_QUEST_BRIEF")));
		Dialogue.Choices.Add(MakeChoice(
			1,
			TEXT("I'll see you at the Tavern ELO tables."),
			TEXT("Time to push past the 5,000th mark!"),
			EForgeDialogueTone::BoldTactical,
			TEXT("[DPS]"),
			TEXT("POST_QUEST_BRIEF")));
		Dialogue.Choices.Add(MakeChoice(
			2,
			TEXT("Clear roads, Sentinel Varen."),
			TEXT("Until the next match, Marshal."),
			EForgeDialogueTone::CompassionateArcane,
			TEXT("[Heals]"),
			TEXT("CLOSE_DIALOGUE")));
	}

	return Dialogue;
}
