// Copyright Veldris Open Forge. MIT License.

#include "ForgeTavernCardTypes.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonValue.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

#include <cmath>

FString UForgeTavernLibrary::ResolveCardCatalogPath()
{
	// Cross-platform candidate paths covering repo root, Content/-relative, and packaged Data/ layouts.
	const TArray<FString> Candidates = {
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("tavern"), TEXT("chronicles_cards.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("tavern"), TEXT("chronicles_cards.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("tavern"), TEXT("chronicles_cards.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), TEXT("chronicles_cards.json")))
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

bool UForgeTavernLibrary::LoadCardCatalogJson(FString& OutJson)
{
	OutJson.Reset();

	const FString CatalogPath = ResolveCardCatalogPath();
	if (!FPaths::FileExists(CatalogPath))
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Chronicles card catalog JSON not found at: %s"), *CatalogPath);
		return false;
	}

	FString LoadedText;
	if (!FFileHelper::LoadFileToString(LoadedText, *CatalogPath))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to read Chronicles card catalog JSON file: %s"), *CatalogPath);
		return false;
	}

	TSharedPtr<FJsonValue> RootValue;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(LoadedText);
	if (!FJsonSerializer::Deserialize(Reader, RootValue) || !RootValue.IsValid())
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Invalid JSON syntax in Chronicles card catalog file: %s"), *CatalogPath);
		return false;
	}

	OutJson = MoveTemp(LoadedText);
	UE_LOG(LogForgeBridge, Log, TEXT("Loaded Chronicles card catalog JSON (%d chars) from %s"), OutJson.Len(), *CatalogPath);
	return true;
}

FString UForgeTavernLibrary::GetTournamentRoundLabel(int32 RoundIndex)
{
	switch (RoundIndex)
	{
	case 0:
		return TEXT("Round of 16");
	case 1:
		return TEXT("Quarterfinals");
	case 2:
		return TEXT("Semifinals");
	case 3:
		return TEXT("Grand Final");
	default:
		if (RoundIndex < 0)
		{
			return TEXT("Unscheduled");
		}
		return FString::Printf(TEXT("Round %d"), RoundIndex + 1);
	}
}

int32 UForgeTavernLibrary::GetExpectedMatchCountForRound(int32 RoundIndex)
{
	switch (RoundIndex)
	{
	case 0:
		return 8;
	case 1:
		return 4;
	case 2:
		return 2;
	case 3:
		return 1;
	default:
		return 0;
	}
}

int64 UForgeTavernLibrary::ComputePatronTaxGold(int64 SalePrice, float TaxRatePercent)
{
	if (SalePrice <= 0 || !FMath::IsFinite(TaxRatePercent) || TaxRatePercent <= 0.0f)
	{
		return 0;
	}

	// Convert clamped percentage [0.0, 100.0] to integer basis points [0, 10000] to avoid
	// IEEE-754 float truncation drift (e.g. 100 * 0.29 == 28.999999...) and match Rust siege_sim.
	const double ClampedPercent = FMath::Clamp(static_cast<double>(TaxRatePercent), 0.0, 100.0);
	const int64 BasisPoints = FMath::Clamp<int64>(static_cast<int64>(std::llround(ClampedPercent * 100.0)), 0, 10000);
	if (BasisPoints <= 0)
	{
		return 0;
	}

	// Overflow-safe exact integer floor division: floor((SalePrice * BasisPoints) / 10000).
	static constexpr int64 BasisPointsScale = 10000;
	const int64 Quotient = SalePrice / BasisPointsScale;
	const int64 Remainder = SalePrice % BasisPointsScale;
	return (Quotient * BasisPoints) + ((Remainder * BasisPoints) / BasisPointsScale);
}

void UForgeTavernLibrary::ComputeTournamentSplitGold(int64 TotalPrizePool, int64& OutChampionGold, int64& OutRunnerUpGold)
{
	if (TotalPrizePool <= 0)
	{
		OutChampionGold = 0;
		OutRunnerUpGold = 0;
		return;
	}

	// Overflow-safe exact integer floor division matching Rust `gold_prize_pool * 30 / 100`.
	static constexpr int64 PercentScale = 100;
	static constexpr int64 RunnerUpPercent = 30;
	const int64 Quotient = TotalPrizePool / PercentScale;
	const int64 Remainder = TotalPrizePool % PercentScale;
	OutRunnerUpGold = (Quotient * RunnerUpPercent) + ((Remainder * RunnerUpPercent) / PercentScale);
	OutChampionGold = TotalPrizePool - OutRunnerUpGold;
}
