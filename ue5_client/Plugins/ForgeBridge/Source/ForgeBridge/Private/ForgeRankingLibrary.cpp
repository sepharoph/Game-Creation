// Copyright Veldris Open Forge. MIT License.

#include "ForgeRankingLibrary.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonValue.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

#include <cmath>

namespace ForgeRankingInternal
{
	// Matches Rust `tavern_games::elo` constants exactly.
	static constexpr int32 StartingEloRating = 5000;
	static constexpr int32 MinEloRating = 1000;
	static constexpr int32 ProvisionalGamesThreshold = 10;
	static constexpr int32 HighTierEloThreshold = 5800;

	static constexpr double KFactorProvisional = 40.0;
	static constexpr double StandardKFactor = 32.0;
	static constexpr double KFactorHighTier = 24.0;
	static constexpr double EloLogisticsScale = 400.0;

	// Matches Rust `tavern_games::rewards` constants exactly.
	static constexpr int64 AntiAfkMinMatchSeconds = 60;
	static constexpr int64 PrestigeBasisPointsScale = 10000;

	static constexpr int32 RankTierCount = 7;

	// Tier prestige multipliers in basis points matching `tavern_games::rewards::tier_prestige_multiplier_bps`.
	static constexpr int64 TierPrestigeMultiplierBps[RankTierCount] = {
		10000, // Tier 0 (< 4200)     — 1.00x
		10400, // Tier 1 (4200..4599) — 1.04x
		10800, // Tier 2 (4600..4999) — 1.08x
		11200, // Tier 3 (5000..5399) — 1.12x (Silver starting tier)
		11600, // Tier 4 (5400..5799) — 1.16x
		12000, // Tier 5 (5800..6199) — 1.20x
		12500  // Tier 6 (6200+)      — 1.25x (Sovereign apex tier)
	};

	// Exact 7 fantasy rank titles per game matching `tavern_games::elo::RankTier::named_rank`.
	static const TCHAR* const CardTournamentRanks[RankTierCount] = {
		TEXT("Tavern Novice"),
		TEXT("Copper Scribe"),
		TEXT("Iron Dealer"),
		TEXT("Silver Chronicler"),
		TEXT("Gilded Archivist"),
		TEXT("Mythril Oracle"),
		TEXT("Grand Archon of the Table")
	};

	static const TCHAR* const LaneBattleRanks[RankTierCount] = {
		TEXT("Ash Scout"),
		TEXT("Iron Vanguard"),
		TEXT("Bronze Tactician"),
		TEXT("Silver Commander"),
		TEXT("Golden Warlord"),
		TEXT("Mythril Strategos"),
		TEXT("Sovereign General")
	};

	static const TCHAR* const MedievalSkirmishRanks[RankTierCount] = {
		TEXT("Straw-Target Recruit"),
		TEXT("Fletcher's Hand"),
		TEXT("Quiver-Guard"),
		TEXT("Silver Marksman"),
		TEXT("Gilded Deadeye"),
		TEXT("Mythril Longbow"),
		TEXT("Phantom Sovereign")
	};

	struct FGameEconomyWindow
	{
		const TCHAR* ModeLabel;
		int64 MinActiveSeconds;
		int64 MaxActiveSeconds;
		int64 GoldPerMinute;
		int64 BonusPerRoundWon;
		int64 MaxBonusRounds;
	};

	static FGameEconomyWindow GetEconomyWindowForGame(EForgeTavernGameKind GameKind)
	{
		switch (GameKind)
		{
		case EForgeTavernGameKind::CardTournament:
			// Matches `CARD_TOURNAMENT_*` (8-55 min, 55g/min, +125g per round won up to 4 rounds).
			return { TEXT("Card Tournament"), 8 * 60, 55 * 60, 55, 125, 4 };
		case EForgeTavernGameKind::LaneBattle5v5:
			// Matches `LANE_BATTLE_*` (10-45 min, 50g/min, +60g per objective/round up to 3).
			return { TEXT("Lane Battle 5v5"), 10 * 60, 45 * 60, 50, 60, 3 };
		case EForgeTavernGameKind::MedievalSkirmish6v6:
			// Matches `SKIRMISH_*` (6-25 min, 55g/min, +25g per round won up to 7).
			return { TEXT("Medieval Skirmish 6v6"), 6 * 60, 25 * 60, 55, 25, 7 };
		default:
			return { TEXT("Card Tournament"), 8 * 60, 55 * 60, 55, 125, 4 };
		}
	}

