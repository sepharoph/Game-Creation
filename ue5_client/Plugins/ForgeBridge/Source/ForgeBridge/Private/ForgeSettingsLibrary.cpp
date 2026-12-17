// Copyright Veldris Open Forge. MIT License.

#include "ForgeSettingsLibrary.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonObject.h"
#include "Engine/Engine.h"
#include "GameFramework/GameUserSettings.h"
#include "HAL/FileManager.h"
#include "HAL/IConsoleManager.h"
#include "HAL/PlatformMemory.h"
#include "Misc/App.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "Serialization/JsonWriter.h"

namespace ForgeSettingsInternal
{
	static EConsoleVariableFlags ResolveApplyPriority(const IConsoleVariable* CVar)
	{
		if (!CVar)
		{
			return ECVF_SetByGameSetting;
		}

		const uint32 CurrentPriority = static_cast<uint32>(CVar->GetFlags() & ECVF_SetByMask);
		const uint32 GameSettingPriority = static_cast<uint32>(ECVF_SetByGameSetting);
		const uint32 IniMaxPriority = static_cast<uint32>(ECVF_SetByConsoleVariablesIni);

		// Use ECVF_SetByGameSetting by default; if DefaultEngine.ini initialized a CVar
		// at Project/System/ConsoleVariablesIni priority, match that ini priority so runtime
		// quality tier switching always takes effect while still respecting command-line/console overrides.
		if (CurrentPriority > GameSettingPriority && CurrentPriority <= IniMaxPriority)
		{
			return static_cast<EConsoleVariableFlags>(CurrentPriority);
		}
		return ECVF_SetByGameSetting;
	}

	static void SetConsoleVarInt(const TCHAR* Name, int32 Value)
	{
		if (IConsoleVariable* CVar = IConsoleManager::Get().FindConsoleVariable(Name))
		{
			CVar->Set(Value, ResolveApplyPriority(CVar));
		}
	}

	static void SetConsoleVarFloat(const TCHAR* Name, float Value)
	{
		if (IConsoleVariable* CVar = IConsoleManager::Get().FindConsoleVariable(Name))
		{
			CVar->Set(Value, ResolveApplyPriority(CVar));
		}
	}

	static float GetTargetScreenPercentageForLevel(int32 ClampedLevel)
	{
		switch (ClampedLevel)
		{
		case 0:
			return 65.0f;
		case 1:
			return 75.0f;
		case 2:
			return 85.0f;
		case 3:
		case 4:
		default:
			return 100.0f;
		}
	}

