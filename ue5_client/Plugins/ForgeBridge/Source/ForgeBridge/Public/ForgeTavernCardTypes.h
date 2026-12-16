// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Kismet/BlueprintFunctionLibrary.h"
#include "ForgeTavernCardTypes.generated.h"

/** Deck school / faction affinities for the Chronicles tavern card game. */
UENUM(BlueprintType)
enum class EForgeCardSchool : uint8
{
	Vanguard   = 0 UMETA(DisplayName = "Vanguard"),
	Arcane     = 1 UMETA(DisplayName = "Arcane"),
	Shadow     = 2 UMETA(DisplayName = "Shadow"),
	Wildwood   = 3 UMETA(DisplayName = "Wildwood"),
	Forgecraft = 4 UMETA(DisplayName = "Forgecraft"),
	Sovereign  = 5 UMETA(DisplayName = "Sovereign")
};

/** Single collectible Chronicles tavern card entry for UMG deckbuilders and match tables. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeTavernCard
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	FString CardId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	EForgeCardSchool School = EForgeCardSchool::Vanguard;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards", meta = (ClampMin = "0"))
	int32 ManaCost = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards", meta = (ClampMin = "0"))
	int32 Attack = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards", meta = (ClampMin = "0"))
	int32 Health = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	FString AbilityText;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	FString FlavorText;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	FString Rarity = TEXT("Common");

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Cards")
	bool bIsHeroCard = false;
};

/** Single bracket match node within a 16-player, 4-round tavern tournament. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeTournamentMatch
{
	GENERATED_BODY()

	/** 0-based round index (0=Round of 16, 1=Quarterfinals, 2=Semifinals, 3=Grand Final). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0", ClampMax = "3"))
	int32 RoundIndex = 0;

	/** 0-based match slot within the round. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0"))
	int32 MatchIndex = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString PlayerAName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString PlayerBName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0"))
	int32 PlayerAScore = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0"))
	int32 PlayerBScore = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString WinnerName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	bool bIsComplete = false;
};

/** Full 16-player, 4-round single-elimination tavern tournament bracket snapshot. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeTournamentStatus
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString TournamentId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString TavernName = TEXT("The Gilded Stag Tavern");

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "2", ClampMax = "16"))
	int32 MaxEntrants = 16;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0", ClampMax = "16"))
	int32 CurrentEntrants = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "1", ClampMax = "4"))
	int32 TotalRounds = 4;

	/** 0-based active round index (0=Round of 16 .. 3=Grand Final). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0", ClampMax = "3"))
	int32 CurrentRoundIndex = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0"))
	int64 EntryFeeGold = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament", meta = (ClampMin = "0"))
	int64 PrizePoolGold = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	bool bIsRegistrationOpen = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	bool bIsInProgress = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	bool bIsFinished = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	FString ChampionName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Tournament")
	TArray<FForgeTournamentMatch> Matches;
};

/**
 * Blueprint function library for Veldris Chronicles tavern card catalogs,
 * 16-player / 4-round tournament brackets, and castle patron tax previews.
 */
UCLASS()
class FORGEBRIDGE_API UForgeTavernLibrary : public UBlueprintFunctionLibrary
{
	GENERATED_BODY()

public:
	/** Resolve the cross-platform path to `../game_data/tavern/chronicles_cards.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern")
	static FString ResolveCardCatalogPath();

	/**
	 * Load raw JSON text from `../game_data/tavern/chronicles_cards.json` via
	 * `FPaths::Combine(FPaths::ProjectDir(), ...)` and validate JSON syntax.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Tavern")
	static bool LoadCardCatalogJson(FString& OutJson);

	/**
	 * Return the human-readable bracket label for a 0-based 16-player tournament round
	 * ("Round of 16", "Quarterfinals", "Semifinals", "Grand Final").
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Tournament")
	static FString GetTournamentRoundLabel(int32 RoundIndex);

	/** Return the expected number of matches in a 16-player bracket round (8, 4, 2, 1). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Tournament")
	static int32 GetExpectedMatchCountForRound(int32 RoundIndex);

	/**
	 * Compute exact integer castle/patron tax gold matching Rust `siege_sim` integer basis-point
	 * floor math: `floor(SalePrice * round(TaxRatePercent * 100) / 10000)` without int64 overflow.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Economy")
	static int64 ComputePatronTaxGold(int64 SalePrice, float TaxRatePercent);
};