	static const TCHAR* const* GetRankTableForGame(EForgeTavernGameKind GameKind)
	{
		switch (GameKind)
		{
		case EForgeTavernGameKind::CardTournament:
			return CardTournamentRanks;
		case EForgeTavernGameKind::LaneBattle5v5:
			return LaneBattleRanks;
		case EForgeTavernGameKind::MedievalSkirmish6v6:
			return MedievalSkirmishRanks;
		default:
			return CardTournamentRanks;
		}
	}

	struct FRatingSkinCatalogEntry
	{
		const TCHAR* SkinId;
		const TCHAR* DisplayName;
		EForgeTavernGameKind GameKind;
		EForgeSkinCategory Category;
		int32 RequiredElo;
	};

	// Matches `game_data/tavern/rating_skins_and_cardsmith.json` (zero pay-to-win, purely cosmetic).
	static const FRatingSkinCatalogEntry RatingSkinCatalog[] = {
		// 5v5 Tactical Lane Battle — Hero Skins (5000 / 5400 / 5800 / 6200+ ELO)
		{ TEXT("hero_skin_5v5_5000_silver_bastion"),       TEXT("Silvercrest Bulwark"),                       EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5000 },
		{ TEXT("hero_skin_5v5_5000_silver_tidecaller"),    TEXT("Silverglade Aqueduct Weaver"),               EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5000 },
		{ TEXT("hero_skin_5v5_5000_silver_starbow"),       TEXT("Highspire Horizon Ranger"),                  EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5000 },
		{ TEXT("hero_skin_5v5_5400_gilded_warlord"),       TEXT("Gilded Sunvault Champion"),                  EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5400 },
		{ TEXT("hero_skin_5v5_5400_gilded_pyre"),          TEXT("Ember-Crown Cinderblade"),                   EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5400 },
		{ TEXT("hero_skin_5v5_5400_gilded_dancer"),        TEXT("Gilded Gale Shadow-Dancer"),                 EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5400 },
		{ TEXT("hero_skin_5v5_5800_mythril_runeforged"),   TEXT("Mythril Thane of Ironhollow"),               EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5800 },
		{ TEXT("hero_skin_5v5_5800_mythril_tempest"),      TEXT("Mythril Arch-Tempest"),                      EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5800 },
		{ TEXT("hero_skin_5v5_5800_mythril_ravager"),      TEXT("Mythril-String Greatbow Ravager"),           EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       5800 },
		{ TEXT("hero_skin_5v5_6200_sovereign_vaelor"),     TEXT("Sovereign Regent of the Ten Castles"),       EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       6200 },
		{ TEXT("hero_skin_5v5_6200_sovereign_deathless"),  TEXT("Sovereign Dread-Monarch"),                   EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       6200 },
		{ TEXT("hero_skin_5v5_6200_sovereign_wyrmcrest"),  TEXT("Sovereign Elder-Scale Invoker"),             EForgeTavernGameKind::LaneBattle5v5,       EForgeSkinCategory::LaneHeroSkin,       6200 },

		// 6v6 Medieval Skirmish — Period-Correct Weapon Skins (5000 / 5400 / 5800 / 6200+ ELO)
		{ TEXT("wep_skin_6v6_5000_silver_longbow"),        TEXT("Silver-Fletched Valen Longbow"),             EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5000 },
		{ TEXT("wep_skin_6v6_5000_silver_crossbow"),       TEXT("Durnwick Steel-Prod Arbalest"),              EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5000 },
		{ TEXT("wep_skin_6v6_5000_silver_daggers"),        TEXT("Alderwatch Silver-Guard Twin Daggers"),      EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5000 },
		{ TEXT("wep_skin_6v6_5400_gilded_javelin"),        TEXT("Solmere Sun-Brass Throwing Javelins"),       EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5400 },
		{ TEXT("wep_skin_6v6_5400_gilded_buckler"),        TEXT("Gilded Sun-Boss Duelist Buckler"),           EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5400 },
		{ TEXT("wep_skin_6v6_5400_gilded_crossbow"),       TEXT("Gilded Siege-Windlass Crossbow"),            EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5400 },
		{ TEXT("wep_skin_6v6_5800_mythril_longbow"),       TEXT("Mythril-Limbed Starbow"),                    EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5800 },
		{ TEXT("wep_skin_6v6_5800_mythril_daggers"),       TEXT("Nyxspire Crescent Twin Daggers"),            EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 5800 },
		{ TEXT("wep_skin_6v6_6200_sovereign_greatbow"),    TEXT("Phantom Sovereign Ironwood War-Greatbow"),   EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 6200 },
		{ TEXT("wep_skin_6v6_6200_sovereign_javelin_buckler"), TEXT("Sovereign Redtusk Spear & Buckler Set"), EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishWeaponSkin, 6200 },

		// 6v6 Medieval Skirmish — Player Armor & Cloak Skins (5000 / 5400 / 5800 / 6200+ ELO)
		{ TEXT("player_skin_6v6_5000_silver_ranger"),      TEXT("Silver Marksman's Gambeson & Hood"),         EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5000 },
		{ TEXT("player_skin_6v6_5000_silver_crossbowman"), TEXT("Highspire Pavilion Crossbowman"),            EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5000 },
		{ TEXT("player_skin_6v6_5400_gilded_deadeye"),     TEXT("Gilded Deadeye Stalker Coat"),               EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5400 },
		{ TEXT("player_skin_6v6_5400_gilded_skirmisher"),  TEXT("Oakhaven Borderland Lancier"),               EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5400 },
		{ TEXT("player_skin_6v6_5800_mythril_warden"),     TEXT("Mythril Longbow Mist-Cloak"),                EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5800 },
		{ TEXT("player_skin_6v6_5800_mythril_duelist"),    TEXT("Nyxspire Shadow-Weave Skirmisher"),          EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 5800 },
		{ TEXT("player_skin_6v6_6200_phantom_sovereign"),  TEXT("Phantom Sovereign of Redtusk"),              EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 6200 },
		{ TEXT("player_skin_6v6_6200_sovereign_arbalester"), TEXT("Ironhollow Grand Arbalester"),             EForgeTavernGameKind::MedievalSkirmish6v6, EForgeSkinCategory::SkirmishPlayerSkin, 6200 }
	};