	static void ApplyQualityTierCVars(int32 ClampedLevel)
	{
		switch (ClampedLevel)
		{
		case 0: // Low — maximum FPS on GTX 1070 / integrated / Steam Deck
			SetConsoleVarFloat(TEXT("r.ScreenPercentage"), 65.0f);
			SetConsoleVarInt(TEXT("r.DynamicGlobalIlluminationMethod"), 0);
			SetConsoleVarInt(TEXT("r.ReflectionMethod"), 0);
			SetConsoleVarInt(TEXT("r.Lumen.TraceMeshSDFs"), 0);
			SetConsoleVarInt(TEXT("r.Shadow.Virtual.Enable"), 0);
			SetConsoleVarInt(TEXT("r.VolumetricCloud"), 0);
			SetConsoleVarInt(TEXT("r.VolumetricFog"), 0);
			SetConsoleVarFloat(TEXT("foliage.DensityScale"), 0.35f);
			SetConsoleVarFloat(TEXT("grass.DensityScale"), 0.35f);
			break;

		case 1: // Medium — smooth 60+ FPS default on GTX 1070 (fast Lumen + SSR + lightweight CSM)
			SetConsoleVarFloat(TEXT("r.ScreenPercentage"), 75.0f);
			SetConsoleVarInt(TEXT("r.DynamicGlobalIlluminationMethod"), 1);
			SetConsoleVarInt(TEXT("r.ReflectionMethod"), 2);
			SetConsoleVarInt(TEXT("r.Lumen.TraceMeshSDFs"), 0);
			SetConsoleVarInt(TEXT("r.Lumen.ScreenProbeGather.DownsampleFactor"), 32);
			SetConsoleVarInt(TEXT("r.Shadow.Virtual.Enable"), 0);
			SetConsoleVarInt(TEXT("r.VolumetricCloud"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricFog"), 0);
			SetConsoleVarFloat(TEXT("foliage.DensityScale"), 0.65f);
			SetConsoleVarFloat(TEXT("grass.DensityScale"), 0.65f);
			break;

		case 2: // High — Lumen Reflections + VSM + Volumetric Fog
			SetConsoleVarFloat(TEXT("r.ScreenPercentage"), 85.0f);
			SetConsoleVarInt(TEXT("r.DynamicGlobalIlluminationMethod"), 1);
			SetConsoleVarInt(TEXT("r.ReflectionMethod"), 1);
			SetConsoleVarInt(TEXT("r.Lumen.TraceMeshSDFs"), 0);
			SetConsoleVarInt(TEXT("r.Lumen.ScreenProbeGather.DownsampleFactor"), 16);
			SetConsoleVarInt(TEXT("r.Shadow.Virtual.Enable"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricCloud"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricFog"), 1);
			SetConsoleVarFloat(TEXT("foliage.DensityScale"), 0.85f);
			SetConsoleVarFloat(TEXT("grass.DensityScale"), 0.85f);
			break;

		case 3: // Epic — full native resolution + Lumen MeshSDFs + VSM + full foliage
			SetConsoleVarFloat(TEXT("r.ScreenPercentage"), 100.0f);
			SetConsoleVarInt(TEXT("r.DynamicGlobalIlluminationMethod"), 1);
			SetConsoleVarInt(TEXT("r.ReflectionMethod"), 1);
			SetConsoleVarInt(TEXT("r.Lumen.TraceMeshSDFs"), 1);
			SetConsoleVarInt(TEXT("r.Lumen.ScreenProbeGather.DownsampleFactor"), 16);
			SetConsoleVarInt(TEXT("r.Shadow.Virtual.Enable"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricCloud"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricFog"), 1);
			SetConsoleVarFloat(TEXT("foliage.DensityScale"), 1.0f);
			SetConsoleVarFloat(TEXT("grass.DensityScale"), 1.0f);
			break;

		case 4: // Cinematic — maximum Lumen probe resolution + ultra-dense foliage
		default:
			SetConsoleVarFloat(TEXT("r.ScreenPercentage"), 100.0f);
			SetConsoleVarInt(TEXT("r.DynamicGlobalIlluminationMethod"), 1);
			SetConsoleVarInt(TEXT("r.ReflectionMethod"), 1);
			SetConsoleVarInt(TEXT("r.Lumen.TraceMeshSDFs"), 1);
			SetConsoleVarInt(TEXT("r.Lumen.ScreenProbeGather.DownsampleFactor"), 8);
			SetConsoleVarInt(TEXT("r.Shadow.Virtual.Enable"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricCloud"), 1);
			SetConsoleVarInt(TEXT("r.VolumetricFog"), 1);
			SetConsoleVarFloat(TEXT("foliage.DensityScale"), 1.25f);
			SetConsoleVarFloat(TEXT("grass.DensityScale"), 1.25f);
			break;
		}
	}
}

FString UForgeSettingsLibrary::GetUserPrefsFilePath()
{
	return FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectSavedDir(), TEXT("Config"), TEXT("ForgeUserPrefs.json")));
}

bool UForgeSettingsLibrary::ApplyGraphicsQualityPreset(EForgeGraphicsQuality Quality, bool bApplyImmediately)
{
	return ApplyGraphicsQualityLevel(static_cast<int32>(Quality), bApplyImmediately);
}

bool UForgeSettingsLibrary::ApplyGraphicsQualityLevel(int32 QualityLevel, bool bApplyImmediately)
{
	const int32 ClampedLevel = FMath::Clamp(QualityLevel, 0, 4);
	const float TargetScreenPct = ForgeSettingsInternal::GetTargetScreenPercentageForLevel(ClampedLevel);

	UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings();
	if (!Settings)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("UGameUserSettings unavailable; cannot apply quality level %d."), ClampedLevel);
		return false;
	}

