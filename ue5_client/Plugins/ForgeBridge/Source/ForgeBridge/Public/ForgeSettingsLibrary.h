// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Kismet/BlueprintFunctionLibrary.h"
#include "ForgeSettingsLibrary.generated.h"

/** Matches UE5 Scalability Levels (0=Low .. 4=Cinematic). */
UENUM(BlueprintType)
enum class EForgeGraphicsQuality : uint8
{
	Low       = 0 UMETA(DisplayName = "Low"),
	Medium    = 1 UMETA(DisplayName = "Medium"),
	High      = 2 UMETA(DisplayName = "High"),
	Epic      = 3 UMETA(DisplayName = "Epic"),
	Cinematic = 4 UMETA(DisplayName = "Cinematic")
};

/** Persisted client UI & graphics preferences stored in `Saved/Config/ForgeUserPrefs.json`. */
USTRUCT(BlueprintType)
struct FORGEBRIDGE_API FForgeUserPrefs
{
	GENERATED_BODY()

	/** Number of visible WoW-style action/skill bars (clamped 1..6). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Settings", meta = (ClampMin = "1", ClampMax = "6"))
	int32 VisibleSkillBarCount = 2;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Settings")
	EForgeGraphicsQuality GraphicsQuality = EForgeGraphicsQuality::Medium;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Settings")
	bool bVSyncEnabled = false;

	/** Target frame rate cap in FPS (0.0 = unlimited). Persisted as "frame_rate_limit". */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Settings", meta = (ClampMin = "0.0"))
	float FrameRateLimit = 0.0f;
};

/**
 * Blueprint function library exposing UE5 `UGameUserSettings` (Graphics Quality Presets,
 * VSync, live FPS readout) and persisted Veldris UI preferences (1 to 6 WoW Skill Bars)
 * stored in `Saved/Config/ForgeUserPrefs.json`.
 */
UCLASS()
class FORGEBRIDGE_API UForgeSettingsLibrary : public UBlueprintFunctionLibrary
{
	GENERATED_BODY()

public:
	/** Apply a UE5 Scalability Graphics Quality Preset (0=Low, 1=Medium, 2=High, 3=Epic, 4=Cinematic). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static bool ApplyGraphicsQualityPreset(EForgeGraphicsQuality Quality, bool bApplyImmediately = true);

	/** Integer overload for UMG ComboBoxes/Sliders (clamped 0..4). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static bool ApplyGraphicsQualityLevel(int32 QualityLevel, bool bApplyImmediately = true);

	/** Read current UE5 overall scalability preset. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static EForgeGraphicsQuality GetGraphicsQualityPreset();

	/** Toggle VSync on or off via `UGameUserSettings` and persist to user preferences. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static bool SetVSyncEnabled(bool bEnabled, bool bApplyImmediately = true);

	/** Read current VSync state from `UGameUserSettings`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static bool IsVSyncEnabled();

	/** Smoothed real-time frames per second readout for HUD overlays. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static float GetLiveFps();

	/** Smoothed real-time frame time in milliseconds for HUD overlays. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static float GetLiveFrameTimeMs();

	/** Run UE5 hardware benchmark, clamp to Low..Epic (0..3), apply the matching GPU CVar profile, and return it. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static EForgeGraphicsQuality AutoDetectOptimalQuality();

	/** Load saved preferences from `ForgeUserPrefs.json` and apply Graphics Quality, VSync, and Frame Rate Limit. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static void ApplySavedPrefsOnStartup();

	/** Set frame rate limit (0 = unlimited) via `UGameUserSettings` + `t.MaxFPS` and persist to user preferences. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static bool SetFrameRateLimit(float MaxFps, bool bApplyImmediately = true);

	/** Read current frame rate limit (0 = unlimited) from `UGameUserSettings`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static float GetFrameRateLimit();

	/** Read active `r.ScreenPercentage` TSR upscaling percentage safely. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static float GetScreenPercentage();

	/** Return active Lumen GI tier label ("OFF", "FAST", or "FULL") from live GPU CVars. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static FString GetLumenModeLabel();

	/** Return current process physical memory usage in megabytes (cross-platform). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static float GetProcessMemoryMB();

	/** Get the player's configured number of WoW-style Skill Bars (1..6) from `Saved/Config/ForgeUserPrefs.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static int32 GetVisibleSkillBarCount();

	/** Set and persist the number of visible WoW-style Skill Bars (clamped 1..6) to `Saved/Config/ForgeUserPrefs.json`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static int32 SetVisibleSkillBarCount(int32 BarCount);

	/** Load all Forge user preferences from `Saved/Config/ForgeUserPrefs.json`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static FForgeUserPrefs LoadForgeUserPrefs();

	/** Save all Forge user preferences to `Saved/Config/ForgeUserPrefs.json`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Settings")
	static bool SaveForgeUserPrefs(const FForgeUserPrefs& Prefs);

	/** Full path to `Saved/Config/ForgeUserPrefs.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Settings")
	static FString GetUserPrefsFilePath();
};
