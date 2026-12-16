// Copyright Veldris Open Forge. MIT License.

#include "ForgeAudioSubsystem.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonValue.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

void UForgeAudioSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);

	CurrentRegion = EForgeMusicRegion::ValenfordSafeTown;
	TavernAudioMode = EForgeTavernAudioMode::AcousticBard;
	CombatAudioMode = EForgeCombatAudioMode::SeamlessLayered;
	bIsInTavern = false;
	CurrentBalladTitle.Reset();
	bIsInCombat = false;
	bIsPvpFlagged = false;
	CurrentCombatIntensity = 0.0f;
	StemInterpSpeed = 1.75f;

	RecalculateTargetStems();
	CurrentStems = TargetStems;

	if (!TickerHandle.IsValid())
	{
		TickerHandle = FTSTicker::GetCoreTicker().AddTicker(
			FTickerDelegate::CreateUObject(this, &UForgeAudioSubsystem::HandleTick),
			0.0f);
	}

	UE_LOG(LogForgeBridge, Log, TEXT("ForgeAudioSubsystem initialized (Region=ValenfordSafeTown)."));
}

void UForgeAudioSubsystem::Deinitialize()
{
	if (TickerHandle.IsValid())
	{
		FTSTicker::RemoveTicker(TickerHandle);
		TickerHandle.Reset();
	}

	Super::Deinitialize();
}

void UForgeAudioSubsystem::SetMusicRegion(EForgeMusicRegion NewRegion)
{
	const EForgeMusicRegion PreviousRegion = CurrentRegion;
	if (PreviousRegion == NewRegion)
	{
		return;
	}

	CurrentRegion = NewRegion;
	RecalculateTargetStems();

	UE_LOG(LogForgeBridge, Log, TEXT("Adaptive audio region transition: %d -> %d"),
		static_cast<int32>(PreviousRegion), static_cast<int32>(NewRegion));
	OnMusicRegionChanged.Broadcast(PreviousRegion, NewRegion);
}

void UForgeAudioSubsystem::SetTavernState(bool bInTavern, const FString& ActiveBalladTitle)
{
	const FString SanitizedTitle = bInTavern ? ActiveBalladTitle : FString();
	const bool bChanged = (bIsInTavern != bInTavern) || (CurrentBalladTitle != SanitizedTitle);

	bIsInTavern = bInTavern;
	CurrentBalladTitle = SanitizedTitle;
	RecalculateTargetStems();

	if (bChanged)
	{
		UE_LOG(LogForgeBridge, Log, TEXT("Tavern audio state updated (InTavern=%s, Ballad='%s')."),
			bIsInTavern ? TEXT("true") : TEXT("false"),
			*CurrentBalladTitle);
		OnBardBalladChanged.Broadcast(bIsInTavern, CurrentBalladTitle);
	}
}

void UForgeAudioSubsystem::SetCombatState(bool bInCombat, bool bPvpFlagged, float CombatIntensity)
{
	const float SanitizedIntensity = (bInCombat && FMath::IsFinite(CombatIntensity))
		? FMath::Clamp(CombatIntensity, 0.0f, 1.0f)
		: 0.0f;

	bIsInCombat = bInCombat;
	bIsPvpFlagged = bPvpFlagged;
	CurrentCombatIntensity = SanitizedIntensity;
	RecalculateTargetStems();
}

void UForgeAudioSubsystem::SetTavernAudioMode(EForgeTavernAudioMode NewMode)
{
	if (TavernAudioMode == NewMode)
	{
		return;
	}

	TavernAudioMode = NewMode;
	RecalculateTargetStems();
}

void UForgeAudioSubsystem::SetCombatAudioMode(EForgeCombatAudioMode NewMode)
{
	if (CombatAudioMode == NewMode)
	{
		return;
	}

	CombatAudioMode = NewMode;
	RecalculateTargetStems();
}

void UForgeAudioSubsystem::SetStemCrossfadeSpeed(float NewInterpSpeed)
{
	if (!FMath::IsFinite(NewInterpSpeed))
	{
		return;
	}

	StemInterpSpeed = FMath::Clamp(NewInterpSpeed, 0.1f, 20.0f);
}