	Settings->SetOverallScalabilityLevel(ClampedLevel);
	Settings->SetResolutionScaleValueEx(TargetScreenPct);
	if (bApplyImmediately)
	{
		Settings->ApplySettings(false);
		Settings->SaveSettings();
	}

	// Apply live GPU CVars after UGameUserSettings::ApplySettings so scalability defaults cannot override them.
	ForgeSettingsInternal::ApplyQualityTierCVars(ClampedLevel);

	FForgeUserPrefs Prefs = LoadForgeUserPrefs();
	Prefs.GraphicsQuality = static_cast<EForgeGraphicsQuality>(ClampedLevel);
	SaveForgeUserPrefs(Prefs);

	UE_LOG(LogForgeBridge, Log, TEXT("Applied UE5 Graphics Quality Preset: %d (ScreenPct=%.0f%%, Lumen=%s)"),
		ClampedLevel, TargetScreenPct, *GetLumenModeLabel());
	return true;
}

EForgeGraphicsQuality UForgeSettingsLibrary::GetGraphicsQualityPreset()
{
	if (const UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings())
	{
		const int32 Level = Settings->GetOverallScalabilityLevel();
		if (Level >= 0 && Level <= 4)
		{
			return static_cast<EForgeGraphicsQuality>(Level);
		}
	}
	return LoadForgeUserPrefs().GraphicsQuality;
}

bool UForgeSettingsLibrary::SetVSyncEnabled(bool bEnabled, bool bApplyImmediately)
{
	UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings();
	if (!Settings)
	{
		return false;
	}

	Settings->SetVSyncEnabled(bEnabled);
	if (bApplyImmediately)
	{
		Settings->ApplySettings(false);
		Settings->SaveSettings();
	}

	FForgeUserPrefs Prefs = LoadForgeUserPrefs();
	Prefs.bVSyncEnabled = bEnabled;
	SaveForgeUserPrefs(Prefs);
	return true;
}

bool UForgeSettingsLibrary::IsVSyncEnabled()
{
	if (const UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings())
	{
		return Settings->IsVSyncEnabled();
	}
	return LoadForgeUserPrefs().bVSyncEnabled;
}

float UForgeSettingsLibrary::GetLiveFps()
{
	extern ENGINE_API float GAverageFPS;
	if (GAverageFPS > 0.1f)
	{
		return GAverageFPS;
	}

	const double DeltaTime = FApp::GetDeltaTime();
	return DeltaTime > 0.0001 ? static_cast<float>(1.0 / DeltaTime) : 60.0f;
}

float UForgeSettingsLibrary::GetLiveFrameTimeMs()
{
	extern ENGINE_API float GAverageMS;
	if (GAverageMS > 0.01f)
	{
		return GAverageMS;
	}

	const float LiveFps = GetLiveFps();
	if (LiveFps > 0.1f)
	{
		return 1000.0f / LiveFps;
	}

	const double DeltaTime = FApp::GetDeltaTime();
	return DeltaTime > 0.0 ? static_cast<float>(DeltaTime * 1000.0) : 16.67f;
}

EForgeGraphicsQuality UForgeSettingsLibrary::AutoDetectOptimalQuality()
{
	UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings();
	if (!Settings)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("UGameUserSettings unavailable; defaulting auto-detected quality to Medium."));
		return EForgeGraphicsQuality::Medium;
	}

	Settings->RunHardwareBenchmark();

	int32 RecommendedLevel = Settings->GetOverallScalabilityLevel();
	if (RecommendedLevel < 0)
	{
		// When CPU and GPU benchmark buckets differ, derive a balanced GPU-centric tier.
		const int32 GpuBucketSum =
			Settings->GetShadowQuality() +
			Settings->GetGlobalIlluminationQuality() +
			Settings->GetReflectionQuality() +
			Settings->GetPostProcessingQuality() +
			Settings->GetVisualEffectQuality() +
			Settings->GetFoliageQuality();
		RecommendedLevel = GpuBucketSum / 6;
	}

	// Clamp to 0..3 (Low..Epic) so mid-tier or older GPUs never get locked into Cinematic.
	const int32 ClampedLevel = FMath::Clamp(RecommendedLevel, 0, 3);
	ApplyGraphicsQualityLevel(ClampedLevel, true);

	UE_LOG(LogForgeBridge, Log, TEXT("Hardware benchmark complete (CPU=%.1f, GPU=%.1f) -> selected quality level %d."),
		Settings->GetLastCPUBenchmarkResult(), Settings->GetLastGPUBenchmarkResult(), ClampedLevel);

	return static_cast<EForgeGraphicsQuality>(ClampedLevel);
}

