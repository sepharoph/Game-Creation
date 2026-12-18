#pragma once
#include "CoreMinimal.h"
#include "Subsystems/GameInstanceSubsystem.h"
#include "ForgeRpgSystemsSubsystem.generated.h"

UENUM(BlueprintType)
enum class EForgeRpgPanel : uint8 { Professions, Character, RaidBosses };

UCLASS(BlueprintType)
class FORGEBRIDGE_API UForgeRpgSystemsSubsystem : public UGameInstanceSubsystem
{
    GENERATED_BODY()
public:
    virtual void Initialize(FSubsystemCollectionBase& Collection) override;
    UFUNCTION(BlueprintCallable, Category="ForgeBridge|RPG") void ReloadManifests();
    UFUNCTION(BlueprintPure, Category="ForgeBridge|RPG") FString GetPanelTitle(EForgeRpgPanel Panel) const;
    UFUNCTION(BlueprintPure, Category="ForgeBridge|RPG") TArray<FString> GetPanelLines(EForgeRpgPanel Panel) const;
    UFUNCTION(BlueprintPure, Category="ForgeBridge|RPG") bool AreManifestsLoaded() const { return bLoaded; }
    UFUNCTION(BlueprintPure, Category="ForgeBridge|RPG") FString GetLoadStatus() const { return LoadStatus; }
private:
    bool LoadJson(const FString& RelativePath, TSharedPtr<FJsonObject>& OutRoot, FString& OutError) const;
    void BuildProfessionLines(const TSharedPtr<FJsonObject>& Root);
    void BuildGearLines(const TSharedPtr<FJsonObject>& Root);
    void BuildRaidLines(const TSharedPtr<FJsonObject>& Root);
    TArray<FString> ProfessionLines, CharacterLines, RaidLines;
    FString LoadStatus;
    bool bLoaded = false;
};
