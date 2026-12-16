// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Kismet/BlueprintFunctionLibrary.h"
#include "ForgeRankingLibrary.generated.h"

/** The three multiplayer tavern and arena mini-games in Fate of the Future (World of Veldris). */
UENUM(BlueprintType)
enum class EForgeTavernGameKind : uint8
{
	/** 16-player, 4-round MTG/Hearthstone-style Chronicles of Veldris card tournament. */
	CardTournament      = 0 UMETA(DisplayName = "Card Tournament"),
	/** 5v5 tactical lane battle played on enchanted tavern war-tables. */
	LaneBattle5v5       = 1 UMETA(DisplayName = "Lane Battle 5v5"),
	/** 6v6 period-correct medieval weapons skirmish (bows, spears, javelins, daggers; zero guns). */
	MedievalSkirmish6v6 = 2 UMETA(DisplayName = "Medieval Skirmish 6v6")
};

/** Collectible Chronicles of Veldris card effectiveness/rarity tier for Cardsmith crafting gates. */
UENUM(BlueprintType)
enum class EForgeCardRarity : uint8
{
	/** Foundation 1-2 mana cards craftable from Cardsmith Lv 1. */
	Common   = 0 UMETA(DisplayName = "Common"),
	/** Tactical synergy cards craftable from Cardsmith Lv 20. */
	Uncommon = 1 UMETA(DisplayName = "Uncommon"),
	/** Specialist high-impact cards craftable from Cardsmith Lv 45. */
	Rare     = 2 UMETA(DisplayName = "Rare"),
	/** Match-defining siege and sanctuary cards craftable from Cardsmith Lv 70. */
	Epic     = 3 UMETA(DisplayName = "Epic"),
	/** Named LoreHero Legends of Veldris craftable from Cardsmith Lv 90 (max 1 per deck). */
	Mythic   = 4 UMETA(DisplayName = "Mythic")
};

/** Purely cosmetic rating-unlocked skin category (zero pay-to-win, zero combat stats). */
UENUM(BlueprintType)
enum class EForgeSkinCategory : uint8
{
	/** 5v5 Lane Battle tactical war-table Hero skin unlocked by LaneBattle5v5 ELO. */
	LaneHeroSkin       = 0 UMETA(DisplayName = "5v5 Lane Hero Skin"),
	/** 6v6 Medieval Skirmish period-correct weapon skin unlocked by MedievalSkirmish6v6 ELO. */
	SkirmishWeaponSkin = 1 UMETA(DisplayName = "6v6 Skirmish Weapon Skin"),
	/** 6v6 Medieval Skirmish armor/cloak player skin unlocked by MedievalSkirmish6v6 ELO. */
	SkirmishPlayerSkin = 2 UMETA(DisplayName = "6v6 Skirmish Player Skin")
};

/** Rating-unlocked purely cosmetic Tavern skin entry matching `game_data/tavern/rating_skins_and_cardsmith.json`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeRatingSkinInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Skins")
	FString SkinId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Skins")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Skins")
	EForgeTavernGameKind GameKind = EForgeTavernGameKind::LaneBattle5v5;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Skins")
	EForgeSkinCategory Category = EForgeSkinCategory::LaneHeroSkin;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Skins", meta = (ClampMin = "1000"))
	int32 RequiredElo = 5000;
};

/** Per-game Chess ELO profile and named fantasy rank title for a Veldris player. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeGameEloProfile
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings")
	EForgeTavernGameKind GameKind = EForgeTavernGameKind::CardTournament;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings", meta = (ClampMin = "1000"))
	int32 EloRating = 5000;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings", meta = (ClampMin = "0"))
	int32 Wins = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings", meta = (ClampMin = "0"))
	int32 Losses = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings", meta = (ClampMin = "0"))
	int32 Draws = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings", meta = (ClampMin = "1000"))
	int32 PeakElo = 5000;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Rankings")
	FString NamedRankTitle = TEXT("Silver Chronicler");
};

/** Economy-calibrated, time-proportional winner gold payout preview with anti-AFK & anti-stall clamping. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeTavernPayoutPreview
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Economy", meta = (ClampMin = "0"))
	int64 GoldAwarded = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Economy", meta = (ClampMin = "0.0"))
	float EffectiveMinutes = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Economy", meta = (ClampMin = "0.0"))
	float TierMultiplier = 1.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Tavern|Economy")
	FString SummaryLabel;
};

/**
 * Blueprint function library for Veldris Tavern ELO ratings (5000 starting ELO),
 * per-game 7-tier fantasy rank titles matching Rust `tavern_games::elo`,
 * economy-calibrated time-proportional payouts matching Rust `tavern_games::rewards`,
 * and Top 10% Global Prestige Chat eligibility.
 */