void UForgeSettingsLibrary::ApplySavedPrefsOnStartup()
{
	const FForgeUserPrefs Prefs = LoadForgeUserPrefs();

	// Stage VSync and FPS cap first, then commit & apply live GPU CVars in one pass.
	SetVSyncEnabled(Prefs.bVSyncEnabled, false);
	SetFrameRateLimit(Prefs.FrameRateLimit, false);
	ApplyGraphicsQualityPreset(Prefs.GraphicsQuality, true);

	UE_LOG(LogForgeBridge, Log, TEXT("Applied saved ForgeUserPrefs on startup (Quality=%d, VSync=%s, MaxFPS=%.0f)."),
		static_cast<int32>(Prefs.GraphicsQuality),
		Prefs.bVSyncEnabled ? TEXT("On") : TEXT("Off"),
		Prefs.FrameRateLimit);
}

bool UForgeSettingsLibrary::SetFrameRateLimit(float MaxFps, bool bApplyImmediately)
{
	const float SanitizedMaxFps = FMath::Max(0.0f, MaxFps);

	UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings();
	if (!Settings)
	{
		return false;
	}

	Settings->SetFrameRateLimit(SanitizedMaxFps);
	if (bApplyImmediately)
	{
		Settings->ApplySettings(false);
		Settings->SaveSettings();
	}

	ForgeSettingsInternal::SetConsoleVarFloat(TEXT("t.MaxFPS"), SanitizedMaxFps);

	FForgeUserPrefs Prefs = LoadForgeUserPrefs();
	Prefs.FrameRateLimit = SanitizedMaxFps;
	SaveForgeUserPrefs(Prefs);
	return true;
}

float UForgeSettingsLibrary::GetFrameRateLimit()
{
	if (const UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings())
	{
		return FMath::Max(0.0f, Settings->GetFrameRateLimit());
	}
	return FMath::Max(0.0f, LoadForgeUserPrefs().FrameRateLimit);
}

float UForgeSettingsLibrary::GetScreenPercentage()
{
	if (const IConsoleVariable* CVar = IConsoleManager::Get().FindConsoleVariable(TEXT("r.ScreenPercentage")))
	{
		const float Value = CVar->GetFloat();
		if (Value > 0.0f)
		{
			return Value;
		}
	}
	return 100.0f;
}

FString UForgeSettingsLibrary::GetLumenModeLabel()
{
	const IConsoleVariable* GiCVar = IConsoleManager::Get().FindConsoleVariable(TEXT("r.DynamicGlobalIlluminationMethod"));
	const IConsoleVariable* MeshSdfCVar = IConsoleManager::Get().FindConsoleVariable(TEXT("r.Lumen.TraceMeshSDFs"));

	const int32 GiMethod = GiCVar ? GiCVar->GetInt() : 0;
	const int32 TraceMeshSdfs = MeshSdfCVar ? MeshSdfCVar->GetInt() : 0;

	if (GiMethod != 1)
	{
		return TEXT("OFF");
	}
	return (TraceMeshSdfs > 0) ? TEXT("FULL") : TEXT("FAST");
}

float UForgeSettingsLibrary::GetProcessMemoryMB()
{
	const FPlatformMemoryStats MemStats = FPlatformMemory::GetStats();
	return static_cast<float>(static_cast<double>(MemStats.UsedPhysical) / (1024.0 * 1024.0));
}

int32 UForgeSettingsLibrary::GetVisibleSkillBarCount()
{
	return FMath::Clamp(LoadForgeUserPrefs().VisibleSkillBarCount, 1, 6);
}

int32 UForgeSettingsLibrary::SetVisibleSkillBarCount(int32 BarCount)
{
	const int32 Clamped = FMath::Clamp(BarCount, 1, 6);
	FForgeUserPrefs Prefs = LoadForgeUserPrefs();
	Prefs.VisibleSkillBarCount = Clamped;
	SaveForgeUserPrefs(Prefs);
	return Clamped;
}