FString UForgeAudioSubsystem::ResolveScoreManifestPath()
{
	// Cross-platform candidate paths covering repo root, Content/-relative, and packaged Data/ layouts.
	const TArray<FString> Candidates = {
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("audio"), TEXT("veldris_score_manifest.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("audio"), TEXT("veldris_score_manifest.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("audio"), TEXT("veldris_score_manifest.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), TEXT("veldris_score_manifest.json")))
	};

	for (const FString& CandidatePath : Candidates)
	{
		if (FPaths::FileExists(CandidatePath))
		{
			return CandidatePath;
		}
	}

	return Candidates[0];
}

bool UForgeAudioSubsystem::LoadScoreManifestJson(FString& OutJson) const
{
	OutJson.Reset();

	const FString ManifestPath = ResolveScoreManifestPath();
	if (!FPaths::FileExists(ManifestPath))
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Score manifest JSON not found at: %s"), *ManifestPath);
		return false;
	}

	FString LoadedText;
	if (!FFileHelper::LoadFileToString(LoadedText, *ManifestPath))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to read score manifest JSON file: %s"), *ManifestPath);
		return false;
	}

	TSharedPtr<FJsonValue> RootValue;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(LoadedText);
	if (!FJsonSerializer::Deserialize(Reader, RootValue) || !RootValue.IsValid())
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Invalid JSON syntax in score manifest file: %s"), *ManifestPath);
		return false;
	}

	OutJson = MoveTemp(LoadedText);
	UE_LOG(LogForgeBridge, Log, TEXT("Loaded Veldris score manifest JSON (%d chars) from %s"), OutJson.Len(), *ManifestPath);
	return true;
}

