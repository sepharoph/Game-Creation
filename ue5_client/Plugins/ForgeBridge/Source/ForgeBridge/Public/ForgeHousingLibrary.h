// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Kismet/BlueprintFunctionLibrary.h"
#include "ForgeHousingTypes.h"
#include "ForgeHousingLibrary.generated.h"

/**
 * Blueprint function library for Veldris Open-World Housing, capped Town Bankers,
 * fog-of-war Estate Guards, expanding Physical Safes, and Skyrim-style lockpicking widgets.
 */
UCLASS()
class FORGEBRIDGE_API UForgeHousingLibrary : public UBlueprintFunctionLibrary
{
	GENERATED_BODY()

public:
	/** Resolve the cross-platform path to `../game_data/housing/estates_catalog.json`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Housing")
	static FString ResolveEstatesCatalogPath();

	/**
	 * Load raw JSON text from `../game_data/housing/estates_catalog.json` via
	 * `FPaths::Combine(FPaths::ProjectDir(), ...)` and validate JSON syntax.
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Housing")
	static bool LoadEstatesCatalogJson(FString& OutRawJson);

	/**
	 * Compute real-time 3D Physical Safe scaling (Unreal Z-up) and room-fit warning
	 * matching the Rust `housing_sim::PhysicalSafe` wealth expansion curve.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Housing|Safe")
	static FForgeEstateSafePreview ComputeSafeExpansionPreview(int64 GoldStored, float MaxRoomFootprintM2);

	/**
	 * Enforce the hidden-security fog-of-war UI rule: returns "Estate Guard" while
	 * unrevealed, or the true henchman tier label once combat reveals it.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Housing|Guards")
	static FString GetRedactedGuardLabel(const FForgePublicGuardInfo& Guard);

	/**
	 * Advance a Skyrim-style lockpick dial angle by `MouseDeltaX` and clamp cleanly
	 * to `[0.0, 180.0]` degrees for smooth UMG rotation.
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Housing|Lockpicking")
	static float ComputeLockpickDialAngle(float MouseDeltaX, float CurrentAngleDeg);

	/**
	 * Compute normalized Town Banker capacity ratios in `[0.0, 1.0]` ready for
	 * UMG ProgressBar widgets (`OutGoldPercent`, `OutSlotPercent`).
	 */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Housing|Banker")
	static void ComputeBankerUsagePercent(const FForgeBankerState& State, float& OutGoldPercent, float& OutSlotPercent);
};
