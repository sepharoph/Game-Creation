#include "ForgeRpgSystemsSubsystem.h"
#include "Dom/JsonObject.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"

void UForgeRpgSystemsSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
    Super::Initialize(Collection);
    ReloadManifests();
}

bool UForgeRpgSystemsSubsystem::LoadJson(const FString& RelativePath, TSharedPtr<FJsonObject>& OutRoot, FString& OutError) const
{
    const FString Path = FPaths::ConvertRelativePathToFull(FPaths::Combine(FPaths::ProjectDir(), TEXT(".."), RelativePath));
    FString Json;
    if (!FFileHelper::LoadFileToString(Json, *Path)) { OutError = FString::Printf(TEXT("Missing manifest: %s"), *Path); return false; }
    const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(Json);
    if (!FJsonSerializer::Deserialize(Reader, OutRoot) || !OutRoot.IsValid()) { OutError = FString::Printf(TEXT("Invalid JSON manifest: %s"), *Path); return false; }
    return true;
}

void UForgeRpgSystemsSubsystem::ReloadManifests()
{
    ProfessionLines.Reset(); CharacterLines.Reset(); RaidLines.Reset();
    TSharedPtr<FJsonObject> Craft, Gear; FString Error;
    if (!LoadJson(TEXT("game_data/crafting/professions_and_mines_manifest.json"), Craft, Error)) { LoadStatus = Error; bLoaded = false; return; }
    if (!LoadJson(TEXT("game_data/gear_raids/gear_enchanting_and_bosses_manifest.json"), Gear, Error)) { LoadStatus = Error; bLoaded = false; return; }
    BuildProfessionLines(Craft); BuildGearLines(Gear); BuildRaidLines(Gear);
    bLoaded = true; LoadStatus = TEXT("Loaded canonical Rust gameplay manifests.");
}

void UForgeRpgSystemsSubsystem::BuildProfessionLines(const TSharedPtr<FJsonObject>& Root)
{
    ProfessionLines.Add(TEXT("13 universal professions — uniform and tool required"));
    const TArray<TSharedPtr<FJsonValue>>* Items = nullptr;
    if (Root->TryGetArrayField(TEXT("professions"), Items) && Items)
        for (const auto& Value : *Items) { const auto O=Value->AsObject(); if (!O.IsValid()) continue; FString Name, Cat, Uniform, Tool, Note; O->TryGetStringField(TEXT("name"),Name); O->TryGetStringField(TEXT("category"),Cat); O->TryGetStringField(TEXT("uniform"),Uniform); O->TryGetStringField(TEXT("tool"),Tool); O->TryGetStringField(TEXT("notes"),Note); ProfessionLines.Add(FString::Printf(TEXT("%s (%s) — %s, %s. %s"),*Name,*Cat,*Uniform,*Tool,*Note)); }
    ProfessionLines.Add(TEXT("")); ProfessionLines.Add(TEXT("Six named mines"));
    if (Root->TryGetArrayField(TEXT("named_map_mines"), Items) && Items)
        for (const auto& Value : *Items) { const auto O=Value->AsObject(); if (!O.IsValid()) continue; FString Name,Region,Ore; bool PvP=false; O->TryGetStringField(TEXT("name"),Name); O->TryGetStringField(TEXT("region"),Region); O->TryGetStringField(TEXT("primary_ore"),Ore); O->TryGetBoolField(TEXT("contested_pvp"),PvP); ProfessionLines.Add(FString::Printf(TEXT("%s — %s; %s%s"),*Name,*Region,*Ore,PvP?TEXT(" [contested PvP]"):TEXT(""))); }
    ProfessionLines.Add(TEXT("Meal and elixir buffs are limited to one active each."));
}

void UForgeRpgSystemsSubsystem::BuildGearLines(const TSharedPtr<FJsonObject>& Root)
{
    CharacterLines.Add(TEXT("CHARACTER • GEAR • ENCHANTING"));
    const auto Eq=Root->GetObjectField(TEXT("equipment_progression"));
    const auto Tiers=Eq->GetArrayField(TEXT("tier_levels")); FString TierText;
    for (const auto& V:Tiers) { if(!TierText.IsEmpty()) TierText+=TEXT(", "); TierText+=FString::FromInt((int32)V->AsNumber()); }
    CharacterLines.Add(TEXT("Gear tiers: ")+TierText);
    CharacterLines.Add(TEXT("Armor weights: Cloth, Leather, Plate; five slots; set bonuses begin at level 30."));
    const auto W=Root->GetObjectField(TEXT("weapon_system")); FString Cap;
    W->TryGetStringField(TEXT("wow_proficiency_cap_formula"),Cap); CharacterLines.Add(TEXT("Weapon proficiency: ")+Cap);
    const auto En=Root->GetObjectField(TEXT("high_stakes_enchanting")); const TArray<TSharedPtr<FJsonValue>>* Chances=nullptr;
    if (En->TryGetArrayField(TEXT("break_chance_percent_by_current_level"),Chances) && Chances) { FString S; for(int32 I=0;I<Chances->Num();++I){if(I)S+=TEXT(" / ");S+=FString::SanitizeFloat((float)(*Chances)[I]->AsNumber());} CharacterLines.Add(TEXT("Break chance by current enchant (+0..+14): ")+S+TEXT("%")); }
    FString Behavior; En->TryGetStringField(TEXT("break_behavior"),Behavior); CharacterLines.Add(Behavior);
}

void UForgeRpgSystemsSubsystem::BuildRaidLines(const TSharedPtr<FJsonObject>& Root)
{
    RaidLines.Add(TEXT("EPIC RAID BOSSES • multi-day respawns")); const TArray<TSharedPtr<FJsonValue>>* Items=nullptr;
    if(Root->TryGetArrayField(TEXT("multi_day_raid_bosses"),Items)&&Items) for(const auto& V:*Items){const auto O=V->AsObject();if(!O.IsValid())continue;FString Name,Tier,Jewel,Quest;O->TryGetStringField(TEXT("name"),Name);O->TryGetStringField(TEXT("tier"),Tier);O->TryGetStringField(TEXT("iconic_jewel"),Jewel);O->TryGetStringField(TEXT("entry_quest"),Quest);const auto Group=O->GetArrayField(TEXT("group_size"));const auto Resp=O->GetArrayField(TEXT("respawn_hours_window"));RaidLines.Add(FString::Printf(TEXT("%s (%s), Lv %d — %d–%d players; respawn %d–%d h; %s%s"),*Name,*Tier,(int32)O->GetNumberField(TEXT("level")),(int32)Group[0]->AsNumber(),(int32)Group[1]->AsNumber(),(int32)Resp[0]->AsNumber(),(int32)Resp[1]->AsNumber(),*Jewel,Quest.IsEmpty()?TEXT(""):*(TEXT("; attunement: ")+Quest)));}
}

FString UForgeRpgSystemsSubsystem::GetPanelTitle(EForgeRpgPanel Panel) const
{
    switch(Panel){case EForgeRpgPanel::Professions:return TEXT("Professions • Mines • Buffs");case EForgeRpgPanel::Character:return TEXT("Character • Gear • Enchanting");default:return TEXT("Raid Bosses");}
}
TArray<FString> UForgeRpgSystemsSubsystem::GetPanelLines(EForgeRpgPanel Panel) const
{
    if(!bLoaded)return {LoadStatus}; switch(Panel){case EForgeRpgPanel::Professions:return ProfessionLines;case EForgeRpgPanel::Character:return CharacterLines;default:return RaidLines;}
}
