// Copyright Veldris Open Forge. MIT License.

#include "ForgeSettingsLibrary.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonObject.h"
#include "Engine/Engine.h"
#include "GameFramework/GameUserSettings.h"
#include "HAL/FileManager.h"
#include "Misc/App.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "Serialization/JsonWriter.h"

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

	UGameUserSettings* Settings = GEngine ? GEngine->GetGameUserSettings() : UGameUserSettings::GetGameUserSettings();
	if (!Settings)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("UGameUserSettings unavailable; cannot apply quality level %d."), ClampedLevel);
		return false;
	}

	Settings->SetOverallScalabilityLevel(ClampedLevel);
	if (bApplyImmediately)
	{
		Settings->ApplySettings(false);
		Settings->SaveSettings();
	}

	FForgeUserPrefs Prefs = LoadForgeUserPrefs();
	Prefs.GraphicsQuality = static_cast<EForgeGraphicsQuality>(ClampedLevel);
	SaveForgeUserPrefs(Prefs);

	UE_LOG(LogForgeBridge, Log, TEXT("Applied UE5 Graphics Quality Preset: %d"), ClampedLevel);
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

FForgeUserPrefs UForgeSettingsLibrary::LoadForgeUserPrefs()
{
	FForgeUserPrefs Prefs;
	const FString FilePath = GetUserPrefsFilePath();

	FString JsonText;
	if (!FPaths::FileExists(FilePath) || !FFileHelper::LoadFileToString(JsonText, *FilePath))
	{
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

	double QualityNum = 2.0;
	if (RootObj->TryGetNumberField(TEXT("graphics_quality"), QualityNum))
	{
		Prefs.GraphicsQuality = static_cast<EForgeGraphicsQuality>(FMath::Clamp(static_cast<int32>(QualityNum), 0, 4));
	}

	bool bVSync = true;
	if (RootObj->TryGetBoolField(TEXT("vsync_enabled"), bVSync))
	{
		Prefs.bVSyncEnabled = bVSync;
	}

	return Prefs;
}

bool UForgeSettingsLibrary::SaveForgeUserPrefs(const FForgeUserPrefs& Prefs)
{
	const FString FilePath = GetUserPrefsFilePath();
	IFileManager::Get().MakeDirectory(*FPaths::GetPath(FilePath), true);

	TSharedRef<FJsonObject> RootObj = MakeShared<FJsonObject>();
	RootObj->SetNumberField(TEXT("visible_skill_bars"), FMath::Clamp(Prefs.VisibleSkillBarCount, 1, 6));
	RootObj->SetNumberField(TEXT("graphics_quality"), FMath::Clamp(static_cast<int32>(Prefs.GraphicsQuality), 0, 4));
	RootObj->SetBoolField(TEXT("vsync_enabled"), Prefs.bVSyncEnabled);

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
