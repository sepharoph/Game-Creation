// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "GameFramework/HUD.h"
#include "ForgeLoreLibrary.h"
#include "ForgeQuestTypes.h"
#include "ForgeSettingsLibrary.h"
#include "FateHud.generated.h"

class UFont;
class UForgeQuestNpcSubsystem;
class UForgeRpgSystemsSubsystem;

/**
 * Self-contained dark-fantasy medieval MMO HUD for Fate of the Future (World of Veldris).
 * Draws directly via AHUD::DrawHUD() with zero external .uasset dependencies so every
 * HUD panel, WoW-style 1..6 skill bar, Graphics Quality switcher, and Two-Page Lore Book
 * reader works immediately upon pressing Play.
 */
UCLASS(Blueprintable)
class VELDRISCLIENT_API AFateHud : public AHUD
{
	GENERATED_BODY()

public:
	AFateHud();

	//~ Begin AActor Interface
	virtual void BeginPlay() override;
	//~ End AActor Interface

	//~ Begin AHUD Interface
	virtual void DrawHUD() override;
	//~ End AHUD Interface

	// ---- Interactive HUD Controls (Blueprint & C++) ----

	/** Set and persist the number of visible WoW-style action bars (clamped 1..6). */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void SetVisibleSkillBars(int32 Count);

	/** Step UE5 Graphics Quality preset by Delta (-1 = lower, +1 = higher) across Low..Cinematic. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void StepGraphicsQuality(int32 Delta);

	/** Auto-detect optimal GPU quality profile (TSR scale & Lumen mode), apply, and show toast. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void RunAutoOptimizeGraphics();

	/** Cycle frame rate limit across 60 -> 120 -> 0 (Uncapped) FPS with live toast feedback. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void CycleFrameRateLimit();

	/** Toggle VSync on or off and persist preference with live toast feedback. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void ToggleVSync();

	/** Open or close the Two-Page Skyrim-style Lore Book Reader overlay. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void ToggleLoreBookReader();

	/** Switch to the next loaded Lore Book (wraps around) and reset to its first spread. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void NextLoreBook();

	/** Switch to the previous loaded Lore Book (wraps around) and reset to its first spread. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void PrevLoreBook();

	/** Turn forward to the next two-page spread in the active Lore Book. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void NextLoreSpread();

	/** Turn backward to the previous two-page spread in the active Lore Book. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void PrevLoreSpread();

	/** Toggle the hotkey help overlay strip. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void ToggleHelpOverlay();

	/** Toggle the full World of Warcraft keybinds reference overlay (`[K]`). */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void ToggleKeybindsOverlay();

	/** Toggle the 4-Path Level 1-60 Veldris Leveling Guide overlay (`[L]`). */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	void ToggleLevelingPathsOverlay();

	/** Open SWTOR dialogue with the nearest in-range Valenford quest NPC (`[F]`). */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	bool InteractWithNearestQuestNpc();

	/** Select an option on the active SWTOR 3-choice dialogue wheel (`1`/`2`/`3` or click). */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	bool SelectSwtorDialogueChoice(int32 ChoiceIndex);

	/** Trigger a WoW-style action bar cast with 1.2s GCD, gold flash, toast, and CompactBinary MMO cast. */
	UFUNCTION(BlueprintCallable, Category = "Fate|HUD")
	bool TriggerSkillSlotCast(int32 BarIndex, int32 SlotIndex);

	/** Returns true while the Two-Page Lore Book Reader is open. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsLoreBookReaderOpen() const { return bBookReaderOpen; }

	/** Returns true while the Help hotkey overlay is visible. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsHelpOverlayVisible() const { return bHelpOverlayVisible; }

	/** Returns true while the WoW Keybinds Reference overlay (`[K]`) is visible. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsKeybindsOverlayVisible() const { return bKeybindsOverlayVisible; }

	/** Returns true while the 4-Path Level 1-60 Guide overlay (`[L]`) is visible. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsLevelingPathsOverlayVisible() const { return bLevelingPathsOverlayVisible; }

	/** Returns true while the 1.2s Global Cooldown (GCD) is active. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsGlobalCooldownActive() const;

	/** Returns remaining Global Cooldown progress in [0.0, 1.0] (0 when ready). */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	float GetGlobalCooldownRemainingFraction() const;

	/** Returns the cached active wire codec label (e.g. `CompactBinary` or `JsonNdjson`). */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	FString GetCachedWireCodecLabel() const { return CachedWireCodecLabel; }

	/** Returns the currently displayed number of WoW-style skill bars (1..6). */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	int32 GetVisibleSkillBars() const { return VisibleSkillBarCount; }