bool UForgeAudioSubsystem::HandleTick(float DeltaTime)
{
	if (!FMath::IsFinite(DeltaTime) || DeltaTime <= 0.0f)
	{
		return true;
	}

	// Cap large frame spikes (e.g. window drag or alt-tab) so stems never jump abruptly.
	const float SafeDelta = FMath::Clamp(DeltaTime, 0.0f, 0.25f);
	const float EffectiveInterpSpeed = (bIsInCombat && CurrentCombatIntensity > 0.0f)
		? FMath::Max(StemInterpSpeed, 2.5f)
		: StemInterpSpeed;

	if (CurrentStems.NearlyEquals(TargetStems, 1.0e-4f))
	{
		if (!CurrentStems.NearlyEquals(TargetStems, 0.0f))
		{
			CurrentStems = TargetStems;
			OnStemWeightsUpdated.Broadcast(CurrentStems);
		}
		return true;
	}

	const FForgeStemWeights PreviousStems = CurrentStems;
	CurrentStems.AmbientPad = FMath::FInterpTo(CurrentStems.AmbientPad, TargetStems.AmbientPad, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.StringsMelody = FMath::FInterpTo(CurrentStems.StringsMelody, TargetStems.StringsMelody, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.WoodwindFolk = FMath::FInterpTo(CurrentStems.WoodwindFolk, TargetStems.WoodwindFolk, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.BrassHeroic = FMath::FInterpTo(CurrentStems.BrassHeroic, TargetStems.BrassHeroic, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.WarPercussion = FMath::FInterpTo(CurrentStems.WarPercussion, TargetStems.WarPercussion, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.TavernBardAcoustic = FMath::FInterpTo(CurrentStems.TavernBardAcoustic, TargetStems.TavernBardAcoustic, SafeDelta, EffectiveInterpSpeed);
	CurrentStems.ClampAll();

	if (CurrentStems.NearlyEquals(TargetStems, 1.0e-4f))
	{
		CurrentStems = TargetStems;
	}

	if (!CurrentStems.NearlyEquals(PreviousStems, 1.0e-5f))
	{
		OnStemWeightsUpdated.Broadcast(CurrentStems);
	}

	return true;
}

FForgeStemWeights UForgeAudioSubsystem::ComputeBaseStemsForRegion(EForgeMusicRegion Region)
{
	FForgeStemWeights Stems;

	switch (Region)
	{
	case EForgeMusicRegion::ValenfordSafeTown:
		Stems.AmbientPad = 0.35f;
		Stems.StringsMelody = 0.70f;
		Stems.WoodwindFolk = 0.65f;
		Stems.BrassHeroic = 0.10f;
		Stems.WarPercussion = 0.0f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::HighspireCastle:
		Stems.AmbientPad = 0.40f;
		Stems.StringsMelody = 0.75f;
		Stems.WoodwindFolk = 0.20f;
		Stems.BrassHeroic = 0.65f;
		Stems.WarPercussion = 0.10f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::DurnwickIronhollow:
		Stems.AmbientPad = 0.55f;
		Stems.StringsMelody = 0.35f;
		Stems.WoodwindFolk = 0.25f;
		Stems.BrassHeroic = 0.45f;
		Stems.WarPercussion = 0.25f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::LumberjackConiferForest:
		Stems.AmbientPad = 0.50f;
		Stems.StringsMelody = 0.45f;
		Stems.WoodwindFolk = 0.80f;
		Stems.BrassHeroic = 0.05f;
		Stems.WarPercussion = 0.0f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::WildernessDay:
		Stems.AmbientPad = 0.45f;
		Stems.StringsMelody = 0.60f;
		Stems.WoodwindFolk = 0.55f;
		Stems.BrassHeroic = 0.15f;
		Stems.WarPercussion = 0.0f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::WildernessNight:
		Stems.AmbientPad = 0.75f;
		Stems.StringsMelody = 0.40f;
		Stems.WoodwindFolk = 0.20f;
		Stems.BrassHeroic = 0.0f;
		Stems.WarPercussion = 0.0f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::DeepMine:
		Stems.AmbientPad = 0.85f;
		Stems.StringsMelody = 0.20f;
		Stems.WoodwindFolk = 0.05f;
		Stems.BrassHeroic = 0.0f;
		Stems.WarPercussion = 0.15f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::TavernInterior:
		Stems.AmbientPad = 0.15f;
		Stems.StringsMelody = 0.25f;
		Stems.WoodwindFolk = 0.45f;
		Stems.BrassHeroic = 0.0f;
		Stems.WarPercussion = 0.0f;
		Stems.TavernBardAcoustic = 0.90f;
		break;

	case EForgeMusicRegion::SiegeBattleground:
		Stems.AmbientPad = 0.30f;
		Stems.StringsMelody = 0.55f;
		Stems.WoodwindFolk = 0.0f;
		Stems.BrassHeroic = 0.90f;
		Stems.WarPercussion = 0.95f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	case EForgeMusicRegion::OlympiadArena:
		Stems.AmbientPad = 0.25f;
		Stems.StringsMelody = 0.65f;
		Stems.WoodwindFolk = 0.0f;
		Stems.BrassHeroic = 0.85f;
		Stems.WarPercussion = 0.75f;
		Stems.TavernBardAcoustic = 0.0f;
		break;

	default:
		Stems.AmbientPad = 0.40f;
		Stems.StringsMelody = 0.50f;
		break;
	}

	Stems.ClampAll();
	return Stems;
}

void UForgeAudioSubsystem::RecalculateTargetStems()
{
	FForgeStemWeights Resolved = ComputeBaseStemsForRegion(CurrentRegion);

	// Apply tavern interior overlay (either explicit SetTavernState or TavernInterior region).
	const bool bApplyTavernMix = bIsInTavern || (CurrentRegion == EForgeMusicRegion::TavernInterior);
	if (bApplyTavernMix)
	{
		if (TavernAudioMode == EForgeTavernAudioMode::AcousticBard)
		{
			Resolved.AmbientPad *= 0.20f;
			Resolved.StringsMelody *= 0.15f;
			Resolved.WoodwindFolk = FMath::Max(Resolved.WoodwindFolk * 0.55f, 0.35f);
			Resolved.BrassHeroic = 0.0f;
			Resolved.WarPercussion = 0.0f;
			Resolved.TavernBardAcoustic = 1.0f;
		}
		else
		{
			Resolved.AmbientPad = 0.30f;
			Resolved.StringsMelody = 0.50f;
			Resolved.WoodwindFolk = 0.55f;
			Resolved.BrassHeroic = 0.0f;
			Resolved.WarPercussion = 0.0f;
			Resolved.TavernBardAcoustic = 0.45f;
		}
	}

	// Apply combat layering or dedicated combat crossfade without hard cuts.
	if (bIsInCombat && CurrentCombatIntensity > 0.0f)
	{
		const float PvpEscalation = bIsPvpFlagged ? 0.20f : 0.0f;
		const float EffectiveIntensity = FMath::Clamp(CurrentCombatIntensity + PvpEscalation, 0.0f, 1.0f);

		if (CombatAudioMode == EForgeCombatAudioMode::SeamlessLayered)
		{
			Resolved.TavernBardAcoustic *= (1.0f - (0.85f * EffectiveIntensity));
			Resolved.WoodwindFolk *= (1.0f - (0.50f * EffectiveIntensity));
			Resolved.StringsMelody = FMath::Lerp(Resolved.StringsMelody, FMath::Max(Resolved.StringsMelody, 0.80f), EffectiveIntensity);
			Resolved.BrassHeroic = FMath::Max(Resolved.BrassHeroic, FMath::Lerp(0.25f, 0.95f, EffectiveIntensity));
			Resolved.WarPercussion = FMath::Max(Resolved.WarPercussion, FMath::Lerp(0.30f, 1.0f, EffectiveIntensity));
		}
		else
		{
			Resolved.AmbientPad = FMath::Lerp(Resolved.AmbientPad, 0.20f, EffectiveIntensity);
			Resolved.WoodwindFolk = FMath::Lerp(Resolved.WoodwindFolk, 0.0f, EffectiveIntensity);
			Resolved.TavernBardAcoustic = FMath::Lerp(Resolved.TavernBardAcoustic, 0.0f, EffectiveIntensity);
			Resolved.StringsMelody = FMath::Lerp(Resolved.StringsMelody, 0.70f, EffectiveIntensity);
			Resolved.BrassHeroic = FMath::Lerp(Resolved.BrassHeroic, bIsPvpFlagged ? 1.0f : 0.90f, EffectiveIntensity);
			Resolved.WarPercussion = FMath::Lerp(Resolved.WarPercussion, 1.0f, EffectiveIntensity);
		}
	}

	Resolved.ClampAll();
	TargetStems = Resolved;
}