	static FString ResolveTavernManifestPath(const TCHAR* FileName)
	{
		// Cross-platform candidate paths covering repo root, Content/-relative, and packaged Data/ layouts.
		const TArray<FString> Candidates = {
			FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("tavern"), FileName)),
			FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("tavern"), FileName)),
			FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("tavern"), FileName)),
			FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), FileName))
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

	static bool LoadValidatedJsonManifest(const FString& ManifestPath, const TCHAR* ManifestLabel, FString& OutJson)
	{
		OutJson.Reset();

		if (!FPaths::FileExists(ManifestPath))
		{
			UE_LOG(LogForgeBridge, Warning, TEXT("%s JSON not found at: %s"), ManifestLabel, *ManifestPath);
			return false;
		}

		FString LoadedText;
		if (!FFileHelper::LoadFileToString(LoadedText, *ManifestPath))
		{
			UE_LOG(LogForgeBridge, Error, TEXT("Failed to read %s JSON file: %s"), ManifestLabel, *ManifestPath);
			return false;
		}

		TSharedPtr<FJsonValue> RootValue;
		const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(LoadedText);
		if (!FJsonSerializer::Deserialize(Reader, RootValue) || !RootValue.IsValid())
		{
			UE_LOG(LogForgeBridge, Error, TEXT("Invalid JSON syntax in %s file: %s"), ManifestLabel, *ManifestPath);
			return false;
		}

		OutJson = MoveTemp(LoadedText);
		UE_LOG(LogForgeBridge, Log, TEXT("Loaded %s JSON (%d chars) from %s"), ManifestLabel, OutJson.Len(), *ManifestPath);
		return true;
	}
}

int32 UForgeRankingLibrary::GetStartingElo()
{
	return ForgeRankingInternal::StartingEloRating;
}

int32 UForgeRankingLibrary::GetRankTierIndex(int32 EloRating)
{
	if (EloRating < 4200)
	{
		return 0;
	}
	if (EloRating < 4600)
	{
		return 1;
	}
	if (EloRating < 5000)
	{
		return 2;
	}
	if (EloRating < 5400)
	{
		return 3;
	}
	if (EloRating < 5800)
	{
		return 4;
	}
	if (EloRating < 6200)
	{
		return 5;
	}
	return 6;
}

FString UForgeRankingLibrary::GetNamedRankForGame(EForgeTavernGameKind GameKind, int32 EloRating)
{
	const int32 TierIndex = FMath::Clamp(GetRankTierIndex(EloRating), 0, ForgeRankingInternal::RankTierCount - 1);
	const TCHAR* const* RankTable = ForgeRankingInternal::GetRankTableForGame(GameKind);
	return FString(RankTable[TierIndex]);
}

TArray<FString> UForgeRankingLibrary::GetAllNamedRanksForGame(EForgeTavernGameKind GameKind)
{
	const TCHAR* const* RankTable = ForgeRankingInternal::GetRankTableForGame(GameKind);
	TArray<FString> Titles;
	Titles.Reserve(ForgeRankingInternal::RankTierCount);
	for (int32 Index = 0; Index < ForgeRankingInternal::RankTierCount; ++Index)
	{
		Titles.Add(FString(RankTable[Index]));
	}
	return Titles;
}

