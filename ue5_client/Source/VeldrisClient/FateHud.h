// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "GameFramework/HUD.h"
#include "ForgeLoreLibrary.h"
#include "ForgeSettingsLibrary.h"
#include "FateHud.generated.h"

class UFont;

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

	/** Returns true while the Two-Page Lore Book Reader is open. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsLoreBookReaderOpen() const { return bBookReaderOpen; }

	/** Returns true while the Help hotkey overlay is visible. */
	UFUNCTION(BlueprintPure, Category = "Fate|HUD")
	bool IsHelpOverlayVisible() const { return bHelpOverlayVisible; }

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

	/** Duration in seconds to show live feedback toasts when changing HUD settings. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|HUD", meta = (ClampMin = "0.5", ClampMax = "10.0"))
	float StatusToastDurationSeconds = 2.5f;

private:
	void EnsureLoreBooksLoaded();
	void ProcessHudHotkeys();
	void RecordFrameTelemetrySample();
	void RefreshCachedTelemetry(bool bForce = false);
	void ShowStatusToast(const FString& Message);

	void DrawTopLeftPlate(UFont* MediumFont, UFont* SmallFont);
	void DrawHelpOverlay(UFont* SmallFont, float ViewW);
	void DrawSkillBars(UFont* SmallFont, float ViewW, float ViewH);
	void DrawLoreBookOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH);
	void DrawStatusToast(UFont* MediumFont, float ViewW);

	void DrawFramedBox(
		float X,
		float Y,
		float W,
		float H,
		const FLinearColor& FillColor,
		const FLinearColor& BorderColor,
		float BorderThickness = 1.5f);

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
	static FLinearColor GetSkillBarAccentColor(int32 BarIndex);

	static constexpr int32 PerfHistoryCapacity = 120;
	static constexpr double TelemetryRefreshIntervalSeconds = 0.25;

	int32 VisibleSkillBarCount = 2;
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

	FString CachedLumenModeLabel = TEXT("OFF");
	FString CachedMmoStatusText = TEXT("OFFLINE - Local Sandbox");
	FString CachedFpsPrefixText = TEXT("FPS: 60");
	FString CachedTelemetryDetailLine1;
	FString CachedTelemetryDetailLine2;
	FString CachedHudStateLine;
	FLinearColor CachedFpsColor = FLinearColor(0.28f, 0.88f, 0.45f, 1.0f);

	TArray<FForgeLoreBook> LoadedBooks;
	bool bAttemptedLoreLoad = false;
	int32 CurrentBookIndex = 0;
	int32 CurrentSpreadIndex = 0;

	FString StatusToastMessage;
	double StatusToastExpireTime = 0.0;
};
