// Copyright Veldris Open Forge. MIT License.

#include "ForgeHousingLibrary.h"
#include "ForgeBridgeModule.h"

#include "Dom/JsonValue.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

#include <cmath>

FString UForgeHousingLibrary::ResolveEstatesCatalogPath()
{
	// Cross-platform candidate paths covering repo root, Content/-relative, and packaged Data/ layouts.
	const TArray<FString> Candidates = {
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT("game_data"), TEXT("housing"), TEXT("estates_catalog.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("housing"), TEXT("estates_catalog.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), TEXT(".."), TEXT("game_data"), TEXT("housing"), TEXT("estates_catalog.json"))),
		FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectContentDir(), TEXT("Data"), TEXT("estates_catalog.json")))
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

bool UForgeHousingLibrary::LoadEstatesCatalogJson(FString& OutRawJson)
{
	OutRawJson.Reset();

	const FString CatalogPath = ResolveEstatesCatalogPath();
	if (!FPaths::FileExists(CatalogPath))
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Estates catalog JSON not found at: %s"), *CatalogPath);
		return false;
	}

	FString LoadedText;
	if (!FFileHelper::LoadFileToString(LoadedText, *CatalogPath))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to read estates catalog JSON file: %s"), *CatalogPath);
		return false;
	}

	TSharedPtr<FJsonValue> RootValue;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(LoadedText);
	if (!FJsonSerializer::Deserialize(Reader, RootValue) || !RootValue.IsValid())
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Invalid JSON syntax in estates catalog file: %s"), *CatalogPath);
		return false;
	}

	OutRawJson = MoveTemp(LoadedText);
	UE_LOG(LogForgeBridge, Log, TEXT("Loaded estates catalog JSON (%d chars) from %s"), OutRawJson.Len(), *CatalogPath);
	return true;
}

FForgeEstateSafePreview UForgeHousingLibrary::ComputeSafeExpansionPreview(int64 GoldStored, float MaxRoomFootprintM2)
{
	FForgeEstateSafePreview Preview;

	const int64 ClampedGold = FMath::Max<int64>(0, GoldStored);
	const float ClampedMaxRoomM2 = (FMath::IsFinite(MaxRoomFootprintM2) && MaxRoomFootprintM2 > 0.0f)
		? MaxRoomFootprintM2
		: 0.0f;

	// Matches Rust `housing_sim::PhysicalSafe::scale_3d_for_gold` & `footprint_m2_for_gold`:
	//   gold == 0 -> Rust Y-up [0.80, 0.70, 0.80]
	//   gold > 0  -> width_depth = 0.80 + 0.08 * (gold as f64).powf(0.23)
	//                height      = 0.70 + 0.055 * (gold as f64).powf(0.21)
	float RustWidthDepth = 0.80f;
	float RustHeight = 0.70f;
	if (ClampedGold > 0)
	{
		const double GoldDouble = static_cast<double>(ClampedGold);
		RustWidthDepth = static_cast<float>(0.80 + (0.08 * std::pow(GoldDouble, 0.23)));
		RustHeight = static_cast<float>(0.70 + (0.055 * std::pow(GoldDouble, 0.21)));
	}

	// Floor footprint area in square meters (matches `w * d`).
	const float FootprintM2 = RustWidthDepth * RustWidthDepth;

	Preview.GoldStored = ClampedGold;
	Preview.FootprintSquareMeters = FootprintM2;
	Preview.MaxRoomFootprintSquareMeters = ClampedMaxRoomM2;

	// Convert Rust Y-up scale (width_x, height_y, depth_z) to Unreal Z-up scale (X=width, Y=depth, Z=height).
	Preview.Scale3D = FVector(
		static_cast<double>(RustWidthDepth),
		static_cast<double>(RustWidthDepth),
		static_cast<double>(RustHeight));

	Preview.bExceedsRoomCapacity = FootprintM2 > ClampedMaxRoomM2;

	return Preview;
}

FString UForgeHousingLibrary::GetRedactedGuardLabel(const FForgePublicGuardInfo& Guard)
{
	if (!Guard.bTierRevealed)
	{
		return TEXT("Estate Guard");
	}

	switch (Guard.RevealedTier)
	{
	case EForgeHenchmanTier::MilitiaWatch:
		return TEXT("Militia Watch");
	case EForgeHenchmanTier::VeteranMercenary:
		return TEXT("Veteran Mercenary");
	case EForgeHenchmanTier::ArcaneSentinel:
		return TEXT("Arcane Sentinel");
	case EForgeHenchmanTier::ShadowBaneElite:
		return TEXT("Shadow-Bane Elite");
	case EForgeHenchmanTier::UnknownHidden:
	default:
		return TEXT("Estate Guard");
	}
}

float UForgeHousingLibrary::ComputeLockpickDialAngle(float MouseDeltaX, float CurrentAngleDeg)
{
	const float SafeCurrentAngle = FMath::IsFinite(CurrentAngleDeg) ? CurrentAngleDeg : 90.0f;
	const float SafeMouseDelta = FMath::IsFinite(MouseDeltaX) ? MouseDeltaX : 0.0f;
	return FMath::Clamp(SafeCurrentAngle + SafeMouseDelta, 0.0f, 180.0f);
}

void UForgeHousingLibrary::ComputeBankerUsagePercent(const FForgeBankerState& State, float& OutGoldPercent, float& OutSlotPercent)
{
	if (State.GoldCap > 0)
	{
		const double GoldRatio = static_cast<double>(FMath::Max<int64>(0, State.GoldStored))
			/ static_cast<double>(State.GoldCap);
		OutGoldPercent = FMath::Clamp(static_cast<float>(GoldRatio), 0.0f, 1.0f);
	}
	else
	{
		OutGoldPercent = State.GoldStored > 0 ? 1.0f : 0.0f;
	}

	if (State.ItemSlotCap > 0)
	{
		const float SlotRatio = static_cast<float>(FMath::Max(0, State.ItemSlotsUsed))
			/ static_cast<float>(State.ItemSlotCap);
		OutSlotPercent = FMath::Clamp(SlotRatio, 0.0f, 1.0f);
	}
	else
	{
		OutSlotPercent = State.ItemSlotsUsed > 0 ? 1.0f : 0.0f;
	}
}