FForgeGameEloProfile UForgeRankingLibrary::MakeDefaultEloProfile(EForgeTavernGameKind GameKind)
{
	FForgeGameEloProfile Profile;
	Profile.GameKind = GameKind;
	Profile.EloRating = ForgeRankingInternal::StartingEloRating;
	Profile.Wins = 0;
	Profile.Losses = 0;
	Profile.Draws = 0;
	Profile.PeakElo = ForgeRankingInternal::StartingEloRating;
	Profile.NamedRankTitle = GetNamedRankForGame(GameKind, Profile.EloRating);
	return Profile;
}

int32 UForgeRankingLibrary::PreviewChessEloDelta(int32 PlayerElo, int32 OpponentElo, float ActualScore01, int32 GamesPlayed)
{
	const double ClampedScore = FMath::IsFinite(ActualScore01)
		? FMath::Clamp(static_cast<double>(ActualScore01), 0.0, 1.0)
		: 0.0;

	const int32 SafePlayerElo = FMath::Max(ForgeRankingInternal::MinEloRating, PlayerElo);
	const int32 SafeOpponentElo = FMath::Max(ForgeRankingInternal::MinEloRating, OpponentElo);

	// Use int64 subtraction to avoid signed 32-bit overflow on extreme inputs.
	const double RatingDiff = static_cast<double>(static_cast<int64>(SafeOpponentElo) - static_cast<int64>(SafePlayerElo));
	const double ClampedExponent = FMath::Clamp(RatingDiff / ForgeRankingInternal::EloLogisticsScale, -20.0, 20.0);
	const double ExpectedScore = 1.0 / (1.0 + std::pow(10.0, ClampedExponent));

	const int32 SafeGamesPlayed = FMath::Max(0, GamesPlayed);
	double KFactor = ForgeRankingInternal::StandardKFactor;
	if (SafeGamesPlayed < ForgeRankingInternal::ProvisionalGamesThreshold)
	{
		KFactor = ForgeRankingInternal::KFactorProvisional;
	}
	else if (SafePlayerElo >= ForgeRankingInternal::HighTierEloThreshold)
	{
		KFactor = ForgeRankingInternal::KFactorHighTier;
	}

	const int32 RawDelta = static_cast<int32>(std::llround(KFactor * (ClampedScore - ExpectedScore)));
	const int32 EloAfter = FMath::Max(ForgeRankingInternal::MinEloRating, SafePlayerElo + RawDelta);
	return EloAfter - SafePlayerElo;
}

FForgeTavernPayoutPreview UForgeRankingLibrary::PreviewTimeCalibratedWinnerPayout(
	EForgeTavernGameKind GameKind,
	float ElapsedSeconds,
	int32 WinnerElo,
	int32 RoundsWon)
{
	FForgeTavernPayoutPreview Preview;

	const ForgeRankingInternal::FGameEconomyWindow Window = ForgeRankingInternal::GetEconomyWindowForGame(GameKind);
	const int32 TierIndex = FMath::Clamp(GetRankTierIndex(WinnerElo), 0, ForgeRankingInternal::RankTierCount - 1);
	const int64 PrestigeBps = ForgeRankingInternal::TierPrestigeMultiplierBps[TierIndex];
	const FString RankTitle = GetNamedRankForGame(GameKind, WinnerElo);

	Preview.TierMultiplier = static_cast<float>(
		static_cast<double>(PrestigeBps) / static_cast<double>(ForgeRankingInternal::PrestigeBasisPointsScale));

	const int64 DurationSeconds = (FMath::IsFinite(ElapsedSeconds) && ElapsedSeconds > 0.0f)
		? static_cast<int64>(std::floor(static_cast<double>(ElapsedSeconds)))
		: 0;

	if (DurationSeconds < ForgeRankingInternal::AntiAfkMinMatchSeconds)
	{
		Preview.GoldAwarded = 0;
		Preview.EffectiveMinutes = 0.0f;
		Preview.SummaryLabel = FString::Printf(
			TEXT("%s (%s) - 0g (anti-AFK < 60s, %.2fx)"),
			Window.ModeLabel,
			*RankTitle,
			Preview.TierMultiplier);
		return Preview;
	}

	const int64 EffectiveSeconds = FMath::Clamp<int64>(DurationSeconds, Window.MinActiveSeconds, Window.MaxActiveSeconds);
	const bool bWasAntiStallClamped = DurationSeconds > Window.MaxActiveSeconds;

	// Exact integer payout math matching Rust `tavern_games::rewards::compute_winner_payout`.
	const int64 BaseTimeGold = (EffectiveSeconds * Window.GoldPerMinute) / 60;
	const int64 RoundsCounted = FMath::Clamp<int64>(static_cast<int64>(RoundsWon), 0, Window.MaxBonusRounds);
	const int64 RoundBonusGold = RoundsCounted * Window.BonusPerRoundWon;
	const int64 Subtotal = BaseTimeGold + RoundBonusGold;
	const int64 WinnerGold = ((Subtotal * PrestigeBps) + (ForgeRankingInternal::PrestigeBasisPointsScale / 2))
		/ ForgeRankingInternal::PrestigeBasisPointsScale;

	Preview.GoldAwarded = FMath::Max<int64>(0, WinnerGold);
	Preview.EffectiveMinutes = static_cast<float>(static_cast<double>(EffectiveSeconds) / 60.0);
	Preview.SummaryLabel = FString::Printf(
		TEXT("%s (%s) - %lldg (%.1f min%s, %.2fx)"),
		Window.ModeLabel,
		*RankTitle,
		static_cast<long long>(Preview.GoldAwarded),
		Preview.EffectiveMinutes,
		bWasAntiStallClamped ? TEXT(" anti-stall cap") : TEXT(""),
		Preview.TierMultiplier);

	return Preview;
}

