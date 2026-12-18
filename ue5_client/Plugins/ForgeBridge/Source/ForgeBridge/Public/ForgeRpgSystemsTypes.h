// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "ForgeRpgSystemsTypes.generated.h"

/** All 13 universal, race-agnostic professions in Fate of the Future (World of Veldris). */
UENUM(BlueprintType)
enum class EForgeProfessionKind : uint8
{
	Mining         = 0  UMETA(DisplayName = "Mining"),
	Lumberjack     = 1  UMETA(DisplayName = "Lumberjack"),
	Skinning       = 2  UMETA(DisplayName = "Skinning"),
	Hunting        = 3  UMETA(DisplayName = "Hunting"),
	Fishing        = 4  UMETA(DisplayName = "Fishing"),
	Gardening      = 5  UMETA(DisplayName = "Gardening"),
	Blacksmithing  = 6  UMETA(DisplayName = "Blacksmithing"),
	Woodworking    = 7  UMETA(DisplayName = "Woodworking"),
	Leatherworking = 8  UMETA(DisplayName = "Leatherworking"),
	Weaving        = 9  UMETA(DisplayName = "Weaving"),
	Cooking        = 10 UMETA(DisplayName = "Cooking"),
	Apothecary     = 11 UMETA(DisplayName = "Apothecary"),
	Cardsmith      = 12 UMETA(DisplayName = "Cardsmith")
};

/** Three canonical armor weights across Lv. 1-60 Veldris gear tiers. */
UENUM(BlueprintType)
enum class EForgeArmorWeight : uint8
{
	Cloth   = 0 UMETA(DisplayName = "Cloth"),
	Leather = 1 UMETA(DisplayName = "Leather"),
	Plate   = 2 UMETA(DisplayName = "Plate")
};

/** Five core armor slots participating in Lv. 30+ 2/3/4/5-piece set bonuses. */
UENUM(BlueprintType)
enum class EForgeArmorSlot : uint8
{
	Helm   = 0 UMETA(DisplayName = "Helm"),
	Chest  = 1 UMETA(DisplayName = "Chest"),
	Legs   = 2 UMETA(DisplayName = "Legs"),
	Gloves = 3 UMETA(DisplayName = "Gloves"),
	Boots  = 4 UMETA(DisplayName = "Boots")
};

/** WoW x Lineage 2 weapon and offhand categories in Veldris. */
UENUM(BlueprintType)
enum class EForgeWeaponCategory : uint8
{
	TwoHandSword = 0  UMETA(DisplayName = "Two-Hand Sword"),
	Polearm      = 1  UMETA(DisplayName = "Polearm"),
	Bow          = 2  UMETA(DisplayName = "Bow"),
	Crossbow     = 3  UMETA(DisplayName = "Crossbow"),
	OneHandStaff = 4  UMETA(DisplayName = "One-Hand Staff"),
	TwoHandStaff = 5  UMETA(DisplayName = "Two-Hand Staff"),
	OneHandSword = 6  UMETA(DisplayName = "One-Hand Sword"),
	Dagger       = 7  UMETA(DisplayName = "Dagger"),
	Shield       = 8  UMETA(DisplayName = "Shield"),
	OneHandAxe   = 9  UMETA(DisplayName = "One-Hand Axe"),
	TwoHandAxe   = 10 UMETA(DisplayName = "Two-Hand Axe"),
	OneHandMace  = 11 UMETA(DisplayName = "One-Hand Mace"),
	TwoHandMace  = 12 UMETA(DisplayName = "Two-Hand Mace")
};

/** Crystal/Shard grade awarded when an item breaks during high-stakes enchanting. */
UENUM(BlueprintType)
enum class EForgeCrystalGrade : uint8
{
	IronShard        = 0 UMETA(DisplayName = "Iron Shard"),
	SilverCrystal    = 1 UMETA(DisplayName = "Silver Crystal"),
	MithrilCrystal   = 2 UMETA(DisplayName = "Mithril Crystal"),
	SovereignCrystal = 3 UMETA(DisplayName = "Sovereign Crystal")
};