namespace ForgeSettingsInternal
{
	static bool bHasCachedPrefs = false;
	static FString CachedPrefsPath;
	static FForgeUserPrefs CachedPrefs;
}

FForgeUserPrefs UForgeSettingsLibrary::LoadForgeUserPrefs()
{
	const FString FilePath = GetUserPrefsFilePath();
	if (ForgeSettingsInternal::bHasCachedPrefs && ForgeSettingsInternal::CachedPrefsPath == FilePath)
	{
		return ForgeSettingsInternal::CachedPrefs;
	}

	FForgeUserPrefs Prefs;

	FString JsonText;
	if (!FPaths::FileExists(FilePath) || !FFileHelper::LoadFileToString(JsonText, *FilePath))
	{
		ForgeSettingsInternal::CachedPrefs = Prefs;
		ForgeSettingsInternal::CachedPrefsPath = FilePath;
		ForgeSettingsInternal::bHasCachedPrefs = true;
		return Prefs;
	}

	TSharedPtr<FJsonObject> RootObj;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(JsonText);
	if (!FJsonSerializer::Deserialize(Reader, RootObj) || !RootObj.IsValid())
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Failed to parse ForgeUserPrefs.json; using defaults."));
		return Prefs;
	}

	double BarCountNum = 2.0;
	if (RootObj->TryGetNumberField(TEXT("visible_skill_bars"), BarCountNum))
	{
		Prefs.VisibleSkillBarCount = FMath::Clamp(static_cast<int32>(BarCountNum), 1, 6);
	}

	double QualityNum = 1.0;
	if (RootObj->TryGetNumberField(TEXT("graphics_quality"), QualityNum))
	{
		Prefs.GraphicsQuality = static_cast<EForgeGraphicsQuality>(FMath::Clamp(static_cast<int32>(QualityNum), 0, 4));
	}

	bool bVSync = false;
	if (RootObj->TryGetBoolField(TEXT("vsync_enabled"), bVSync))
	{
		Prefs.bVSyncEnabled = bVSync;
	}

	double FrameRateLimitNum = 0.0;
	if (RootObj->TryGetNumberField(TEXT("frame_rate_limit"), FrameRateLimitNum))
	{
		Prefs.FrameRateLimit = FMath::Max(0.0f, static_cast<float>(FrameRateLimitNum));
	}

	ForgeSettingsInternal::CachedPrefs = Prefs;
	ForgeSettingsInternal::CachedPrefsPath = FilePath;
	ForgeSettingsInternal::bHasCachedPrefs = true;
	return Prefs;
}

bool UForgeSettingsLibrary::SaveForgeUserPrefs(const FForgeUserPrefs& Prefs)
{
	const FString FilePath = GetUserPrefsFilePath();
	ForgeSettingsInternal::CachedPrefs = Prefs;
	ForgeSettingsInternal::CachedPrefsPath = FilePath;
	ForgeSettingsInternal::bHasCachedPrefs = true;
	IFileManager::Get().MakeDirectory(*FPaths::GetPath(FilePath), true);

	TSharedRef<FJsonObject> RootObj = MakeShared<FJsonObject>();
	RootObj->SetNumberField(TEXT("visible_skill_bars"), FMath::Clamp(Prefs.VisibleSkillBarCount, 1, 6));
	RootObj->SetNumberField(TEXT("graphics_quality"), FMath::Clamp(static_cast<int32>(Prefs.GraphicsQuality), 0, 4));
	RootObj->SetBoolField(TEXT("vsync_enabled"), Prefs.bVSyncEnabled);
	RootObj->SetNumberField(TEXT("frame_rate_limit"), static_cast<double>(FMath::Max(0.0f, Prefs.FrameRateLimit)));

	FString OutputString;
	const TSharedRef<TJsonWriter<>> Writer = TJsonWriterFactory<>::Create(&OutputString);
	if (!FJsonSerializer::Serialize(RootObj, Writer))
	{
		return false;
	}

	if (!FFileHelper::SaveStringToFile(OutputString, *FilePath, FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to write ForgeUserPrefs.json at %s"), *FilePath);
		return false;
	}

	return true;
}