	/** Returns the 0-based index of the currently selected Lore Book. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	int32 GetCurrentBookIndex() const { return CurrentBookIndex; }

	/** Returns the number of loaded multi-page Lore Books. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	int32 GetLoadedBookCount() const { return LoadedBooks.Num(); }

	/** Returns the cached smoothed FPS from the throttled telemetry window. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	float GetCachedSmoothedFps() const { return CachedSmoothedFps; }

	/** Returns the cached 1% Low FPS computed from the 120-frame ring buffer. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	float GetCachedOnePercentLowFps() const { return CachedOnePercentLowFps; }

	/** Returns the cached frame time in milliseconds. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	float GetCachedFrameTimeMs() const { return CachedFrameTimeMs; }

protected:
	/** Whether the Two-Page Lore Book overlay is currently visible. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD")
	bool bBookReaderOpen = false;

	/** Whether the compact hotkey help overlay is currently visible. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD")
	bool bHelpOverlayVisible = true;

	/** Whether the full World of Warcraft keybinds reference overlay (`[K]`) is visible. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD")
	bool bKeybindsOverlayVisible = false;

	/** Whether the 4-Path Level 1-60 Veldris Guide overlay (`[L]`) is visible. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD")
	bool bLevelingPathsOverlayVisible = false;

	/** Duration in seconds to show live feedback toasts when changing HUD settings. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD", meta = (ClampMin = "0.5", ClampMax = "10.0"))
	float StatusToastDurationSeconds = 2.5f;

private:
	struct FSkillSlotRect
	{
		float X = 0.0f;
		float Y = 0.0f;
		float W = 0.0f;
		float H = 0.0f;

		bool Contains(float Px, float Py) const
		{
			return W > 0.0f && H > 0.0f && Px >= X && Px <= (X + W) && Py >= Y && Py <= (Y + H);
		}
	};

	struct FSkillBarGeometry
	{
		int32 NumBars = 0;
		float StartX = 0.0f;
		float BarW = 0.0f;
		float BarH = 0.0f;
		float BadgeW = 24.0f;
		float BarPadX = 6.0f;
		float BarPadY = 4.0f;
		float BarGap = 5.0f;
		float BottomMargin = 14.0f;
		float SlotW = 48.0f;
		float SlotH = 36.0f;
		float SlotGap = 4.0f;
	};

	struct FProjectedNpcBadge
	{
		FString NpcId;
		FString NpcName;
		float DistanceMeters = 0.0f;
		bool bIsInRange = false;
		FSkillSlotRect HitRect;
	};

	struct FDialogueChoiceHitbox
	{
		int32 ChoiceIndex = 0;
		FSkillSlotRect HitRect;
	};

	UForgeQuestNpcSubsystem* GetQuestNpcSubsystem() const;
	FVector GetPlayerWorldLocation() const;

	void InitializeCachedLabels();
	void EnsureLoreBooksLoaded();
	void ProcessHudHotkeys();
	void RecordFrameTelemetrySample();
	void RefreshCachedTelemetry(bool bForce = false);
	void RefreshQuestAndProgressionCache(bool bCheckObjectives);
	void UpdateSkillSlotLayout(float ViewW, float ViewH);
	void UpdateSkillBarInteraction();
	void UpdateQuestHudInteraction();
	void ShowStatusToast(const FString& Message);

	void DrawWorldNpcQuestMarkers(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawTopLeftPlate(UFont* MediumFont, UFont* SmallFont);
	void DrawHelpOverlay(UFont* SmallFont, float ViewW, float& OutBottomY);
	void DrawActiveQuestTracker(UFont* SmallFont, float ViewW, float StartY);
	void DrawExperienceBar(UFont* SmallFont, float ViewW, float ViewH, float& OutTopY);
	void DrawSwtorDialogueWheel(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH, float BottomAnchorY);
	void DrawLevelingPathsOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawKeybindsOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawRpgSystemsPanel(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawSkillBars(UFont* SmallFont, float ViewH);
	void DrawLoreBookOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawStatusToast(UFont* MediumFont, float ViewW);

	static FLinearColor GetDialogueToneColor(EForgeDialogueTone Tone);
	static FString GetDialogueToneTag(EForgeDialogueTone Tone, const FString& RoleHint);
	static FLinearColor GetLevelingPathAccentColor(EForgeLevelingPath PathKind);

	void DrawFramedBox(
		float X,
		float Y,
		float W,
		float H,
		const FLinearColor& FillColor,
		const FLinearColor& BorderColor,
		float BorderThickness = 1.5f);

	void DrawBorderRect(
		float X,
		float Y,
		float W,
		float H,
		const FLinearColor& BorderColor,
		float BorderThickness);

	void DrawWrappedText(
		const FString& InText,
		UFont* InFont,
		float Scale,
		const FLinearColor& TextColor,
		float X,
		float Y,
		float MaxWidth,
		float MaxHeight,
		float LineSpacing = 3.0f);

	static FString GetGraphicsQualityLabel(EForgeGraphicsQuality Quality);
	static FLinearColor GetFpsStatusColor(float Fps);
	static FString GetSkillBarKeybindLabel(int32 BarIndex, int32 SlotIndex);
	static FString GetSkillSlotLabel(int32 BarIndex, int32 SlotIndex);
	static FString GetSkillCastDisplayName(int32 BarIndex, int32 SlotIndex);
	static FLinearColor GetSkillBarAccentColor(int32 BarIndex);

	static constexpr int32 PerfHistoryCapacity = 120;
	static constexpr double TelemetryRefreshIntervalSeconds = 0.25;
	static constexpr int32 MaxSkillBars = 6;
	static constexpr int32 SlotsPerSkillBar = 12;
	static constexpr float GlobalCooldownSeconds = 1.2f;
	static constexpr float CastFlashDurationSeconds = 0.30f;

	int32 VisibleSkillBarCount = 2;
	int32 ActiveRpgPanel = INDEX_NONE; // 0 professions, 1 character/enchanting, 2 raid bosses
	EForgeGraphicsQuality ActiveGraphicsQuality = EForgeGraphicsQuality::High;

	// Fixed-size 120-frame ring buffer (zero per-frame heap allocations)
	float FrameTimeHistoryMs[PerfHistoryCapacity];
	int32 FrameTimeWriteIndex = 0;
	int32 FrameTimeSampleCount = 0;
	double LastTelemetryRefreshTime = -1.0;

	// Cached live telemetry refreshed every 0.25s (or immediately on hotkey changes)
	float CachedSmoothedFps = 60.0f;
	float CachedOnePercentLowFps = 60.0f;
	float CachedFrameTimeMs = 16.67f;
	float CachedScreenPercentage = 100.0f;
	float CachedFrameRateLimit = 60.0f;
	float CachedProcessMemoryMB = 0.0f;
	bool bCachedVSyncEnabled = true;
	bool bCachedMmoConnected = false;

	FString CachedWireCodecLabel = TEXT("CompactBinary");
	FString CachedLumenModeLabel = TEXT("OFF");
	FString CachedMmoStatusText = TEXT("OFFLINE [CompactBinary] - Local Sandbox");
	FString CachedFpsPrefixText = TEXT("FPS: 60");
	FString CachedTelemetryDetailLine1;
	FString CachedTelemetryDetailLine2;
	FString CachedHudStateLine;
	FLinearColor CachedFpsColor = FLinearColor(0.28f, 0.88f, 0.45f, 1.0f);

	// Deterministic skill-bar hit-test bounds & WoW GCD/flash state (zero per-frame allocations)
	FSkillBarGeometry CachedSkillBarGeometry;
	FSkillSlotRect CachedSkillSlotRects[MaxSkillBars][SlotsPerSkillBar];
	int32 HoveredBarIndex = INDEX_NONE;
	int32 HoveredSlotIndex = INDEX_NONE;
	bool bWasCursorVisibleLastFrame = false;

	double GcdStartTimeSeconds = -10.0;
	double GcdEndTimeSeconds = -10.0;
	int32 LastCastBarIndex = INDEX_NONE;
	int32 LastCastSlotIndex = INDEX_NONE;
	double LastCastFlashEndTimeSeconds = -10.0;

	// Prebuilt static HUD text tables initialized once (zero per-frame FString allocations in DrawHUD)
	bool bCachedLabelsInitialized = false;
	FString CachedPlateTitle;
	FString CachedCollapsedControlsLabel;
	TArray<FString> CachedHelpLines;
	FString CachedKeybindsTitle;
	FString CachedKeybindsLeftHeader;
	FString CachedKeybindsRightHeader;
	FString CachedKeybindsFooter;
	TArray<FString> CachedKeybindsLeftLines;
	TArray<FString> CachedKeybindsRightLines;
	FString CachedBarBadgeLabels[MaxSkillBars];
	FString CachedKeybindLabels[MaxSkillBars][SlotsPerSkillBar];
	FString CachedSkillSlotLabels[MaxSkillBars][SlotsPerSkillBar];

	TArray<FForgeLoreBook> LoadedBooks;
	bool bAttemptedLoreLoad = false;
	int32 CurrentBookIndex = 0;
	int32 CurrentSpreadIndex = 0;

	// Cached Quest / Lv. 1-60 Progression & Interactive SWTOR Wheel / NPC Marker State
	FForgePlayerProgressionState CachedProgression;
	TArray<FForgeLevelingPathInfo> CachedLevelingPaths;
	TArray<FString> CachedActiveQuestSummaries;
	FString CachedDominantRoleAffinity = TEXT("Balanced");
	int32 CachedCompletedQuestCount = 0;
	FString CachedXpBarText;

	TArray<FProjectedNpcBadge> ProjectedNpcBadges;
	FString HoveredNpcId;
	TArray<FDialogueChoiceHitbox> DialogueChoiceHitboxes;
	int32 HoveredDialogueChoiceIndex = INDEX_NONE;
	bool bWasQuestCursorVisibleLastFrame = false;

	// Clickable [X] Close hitbox for active SWTOR dialogue / modal overlay + per-frame click guard
	FSkillSlotRect ActiveModalCloseRect;
	bool bHoveredModalClose = false;
	bool bConsumedLeftClickThisFrame = false;

	// Bounded cache for DrawWrappedText line breaks (zero per-frame string splitting)
	TMap<FString, TArray<FString>> WrappedTextCache;

	FString StatusToastMessage;
	double StatusToastExpireTime = 0.0;
};