/** Encounter scale and multi-day respawn tier for Veldris Epic Raid Bosses. */
UENUM(BlueprintType)
enum class EForgeRaidBossTier : uint8
{
	LairRaidBoss      = 0 UMETA(DisplayName = "Lair Raid Boss"),
	GrandSanctumBoss  = 1 UMETA(DisplayName = "Grand Sanctum Boss"),
	CalamityWorldBoss = 2 UMETA(DisplayName = "Calamity World Boss")
};

/** Live skill progression, uniform/tool gate, and PvP vulnerability for one universal profession. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeProfessionEntry
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	EForgeProfessionKind Kind = EForgeProfessionKind::Mining;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsGathering = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "1", ClampMax = "100"))
	int32 SkillLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0"))
	int32 SkillXp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0"))
	int32 NextLevelXp = 100;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString RequiredUniform;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString RequiredTool;

	/** Civilian uniform PvP defense multiplier (< 1.0 compared to 1.0 Combat Armor). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float PvpDefenseMultiplier = 0.48f;

	/** Concise pipeline note describing what this profession produces or feeds. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString FeedsSummary;
};

/** Descriptor for one of Veldris's 6 dedicated Named Map Mines feeding Mining -> Blacksmithing. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeNamedMineInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString MineId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString MineName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString RegionName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	int32 MinLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	int32 MaxLevel = 18;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString LevelRangeLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString PrimaryOre;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString SecondaryOres;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsContestedPvp = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FVector2D WorldCoords = FVector2D::ZeroVector;
};

/** Live state of the Player House / Guild Hall plantable Estate Garden Plot plus wild foraging info. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeGardenPlotState
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString PlotId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString OwnerLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsGuildHallPlot = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bHasPlantedCrop = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString ActiveCropName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString BonusTierCropName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString FeedsProfession;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0.0", ClampMax = "1.0"))
	float GrowthProgress = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bReadyToHarvest = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0"))
	int32 TotalEstateHarvests = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0"))
	int32 TotalWildForages = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString WildForageSummary;
};

/** Active Cooking Meal Buff or Apothecary Elixir Buff under the strict 1+1 consumable cap (30-60 min). */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeActiveBuffInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsActive = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString BuffId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString DisplayName;

	/** True for Cooking Meal/Banquet slot; false for Apothecary Elixir/Salve slot. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsMealBuff = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bIsGuildBanquet = false;

	/** Strictly true ONLY for high-tier Guild Banquets; standard meals and elixirs clear on death. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	bool bPersistsThroughDeath = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "30", ClampMax = "60"))
	int32 DurationMinutes = 30;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions", meta = (ClampMin = "0", ClampMax = "60"))
	int32 RemainingMinutes = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Professions")
	FString StatBonusSummary;
};

/** One equipped armor piece across the 5 core armor slots and 15 Lv. 1-60 tiers. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeEquippedArmorPiece
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString ItemId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "1", ClampMax = "60"))
	int32 RequiredLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "1", ClampMax = "15"))
	int32 TierIndex = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	EForgeArmorWeight Weight = EForgeArmorWeight::Plate;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	EForgeArmorSlot Slot = EForgeArmorSlot::Chest;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString SetId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString SetName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString CraftingProfession;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "0", ClampMax = "15"))
	int32 EnchantLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BasePhysicalDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseMagicDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseAttackPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseSpellPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseMaxHp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseMaxMp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectivePhysicalDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectiveMagicDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectiveMaxHp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	bool bBelongsToActiveSet = false;
};

/** Evaluated Lv. 30+ 2/3/4/5-piece set bonus summary across the 5 equipped armor slots. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeActiveSetSummary
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString SetName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	EForgeArmorWeight ArmorWeight = EForgeArmorWeight::Plate;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 TierRequiredLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "0", ClampMax = "5"))
	int32 EquippedMatchingCount = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	bool bSetBonusesEligible = false;

	/** Smooth quadratic Lv. 30 (1.0x) to Lv. 60 (~4.03x) multiplier; 0.0 below Lv. 30. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	float ImpactScaleMultiplier = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	TArray<FString> UnlockedBonusLabels;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusPhysicalDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusMagicDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusAttackPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusSpellPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusMaxHp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusMaxMp = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BonusCritRatingBps = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 TotalSetPowerScore = 0;
};

/** Currently equipped main weapon/shield with tier stats and Lineage 2 enchant bonus. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeEquippedWeaponInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString ItemId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	EForgeWeaponCategory Category = EForgeWeaponCategory::TwoHandSword;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "1", ClampMax = "60"))
	int32 RequiredLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "1", ClampMax = "15"))
	int32 TierIndex = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString CraftingProfession;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	bool bIsTwoHanded = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	bool bCanPairWithShield = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "0", ClampMax = "15"))
	int32 EnchantLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseAttackPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BaseSpellPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 BasePhysicalDefense = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectiveAttackPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectiveSpellPower = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	int32 EffectivePhysicalDefense = 0;
};

/** WoW-style per-weapon proficiency entry (1..=300, capped at PlayerLevel * 5). */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeWeaponProficiencyEntry
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	EForgeWeaponCategory Category = EForgeWeaponCategory::TwoHandSword;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString DisplayName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	FString CraftingProfession;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	bool bIsTwoHanded = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "1", ClampMax = "300"))
	int32 SkillLevel = 1;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "5", ClampMax = "300"))
	int32 SkillCap = 5;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear", meta = (ClampMin = "0"))
	int32 CombatSwings = 0;

	/** Hit rate modifier in percent (0.0 at cap, negative if undertrained). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	float HitModifierPct = 0.0f;

	/** Crit chance bonus in percent (up to +4.0% at 300 mastery). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	float CritBonusPct = 0.0f;

	/** Glancing blow damage retention in percent (70.0% untrained -> 95.0% mastered). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Gear")
	float GlancingDamagePct = 70.0f;
};

/** Outcome of a high-stakes Lineage 2 enchant attempt (ZERO safe +1..+3 floor, breaks into crystals). */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeEnchantResult
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	bool bSucceeded = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	bool bWasMaxEnchant = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	FString ItemName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	int32 PreviousEnchantLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	int32 NewEnchantLevel = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	float BreakChancePct = 5.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	float SuccessChancePct = 95.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	float RollPct = 0.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	EForgeCrystalGrade CrystalGrade = EForgeCrystalGrade::IronShard;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	FString CrystalGradeName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	int32 CrystalsAwarded = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	int32 TotalEnchantCrystalsAfter = 0;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|Enchanting")
	FString SummaryMessage;
};

/** Canonical Veldris multi-day Epic Raid Boss entry with attunement quest and Iconic Boss Jewel. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeRaidBossInfo
{
	GENERATED_BODY()

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString BossId;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString BossName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString BossTitle;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString RegionName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	EForgeRaidBossTier Tier = EForgeRaidBossTier::LairRaidBoss;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString TierLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	int32 BossLevel = 40;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString GroupSizeLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	int32 MinPlayers = 9;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	int32 MaxPlayers = 18;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString RespawnWindowLabel;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	int32 MinRespawnHours = 24;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	int32 MaxRespawnHours = 48;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString EntryQuestName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	bool bRequiresEntryQuest = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	bool bAttunementComplete = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	bool bIsContestedPvpLair = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString IconicJewelName;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString IconicJewelSlot;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	FString IconicJewelPassive;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	float IconicJewelDropChancePct = 12.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|RpgSystems|RaidBosses")
	bool bZeroPayToWin = true;
};
