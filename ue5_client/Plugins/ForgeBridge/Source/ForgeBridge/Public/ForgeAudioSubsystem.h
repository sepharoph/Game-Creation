// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Containers/Ticker.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "ForgeAudioSubsystem.generated.h"

/** Adaptive music regions across the continent of Veldris. */
UENUM(BlueprintType)
enum class EForgeMusicRegion : uint8
{
	ValenfordSafeTown       = 0 UMETA(DisplayName = "Valenford Safe Town"),
	HighspireCastle         = 1 UMETA(DisplayName = "Highspire Castle"),
	DurnwickIronhollow      = 2 UMETA(DisplayName = "Durnwick & Ironhollow"),
	LumberjackConiferForest = 3 UMETA(DisplayName = "Lumberjack Conifer Forest"),
	WildernessDay           = 4 UMETA(DisplayName = "Wilderness (Day)"),
	WildernessNight         = 5 UMETA(DisplayName = "Wilderness (Night)"),
	DeepMine                = 6 UMETA(DisplayName = "Deep Mine"),
	TavernInterior          = 7 UMETA(DisplayName = "Tavern Interior"),
	SiegeBattleground       = 8 UMETA(DisplayName = "Siege Battleground"),
	OlympiadArena           = 9 UMETA(DisplayName = "Olympiad Arena")
};

/** Player-selectable tavern ambience style (acoustic bard solo vs subtle orchestral). */
UENUM(BlueprintType)
enum class EForgeTavernAudioMode : uint8
{
	AcousticBard     = 0 UMETA(DisplayName = "Acoustic Bard"),
	SubtleOrchestral = 1 UMETA(DisplayName = "Subtle Orchestral")
};

/** Player-selectable combat scoring transition strategy. */
UENUM(BlueprintType)
enum class EForgeCombatAudioMode : uint8
{
	SeamlessLayered = 0 UMETA(DisplayName = "Seamless Layered Stems"),
	DedicatedTrack  = 1 UMETA(DisplayName = "Dedicated Combat Track")
};

/**
 * Normalized [0.0, 1.0] vertical stem weights driving MetaSounds / SoundMix crossfades.
 * All stems interpolate smoothly every frame to prevent hard audio cuts.
 */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeStemWeights
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float AmbientPad = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float StringsMelody = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float WoodwindFolk = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float BrassHeroic = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float WarPercussion = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Audio", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float TavernBardAcoustic = 0.0f;

	/** Clamp every stem weight cleanly to [0.0, 1.0] and sanitize non-finite values. */
	void ClampAll()
	{
		AmbientPad = FMath::IsFinite(AmbientPad) ? FMath::Clamp(AmbientPad, 0.0f, 1.0f) : 0.0f;
		StringsMelody = FMath::IsFinite(StringsMelody) ? FMath::Clamp(StringsMelody, 0.0f, 1.0f) : 0.0f;
		WoodwindFolk = FMath::IsFinite(WoodwindFolk) ? FMath::Clamp(WoodwindFolk, 0.0f, 1.0f) : 0.0f;
		BrassHeroic = FMath::IsFinite(BrassHeroic) ? FMath::Clamp(BrassHeroic, 0.0f, 1.0f) : 0.0f;
		WarPercussion = FMath::IsFinite(WarPercussion) ? FMath::Clamp(WarPercussion, 0.0f, 1.0f) : 0.0f;
		TavernBardAcoustic = FMath::IsFinite(TavernBardAcoustic) ? FMath::Clamp(TavernBardAcoustic, 0.0f, 1.0f) : 0.0f;
	}

	/** Return true when all six stem weights match within Tolerance. */
	bool NearlyEquals(const FForgeStemWeights& Other, float Tolerance = 1.0e-4f) const
	{
		return FMath::IsNearlyEqual(AmbientPad, Other.AmbientPad, Tolerance)
			&& FMath::IsNearlyEqual(StringsMelody, Other.StringsMelody, Tolerance)
			&& FMath::IsNearlyEqual(WoodwindFolk, Other.WoodwindFolk, Tolerance)
			&& FMath::IsNearlyEqual(BrassHeroic, Other.BrassHeroic, Tolerance)
			&& FMath::IsNearlyEqual(WarPercussion, Other.WarPercussion, Tolerance)
			&& FMath::IsNearlyEqual(TavernBardAcoustic, Other.TavernBardAcoustic, Tolerance);
	}
};

DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeMusicRegionChanged, EForgeMusicRegion, PreviousRegion, EForgeMusicRegion, NewRegion);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_TwoParams(FOnForgeBardBalladChanged, bool, bInTavern, const FString&, BalladTitle);
DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeStemWeightsUpdated, const FForgeStemWeights&, StemWeights);

/**
 * GameInstance subsystem driving adaptive vertical-stem scoring, acoustic tavern bard
 * ballads, seamless combat layering, and score manifest loading for Fate of the Future.
 */
UCLASS(BlueprintType)
class FORGEBRIDGE_API UForgeAudioSubsystem : public UGameInstanceSubsystem
{
	GENERATED_BODY()

public:
	//~ Begin USubsystem Interface
	virtual void Initialize(FSubsystemCollectionBase& Collection) override;
	virtual void Deinitialize() override;
	//~ End USubsystem Interface

	/** Switch active world music region and smoothly interpolate stems toward the new mix. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetMusicRegion(EForgeMusicRegion NewRegion);

	/** Update tavern interior occupancy and active acoustic bard ballad title. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetTavernState(bool bInTavern, const FString& ActiveBalladTitle);

	/** Update combat state, PvP flag escalation, and normalized combat intensity [0.0, 1.0]. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetCombatState(bool bInCombat, bool bPvpFlagged, float CombatIntensity);

	/** Switch between acoustic bard foreground and subtle orchestral tavern ambience. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetTavernAudioMode(EForgeTavernAudioMode NewMode);

	/** Switch between seamless layered combat stems and dedicated combat track crossfading. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetCombatAudioMode(EForgeCombatAudioMode NewMode);

	/** Set the exponential stem crossfade speed (higher values transition faster; clamped [0.1, 20.0]). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	void SetStemCrossfadeSpeed(float NewInterpSpeed);

	/** Resolve cross-platform path to `../game_data/audio/veldris_score_manifest.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	static FString ResolveScoreManifestPath();

	/**
	 * Load raw JSON text from `../game_data/audio/veldris_score_manifest.json` via
	 * `FPaths::Combine(FPaths::ProjectDir(), ...)` and validate JSON syntax.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Audio")
	bool LoadScoreManifestJson(FString& OutJson) const;

	// ---- Blueprint State Accessors ----

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	EForgeMusicRegion GetMusicRegion() const { return CurrentRegion; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	EForgeTavernAudioMode GetTavernAudioMode() const { return TavernAudioMode; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	EForgeCombatAudioMode GetCombatAudioMode() const { return CombatAudioMode; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	FForgeStemWeights GetCurrentStemWeights() const { return CurrentStems; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	FForgeStemWeights GetTargetStemWeights() const { return TargetStems; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	bool IsInTavern() const { return bIsInTavern; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	FString GetActiveBalladTitle() const { return CurrentBalladTitle; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	bool IsInCombat() const { return bIsInCombat; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	bool IsPvpFlagged() const { return bIsPvpFlagged; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	float GetCombatIntensity() const { return CurrentCombatIntensity; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Audio")
	float GetStemCrossfadeSpeed() const { return StemInterpSpeed; }

	// ---- Blueprint Delegates ----

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Audio|Events")
	FOnForgeMusicRegionChanged OnMusicRegionChanged;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Audio|Events")
	FOnForgeBardBalladChanged OnBardBalladChanged;

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Audio|Events")
	FOnForgeStemWeightsUpdated OnStemWeightsUpdated;

private:
	bool HandleTick(float DeltaTime);
	void RecalculateTargetStems();
	static FForgeStemWeights ComputeBaseStemsForRegion(EForgeMusicRegion Region);

	FTSTicker::FDelegateHandle TickerHandle;

	EForgeMusicRegion CurrentRegion = EForgeMusicRegion::ValenfordSafeTown;
	EForgeTavernAudioMode TavernAudioMode = EForgeTavernAudioMode::AcousticBard;
	EForgeCombatAudioMode CombatAudioMode = EForgeCombatAudioMode::SeamlessLayered;

	bool bIsInTavern = false;
	FString CurrentBalladTitle;

	bool bIsInCombat = false;
	bool bIsPvpFlagged = false;
	float CurrentCombatIntensity = 0.0f;

	float StemInterpSpeed = 1.75f;

	FForgeStemWeights CurrentStems;
	FForgeStemWeights TargetStems;
};