UCLASS()
class FORGEBRIDGE_API UForgeRankingLibrary : public UBlueprintFunctionLibrary
{
	GENERATED_BODY()

public:
	/** Return the universal Chess ELO starting rating (5000) across all three tavern mini-games. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static int32 GetStartingElo();

	/**
	 * Return the 0-based rank tier index (0..6) matching Rust `tavern_games::elo::RankTier`:
	 * 0 (<4200), 1 (4200..4599), 2 (4600..4999), 3 (5000..5399),
	 * 4 (5400..5799), 5 (5800..6199), 6 (6200+).
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static int32 GetRankTierIndex(int32 EloRating);

	/**
	 * Return the exact game-specific fantasy rank title (7 tiers per game) matching Rust `tavern_games::elo`.
	 * At starting ELO 5000 returns "Silver Chronicler" / "Silver Commander" / "Silver Marksman",
	 * climbing to "Grand Archon of the Table" / "Sovereign General" / "Phantom Sovereign" at 6200+.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static FString GetNamedRankForGame(EForgeTavernGameKind GameKind, int32 EloRating);

	/** Return all 7 ordered fantasy rank titles (lowest to highest) for a tavern mini-game. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static TArray<FString> GetAllNamedRanksForGame(EForgeTavernGameKind GameKind);

	/** Construct a default starting ELO profile (5000 ELO) with the matching starting rank title. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static FForgeGameEloProfile MakeDefaultEloProfile(EForgeTavernGameKind GameKind);

	/**
	 * Compute the exact Chess ELO rating delta matching Rust `tavern_games::elo`:
	 * Expected = 1 / (1 + 10^((OpponentElo - PlayerElo) / 400)),
	 * K = 40 (GamesPlayed < 10), 24 (PlayerElo >= 5800), or 32 (established),
	 * Delta = clamp_floor(PlayerElo + round(K * (clamp(ActualScore01, 0, 1) - Expected)), 1000) - PlayerElo.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static int32 PreviewChessEloDelta(int32 PlayerElo, int32 OpponentElo, float ActualScore01, int32 GamesPlayed);

	/**
	 * Compute an economy-calibrated, time-proportional winner gold payout preview matching Rust
	 * `tavern_games::rewards::compute_winner_payout` with anti-AFK (<60s -> 0g) and per-mode anti-stall clamping.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Economy")
	static FForgeTavernPayoutPreview PreviewTimeCalibratedWinnerPayout(
		EForgeTavernGameKind GameKind,
		float ElapsedSeconds,
		int32 WinnerElo,
		int32 RoundsWon);

	/** Resolve the cross-platform path to `../game_data/tavern/elo_rankings_and_rewards.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static FString ResolveEloRankingsManifestPath();

	/**
	 * Load raw JSON text from `../game_data/tavern/elo_rankings_and_rewards.json` via
	 * `FPaths::Combine(FPaths::ProjectDir(), ...)` and validate JSON syntax.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Tavern|Rankings")
	static bool LoadEloRankingsManifestJson(FString& OutJson);

	/**
	 * Determine whether a player qualifies for the Last Kingdom-inspired Top 10% Global
	 * Prestige Chat channel (granted to crowned Olympiad Heroes or players within the top 10%
	 * by ceiling rank cutoff `max(1, ceil(TotalActivePlayers * 0.10))`).
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Rankings")
	static bool IsEligibleForTopTenPercentChat(int32 PlayerRank1Based, int32 TotalActivePlayers, bool bIsOlympiadHero);

	/**
	 * Return all purely cosmetic rating-unlocked skins earned at or below `PeakEloRating`
	 * for `GameKind` (5v5 Lane Battle Hero Skins or 6v6 Medieval Weapon & Player Skins
	 * across the 5000, 5400, 5800, and 6200+ ELO milestones).
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Skins")
	static TArray<FForgeRatingSkinInfo> GetUnlockedSkinsForRating(EForgeTavernGameKind GameKind, int32 PeakEloRating);

	/**
	 * Return the required Universal Cardsmith profession level (1 / 20 / 45 / 70 / 90)
	 * to inscribe a Chronicles of Veldris collectible card of `Rarity`.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Tavern|Cardsmith")
	static int32 GetRequiredCardsmithLevel(EForgeCardRarity Rarity);

	/**
	 * Load raw JSON text from `../game_data/tavern/rating_skins_and_cardsmith.json`
	 * cross-platform via `FPaths::Combine` and validate JSON syntax.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Tavern|Skins")
	static bool LoadRatingSkinsAndCardsmithJson(FString& OutRawJson);
};