FString UForgeRankingLibrary::ResolveEloRankingsManifestPath()
{
	return ForgeRankingInternal::ResolveTavernManifestPath(TEXT("elo_rankings_and_rewards.json"));
}

bool UForgeRankingLibrary::LoadEloRankingsManifestJson(FString& OutJson)
{
	return ForgeRankingInternal::LoadValidatedJsonManifest(
		ResolveEloRankingsManifestPath(),
		TEXT("Tavern ELO rankings manifest"),
		OutJson);
}

bool UForgeRankingLibrary::IsEligibleForTopTenPercentChat(int32 PlayerRank1Based, int32 TotalActivePlayers, bool bIsOlympiadHero)
{
	if (bIsOlympiadHero)
	{
		return true;
	}

	if (PlayerRank1Based <= 0 || TotalActivePlayers <= 0 || PlayerRank1Based > TotalActivePlayers)
	{
		return false;
	}

	// Overflow-safe integer ceiling for top 10%: max(1, ceil(TotalActivePlayers * 0.10)).
	const int64 CutoffRank = FMath::Max<int64>(1, (static_cast<int64>(TotalActivePlayers) + 9) / 10);
	return static_cast<int64>(PlayerRank1Based) <= CutoffRank;
}

TArray<FForgeRatingSkinInfo> UForgeRankingLibrary::GetUnlockedSkinsForRating(EForgeTavernGameKind GameKind, int32 PeakEloRating)
{
	TArray<FForgeRatingSkinInfo> UnlockedSkins;
	for (const ForgeRankingInternal::FRatingSkinCatalogEntry& Entry : ForgeRankingInternal::RatingSkinCatalog)
	{
		if (Entry.GameKind == GameKind && PeakEloRating >= Entry.RequiredElo)
		{
			FForgeRatingSkinInfo SkinInfo;
			SkinInfo.SkinId = Entry.SkinId;
			SkinInfo.DisplayName = Entry.DisplayName;
			SkinInfo.GameKind = Entry.GameKind;
			SkinInfo.Category = Entry.Category;
			SkinInfo.RequiredElo = Entry.RequiredElo;
			UnlockedSkins.Add(MoveTemp(SkinInfo));
		}
	}

	return UnlockedSkins;
}

int32 UForgeRankingLibrary::GetRequiredCardsmithLevel(EForgeCardRarity Rarity)
{
	switch (Rarity)
	{
	case EForgeCardRarity::Common:
		return 1;
	case EForgeCardRarity::Uncommon:
		return 20;
	case EForgeCardRarity::Rare:
		return 45;
	case EForgeCardRarity::Epic:
		return 70;
	case EForgeCardRarity::Mythic:
		return 90;
	default:
		return 1;
	}
}

bool UForgeRankingLibrary::LoadRatingSkinsAndCardsmithJson(FString& OutRawJson)
{
	const FString ManifestPath = ForgeRankingInternal::ResolveTavernManifestPath(TEXT("rating_skins_and_cardsmith.json"));
	return ForgeRankingInternal::LoadValidatedJsonManifest(
		ManifestPath,
		TEXT("Tavern rating skins and Cardsmith manifest"),
		OutRawJson);
}
