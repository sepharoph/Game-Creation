// Copyright Veldris Open Forge. MIT License.

#include "FateHud.h"

#include "Algo/Sort.h"
#include "Camera/PlayerCameraManager.h"
#include "Containers/ArrayView.h"
#include "Engine/Canvas.h"
#include "Engine/Engine.h"
#include "Engine/Font.h"
#include "Engine/GameInstance.h"
#include "Engine/World.h"
#include "ForgeMmoSubsystem.h"
#include "ForgePlayerCharacter.h"
#include "ForgeQuestNpcSubsystem.h"
#include "ForgeRpgSystemsSubsystem.h"
#include "GameFramework/Pawn.h"
#include "GameFramework/PlayerController.h"
#include "HAL/PlatformTime.h"
#include "HAL/UnrealMemory.h"
#include "InputCoreTypes.h"
#include "Misc/App.h"

namespace FateHudPalette
{
	static const FLinearColor PanelBg(0.05f, 0.05f, 0.08f, 0.86f);
	static const FLinearColor TelemetryStripBg(0.03f, 0.03f, 0.05f, 0.72f);
	static const FLinearColor SlotBg(0.07f, 0.07f, 0.10f, 0.92f);
	static const FLinearColor GoldBorder(0.76f, 0.60f, 0.25f, 0.94f);
	static const FLinearColor SubtleBorder(0.38f, 0.31f, 0.17f, 0.85f);
	static const FLinearColor TitleGold(0.95f, 0.80f, 0.40f, 1.0f);
	static const FLinearColor ParchmentText(0.92f, 0.89f, 0.80f, 1.0f);
	static const FLinearColor MutedText(0.70f, 0.68f, 0.62f, 0.95f);
	static const FLinearColor OnlineGreen(0.28f, 0.88f, 0.45f, 1.0f);
	static const FLinearColor OfflineAmber(0.95f, 0.56f, 0.22f, 1.0f);
	static const FLinearColor FpsRed(0.95f, 0.28f, 0.26f, 1.0f);

	// Interactive WoW action bar hover, GCD sweep & cast flash tones
	static const FLinearColor HoverGoldBorder(1.00f, 0.88f, 0.36f, 1.00f);
	static const FLinearColor HoverGoldFill(0.95f, 0.80f, 0.35f, 0.14f);
	static const FLinearColor CastFlashGoldFill(1.00f, 0.86f, 0.32f, 0.44f);
	static const FLinearColor CastFlashGoldBorder(1.00f, 0.94f, 0.56f, 1.00f);
	static const FLinearColor GcdSweepOverlay(0.02f, 0.02f, 0.04f, 0.72f);
	static const FLinearColor GcdSweepEdge(0.96f, 0.78f, 0.30f, 0.92f);

	// Lore book parchment & leather tones
	static const FLinearColor BookDimBackdrop(0.02f, 0.02f, 0.03f, 0.64f);
	static const FLinearColor BookLeatherCover(0.18f, 0.10f, 0.06f, 0.97f);
	static const FLinearColor BookParchment(0.91f, 0.85f, 0.72f, 0.98f);
	static const FLinearColor BookSpineShadow(0.62f, 0.54f, 0.41f, 0.85f);
	static const FLinearColor BookInk(0.14f, 0.10f, 0.06f, 1.0f);
	static const FLinearColor BookInkMuted(0.36f, 0.26f, 0.16f, 1.0f);

	// Floating WoW Quest Markers, SWTOR Dialogue Wheel & Lv. 1-60 XP Bar tones
	static const FLinearColor QuestGoldBang(1.00f, 0.85f, 0.16f, 1.00f);
	static const FLinearColor QuestPurpleBang(0.78f, 0.44f, 1.00f, 1.00f);
	static const FLinearColor QuestSilverQuestion(0.84f, 0.88f, 0.94f, 1.00f);
	static const FLinearColor QuestGoldQuestion(1.00f, 0.90f, 0.28f, 1.00f);
	static const FLinearColor DropShadow(0.02f, 0.02f, 0.03f, 0.92f);

	static const FLinearColor ToneVanguardGold(0.96f, 0.78f, 0.28f, 1.00f);
	static const FLinearColor ToneTacticalCrimson(0.90f, 0.30f, 0.26f, 1.00f);
	static const FLinearColor ToneCompassionateEmerald(0.28f, 0.86f, 0.54f, 1.00f);

	static const FLinearColor XpTrackBg(0.06f, 0.04f, 0.10f, 0.92f);
	static const FLinearColor XpPurpleFill(0.46f, 0.18f, 0.76f, 0.94f);
	static const FLinearColor XpPurpleSheen(0.70f, 0.42f, 0.98f, 0.52f);
	static const FLinearColor XpMasterGoldFill(0.86f, 0.66f, 0.20f, 0.95f);
}

AFateHud::AFateHud()
{
	PrimaryActorTick.bCanEverTick = true;
	FMemory::Memzero(FrameTimeHistoryMs, sizeof(FrameTimeHistoryMs));
	InitializeCachedLabels();
}

void AFateHud::BeginPlay()
{
	Super::BeginPlay();

	InitializeCachedLabels();
	VisibleSkillBarCount = FMath::Clamp(UForgeSettingsLibrary::GetVisibleSkillBarCount(), 1, 6);
	ActiveGraphicsQuality = UForgeSettingsLibrary::GetGraphicsQualityPreset();
	EnsureLoreBooksLoaded();
	RefreshCachedTelemetry(true);
}

void AFateHud::InitializeCachedLabels()
{
	if (bCachedLabelsInitialized)
	{
		return;
	}
	bCachedLabelsInitialized = true;

	CachedPlateTitle = TEXT("FATE OF THE FUTURE - World of Veldris");
	CachedCollapsedControlsLabel = TEXT("[H] Controls | [K] Keys | [L] Paths");

	CachedHelpLines.Reset();
	CachedHelpLines.Reserve(6);
	CachedHelpLines.Add(TEXT("WOW CONTROLS  ([H] Hide | [K] Keybinds | [L] 4 Paths)"));
	CachedHelpLines.Add(TEXT("W/S Move & Backpedal | A/D Turn (Strafe w/ RMB) | Q/E Strafe"));
	CachedHelpLines.Add(TEXT("LMB Orbit Camera | RMB Steer | LMB+RMB Run | NumLock/MMB Auto-Run"));
	CachedHelpLines.Add(TEXT("Space Jump | Scroll/V 1st-3rd | 1-6 or Click Cast | PgUp/PgDn Bars"));
	CachedHelpLines.Add(TEXT("F Interact/Close NPC | 1-3 Dialogue | L 4 Lv.1-60 Paths"));
	CachedHelpLines.Add(TEXT("Ins/Del Quality | Home Auto-Opt | End FPS Cap | B 46 Books ([ / ] , / .)"));

	CachedKeybindsTitle = TEXT("WORLD OF VELDRIS - WOW KEYBINDS REFERENCE  ([K] Close)");
	CachedKeybindsLeftHeader = TEXT("MOVEMENT, CAMERA & NPC DIALOGUE");
	CachedKeybindsRightHeader = TEXT("ACTION BARS, GRAPHICS & ARCHIVE");
	CachedKeybindsFooter = TEXT("Tip: Press [F] or click any floating ! / ? NPC marker for SWTOR 3-Choice Dialogue; press [F]/[Tab]/[Backspace] or click [X] to close.");

	CachedKeybindsLeftLines.Reset();
	CachedKeybindsLeftLines.Reserve(11);
	CachedKeybindsLeftLines.Add(TEXT("W / S           : Move Forward / Backpedal"));
	CachedKeybindsLeftLines.Add(TEXT("A / D           : Turn Left / Right (Strafe w/ RMB)"));
	CachedKeybindsLeftLines.Add(TEXT("Q / E           : Strafe Left / Right"));
	CachedKeybindsLeftLines.Add(TEXT("LMB Drag        : Orbit Camera Freely"));
	CachedKeybindsLeftLines.Add(TEXT("RMB Drag        : Steer Character & Camera"));
	CachedKeybindsLeftLines.Add(TEXT("LMB + RMB       : Hold Both to Run Forward"));
	CachedKeybindsLeftLines.Add(TEXT("NumLock / MMB   : Toggle Auto-Run"));
	CachedKeybindsLeftLines.Add(TEXT("Space / Shift   : Jump / Sprint"));
	CachedKeybindsLeftLines.Add(TEXT("Scroll / V      : Smooth Zoom / 1st-3rd Toggle"));
	CachedKeybindsLeftLines.Add(TEXT("F / Click !/?   : Interact or Close NPC Dialogue"));
	CachedKeybindsLeftLines.Add(TEXT("1-3 / Tab / [X] : Dialogue Choice / Close Panel"));

	CachedKeybindsRightLines.Reset();
	CachedKeybindsRightLines.Reserve(11);
	CachedKeybindsRightLines.Add(TEXT("1 - 6 / Click   : Cast Bar 1 Skill (1.2s GCD)"));
	CachedKeybindsRightLines.Add(TEXT("PageUp / PageDn : Add / Remove Action Bars (1-6)"));
	CachedKeybindsRightLines.Add(TEXT("Insert / Delete : Step Graphics Quality (+ / -)"));
	CachedKeybindsRightLines.Add(TEXT("Home            : Auto-Optimize GPU / TSR / Lumen"));
	CachedKeybindsRightLines.Add(TEXT("End             : Cycle FPS Cap (60/120/Uncapped)"));
	CachedKeybindsRightLines.Add(TEXT("F10             : Toggle VSync ON / OFF"));
	CachedKeybindsRightLines.Add(TEXT("L               : Toggle 4 Lv. 1-60 Leveling Paths"));
	CachedKeybindsRightLines.Add(TEXT("B               : Open / Close 46 Lore Books"));
	CachedKeybindsRightLines.Add(TEXT("[ / ]  &  , / . : Switch Lore Book / Turn Pages"));
	CachedKeybindsRightLines.Add(TEXT("H / K           : Toggle Controls Strip / Keybinds"));
	CachedKeybindsRightLines.Add(TEXT("Tab / Backspace : Close Dialogue or Active Overlay"));

	for (int32 BarIdx = 0; BarIdx < MaxSkillBars; ++BarIdx)
	{
		CachedBarBadgeLabels[BarIdx] = FString::Printf(TEXT("B%d"), BarIdx + 1);
		for (int32 SlotIdx = 0; SlotIdx < SlotsPerSkillBar; ++SlotIdx)
		{
			CachedKeybindLabels[BarIdx][SlotIdx] = GetSkillBarKeybindLabel(BarIdx, SlotIdx);
			CachedSkillSlotLabels[BarIdx][SlotIdx] = GetSkillSlotLabel(BarIdx, SlotIdx);
		}
	}
}

void AFateHud::EnsureLoreBooksLoaded()
{
	if (bAttemptedLoreLoad && LoadedBooks.Num() > 0)
	{
		return;
	}

	bAttemptedLoreLoad = true;
	UForgeLoreLibrary::LoadAllLoreBooks(LoadedBooks);

	if (LoadedBooks.Num() > 0)
	{
		CurrentBookIndex = FMath::Clamp(CurrentBookIndex, 0, LoadedBooks.Num() - 1);
	}
	else
	{
		CurrentBookIndex = 0;
	}
	CurrentSpreadIndex = 0;
}

void AFateHud::ShowStatusToast(const FString& Message)
{
	StatusToastMessage = Message;
	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : 0.0;
	StatusToastExpireTime = Now + static_cast<double>(FMath::Max(0.5f, StatusToastDurationSeconds));
}

void AFateHud::SetVisibleSkillBars(int32 Count)
{
	VisibleSkillBarCount = UForgeSettingsLibrary::SetVisibleSkillBarCount(FMath::Clamp(Count, 1, 6));
	RefreshCachedTelemetry(true);
	ShowStatusToast(FString::Printf(TEXT("Skill Bars: %d / 6"), VisibleSkillBarCount));
}

void AFateHud::StepGraphicsQuality(int32 Delta)
{
	const int32 CurrentLevel = static_cast<int32>(ActiveGraphicsQuality);
	const int32 ClampedNext = FMath::Clamp(CurrentLevel + Delta, 0, 4);
	const EForgeGraphicsQuality NextQuality = static_cast<EForgeGraphicsQuality>(ClampedNext);

	UForgeSettingsLibrary::ApplyGraphicsQualityPreset(NextQuality, true);
	ActiveGraphicsQuality = NextQuality;
	RefreshCachedTelemetry(true);

	ShowStatusToast(FString::Printf(TEXT("Graphics Quality: %s"), *GetGraphicsQualityLabel(ActiveGraphicsQuality)));
}

void AFateHud::RunAutoOptimizeGraphics()
{
	const EForgeGraphicsQuality DetectedQuality = UForgeSettingsLibrary::AutoDetectOptimalQuality();
	ActiveGraphicsQuality = DetectedQuality;
	RefreshCachedTelemetry(true);

	const FString QualityLabel = GetGraphicsQualityLabel(ActiveGraphicsQuality);
	const int32 RoundedScalePct = FMath::Clamp(FMath::RoundToInt(CachedScreenPercentage), 25, 200);
	const TCHAR* LumenDesc = TEXT("Full Lumen");
	if (CachedLumenModeLabel == TEXT("OFF"))
	{
		LumenDesc = TEXT("Lumen Off");
	}
	else if (CachedLumenModeLabel == TEXT("FAST"))
	{
		LumenDesc = TEXT("Fast Lumen");
	}

	ShowStatusToast(FString::Printf(
		TEXT("Auto-tuned GPU -> %s (%d%% TSR, %s)"),
		*QualityLabel,
		RoundedScalePct,
		LumenDesc));
}

void AFateHud::CycleFrameRateLimit()
{
	const float CurrentCap = UForgeSettingsLibrary::GetFrameRateLimit();
	float NextCap = 60.0f;
	if (CurrentCap <= 0.5f)
	{
		NextCap = 60.0f;
	}
	else if (CurrentCap < 90.0f)
	{
		NextCap = 120.0f;
	}
	else
	{
		NextCap = 0.0f;
	}

	UForgeSettingsLibrary::SetFrameRateLimit(NextCap, true);
	RefreshCachedTelemetry(true);

	const FString CapToast = (NextCap <= 0.5f)
		? TEXT("FPS Cap: Uncapped")
		: FString::Printf(TEXT("FPS Cap: %d FPS"), FMath::RoundToInt(NextCap));
	ShowStatusToast(CapToast);
}

void AFateHud::ToggleVSync()
{
	const bool bNewVSync = !UForgeSettingsLibrary::IsVSyncEnabled();
	UForgeSettingsLibrary::SetVSyncEnabled(bNewVSync, true);
	RefreshCachedTelemetry(true);

	ShowStatusToast(bNewVSync ? TEXT("VSync: ON") : TEXT("VSync: OFF"));
}

void AFateHud::ToggleLoreBookReader()
{
	if (!bBookReaderOpen)
	{
		EnsureLoreBooksLoaded();
		bKeybindsOverlayVisible = false;
		bLevelingPathsOverlayVisible = false;
		if (UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem())
		{
			QuestSub->CloseActiveDialogue();
		}
	}

	bBookReaderOpen = !bBookReaderOpen;
	if (bBookReaderOpen)
	{
		ShowStatusToast(LoadedBooks.Num() > 0
			? FString::Printf(TEXT("Lore Reader Opened (%d Books)"), LoadedBooks.Num())
			: TEXT("Lore Reader Opened (No Books Found)"));
	}
}

void AFateHud::NextLoreBook()
{
	EnsureLoreBooksLoaded();
	if (LoadedBooks.Num() <= 0)
	{
		return;
	}

	CurrentBookIndex = (CurrentBookIndex + 1) % LoadedBooks.Num();
	CurrentSpreadIndex = 0;
	ShowStatusToast(FString::Printf(TEXT("Book %d/%d: %s"), CurrentBookIndex + 1, LoadedBooks.Num(), *LoadedBooks[CurrentBookIndex].Title));
}

void AFateHud::PrevLoreBook()
{
	EnsureLoreBooksLoaded();
	if (LoadedBooks.Num() <= 0)
	{
		return;
	}

	CurrentBookIndex = (CurrentBookIndex - 1 + LoadedBooks.Num()) % LoadedBooks.Num();
	CurrentSpreadIndex = 0;
	ShowStatusToast(FString::Printf(TEXT("Book %d/%d: %s"), CurrentBookIndex + 1, LoadedBooks.Num(), *LoadedBooks[CurrentBookIndex].Title));
}

void AFateHud::NextLoreSpread()
{
	EnsureLoreBooksLoaded();
	if (!LoadedBooks.IsValidIndex(CurrentBookIndex))
	{
		return;
	}

	const int32 TotalPages = LoadedBooks[CurrentBookIndex].Pages.Num();
	const int32 TotalSpreads = FMath::Max(1, (TotalPages + 1) / 2);
	if (CurrentSpreadIndex < TotalSpreads - 1)
	{
		++CurrentSpreadIndex;
	}
}

void AFateHud::PrevLoreSpread()
{
	EnsureLoreBooksLoaded();
	if (!LoadedBooks.IsValidIndex(CurrentBookIndex))
	{
		return;
	}

	if (CurrentSpreadIndex > 0)
	{
		--CurrentSpreadIndex;
	}
}

void AFateHud::ToggleHelpOverlay()
{
	bHelpOverlayVisible = !bHelpOverlayVisible;
}

void AFateHud::ToggleKeybindsOverlay()
{
	bKeybindsOverlayVisible = !bKeybindsOverlayVisible;
	if (bKeybindsOverlayVisible)
	{
		bBookReaderOpen = false;
		bLevelingPathsOverlayVisible = false;
		if (UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem())
		{
			QuestSub->CloseActiveDialogue();
		}
	}
}

void AFateHud::ToggleLevelingPathsOverlay()
{
	bLevelingPathsOverlayVisible = !bLevelingPathsOverlayVisible;
	if (bLevelingPathsOverlayVisible)
	{
		bBookReaderOpen = false;
		bKeybindsOverlayVisible = false;
		if (UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem())
		{
			QuestSub->CloseActiveDialogue();
		}
		RefreshQuestAndProgressionCache(false);
	}
}

UForgeQuestNpcSubsystem* AFateHud::GetQuestNpcSubsystem() const
{
	if (UGameInstance* GameInst = GetGameInstance())
	{
		return GameInst->GetSubsystem<UForgeQuestNpcSubsystem>();
	}
	return nullptr;
}

FVector AFateHud::GetPlayerWorldLocation() const
{
	if (const APlayerController* PC = GetOwningPlayerController())
	{
		if (const APawn* PlayerPawn = PC->GetPawn())
		{
			return PlayerPawn->GetActorLocation();
		}
	}
	return FVector::ZeroVector;
}

bool AFateHud::InteractWithNearestQuestNpc()
{
	UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!QuestSub)
	{
		return false;
	}

	FForgeSwtorDialogue OpenedDialogue;
	if (QuestSub->TryInteractWithNearestNpc(GetPlayerWorldLocation(), OpenedDialogue))
	{
		bBookReaderOpen = false;
		bKeybindsOverlayVisible = false;
		bLevelingPathsOverlayVisible = false;
		RefreshQuestAndProgressionCache(false);
		return true;
	}

	ShowStatusToast(TEXT("No quest NPC within range -- approach a Gold ! or Purple ! marker."));
	return false;
}

bool AFateHud::SelectSwtorDialogueChoice(int32 ChoiceIndex)
{
	UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!QuestSub || !QuestSub->IsDialogueOpen())
	{
		return false;
	}

	FString ResultToast;
	FForgeSwtorDialogue NextDialogue;
	bool bKeepDialogueOpen = false;
	const bool bHandled = QuestSub->SelectDialogueChoice(ChoiceIndex, ResultToast, NextDialogue, bKeepDialogueOpen);
	if (bHandled)
	{
		if (!ResultToast.IsEmpty())
		{
			ShowStatusToast(ResultToast);
		}
		RefreshQuestAndProgressionCache(false);
		RefreshCachedTelemetry(true);
	}
	return bHandled;
}

bool AFateHud::IsGlobalCooldownActive() const
{
	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : FPlatformTime::Seconds();
	return Now < GcdEndTimeSeconds;
}

float AFateHud::GetGlobalCooldownRemainingFraction() const
{
	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : FPlatformTime::Seconds();
	if (Now >= GcdEndTimeSeconds)
	{
		return 0.0f;
	}

	const double TotalDuration = FMath::Max(static_cast<double>(KINDA_SMALL_NUMBER), GcdEndTimeSeconds - GcdStartTimeSeconds);
	const double Remaining = GcdEndTimeSeconds - Now;
	return FMath::Clamp(static_cast<float>(Remaining / TotalDuration), 0.0f, 1.0f);
}

bool AFateHud::TriggerSkillSlotCast(int32 BarIndex, int32 SlotIndex)
{
	if (BarIndex < 0 || BarIndex >= MaxSkillBars || SlotIndex < 0 || SlotIndex >= SlotsPerSkillBar)
	{
		return false;
	}

	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : FPlatformTime::Seconds();
	if (Now < GcdEndTimeSeconds)
	{
		const float RemainingSec = FMath::Max(0.1f, static_cast<float>(GcdEndTimeSeconds - Now));
		ShowStatusToast(FString::Printf(TEXT("Global Cooldown (%.1fs)"), RemainingSec));
		return false;
	}

	GcdStartTimeSeconds = Now;
	GcdEndTimeSeconds = Now + static_cast<double>(GlobalCooldownSeconds);
	LastCastBarIndex = BarIndex;
	LastCastSlotIndex = SlotIndex;
	LastCastFlashEndTimeSeconds = Now + static_cast<double>(CastFlashDurationSeconds);

	const FString CastDisplayName = GetSkillCastDisplayName(BarIndex, SlotIndex);
	if (BarIndex == 0)
	{
		ShowStatusToast(FString::Printf(TEXT("Casting: %s [Slot %d]"), *CastDisplayName, SlotIndex + 1));
	}
	else
	{
		ShowStatusToast(FString::Printf(TEXT("Casting: %s [B%d Slot %d]"), *CastDisplayName, BarIndex + 1, SlotIndex + 1));
	}

	if (UGameInstance* GameInst = GetGameInstance())
	{
		if (UForgeMmoSubsystem* Mmo = GameInst->GetSubsystem<UForgeMmoSubsystem>())
		{
			if (Mmo->IsConnected())
			{
				const EForgeStarterSkill WireSkill =
					(SlotIndex == 1) ? EForgeStarterSkill::MageBolt : EForgeStarterSkill::FighterStrike;
				Mmo->SendCastStarterSkill(WireSkill, false, FForgeEntityId());
			}
		}
	}

	return true;
}

void AFateHud::ProcessHudHotkeys()
{
	APlayerController* PC = GetOwningPlayerController();
	if (!PC)
	{
		return;
	}

	// Data-driven RPG reference panels.
	if (PC->WasInputKeyJustPressed(EKeys::C)) ActiveRpgPanel = (ActiveRpgPanel == 1) ? INDEX_NONE : 1;
	else if (PC->WasInputKeyJustPressed(EKeys::P)) ActiveRpgPanel = (ActiveRpgPanel == 0) ? INDEX_NONE : 0;
	else if (PC->WasInputKeyJustPressed(EKeys::R)) ActiveRpgPanel = (ActiveRpgPanel == 2) ? INDEX_NONE : 2;


	// PIE-safe HUD controls (zero collision with UE 5.9 F1-F5 viewmode, F8 eject, F9 screenshot, F11 fullscreen)
	if (PC->WasInputKeyJustPressed(EKeys::PageUp))
	{
		SetVisibleSkillBars(FMath::Clamp(VisibleSkillBarCount + 1, 1, MaxSkillBars));
	}
	else if (PC->WasInputKeyJustPressed(EKeys::PageDown))
	{
		SetVisibleSkillBars(FMath::Clamp(VisibleSkillBarCount - 1, 1, MaxSkillBars));
	}

	if (PC->WasInputKeyJustPressed(EKeys::Delete))
	{
		StepGraphicsQuality(-1);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::Insert))
	{
		StepGraphicsQuality(1);
	}

	if (PC->WasInputKeyJustPressed(EKeys::Home))
	{
		RunAutoOptimizeGraphics();
	}
	else if (PC->WasInputKeyJustPressed(EKeys::End))
	{
		CycleFrameRateLimit();
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F10))
	{
		ToggleVSync();
	}

	if (PC->WasInputKeyJustPressed(EKeys::B))
	{
		ToggleLoreBookReader();
	}

	if (bBookReaderOpen)
	{
		if (PC->WasInputKeyJustPressed(EKeys::LeftBracket))
		{
			PrevLoreBook();
		}
		else if (PC->WasInputKeyJustPressed(EKeys::RightBracket))
		{
			NextLoreBook();
		}

		if (PC->WasInputKeyJustPressed(EKeys::Comma))
		{
			PrevLoreSpread();
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Period))
		{
			NextLoreSpread();
		}
	}

	if (PC->WasInputKeyJustPressed(EKeys::H))
	{
		ToggleHelpOverlay();
	}

	if (PC->WasInputKeyJustPressed(EKeys::K))
	{
		ToggleKeybindsOverlay();
	}

	if (PC->WasInputKeyJustPressed(EKeys::L))
	{
		ToggleLevelingPathsOverlay();
	}

	UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	bool bDialogueOpen = (QuestSub != nullptr && QuestSub->IsDialogueOpen());

	// PIE-safe close keys (Tab / Backspace / Esc) so players are NEVER trapped in dialogue in PIE
	const bool bClosePressed =
		PC->WasInputKeyJustPressed(EKeys::Tab) ||
		PC->WasInputKeyJustPressed(EKeys::BackSpace) ||
		PC->WasInputKeyJustPressed(EKeys::Escape);

	if (bClosePressed)
	{
		if (bDialogueOpen && QuestSub)
		{
			QuestSub->CloseActiveDialogue();
			bDialogueOpen = false;
		}
		else if (bLevelingPathsOverlayVisible)
		{
			bLevelingPathsOverlayVisible = false;
		}
		else if (bKeybindsOverlayVisible)
		{
			bKeybindsOverlayVisible = false;
		}
		else if (bBookReaderOpen)
		{
			bBookReaderOpen = false;
		}
		else if (ActiveRpgPanel != INDEX_NONE)
		{
			ActiveRpgPanel = INDEX_NONE;
		}
	}

	if (!bBookReaderOpen && PC->WasInputKeyJustPressed(EKeys::F))
	{
		if (bDialogueOpen && QuestSub)
		{
			QuestSub->CloseActiveDialogue();
			bDialogueOpen = false;
		}
		else
		{
			InteractWithNearestQuestNpc();
			bDialogueOpen = (QuestSub != nullptr && QuestSub->IsDialogueOpen());
		}
	}

	// Auto-close SWTOR dialogue if player walks > 900 cm away from the active NPC
	if (bDialogueOpen && QuestSub)
	{
		const FForgeSwtorDialogue ActiveDlg = QuestSub->GetActiveDialogue();
		const TArray<FForgeQuestNpcInfo> Tracked = QuestSub->GetTrackedNpcs(GetPlayerWorldLocation());
		for (const FForgeQuestNpcInfo& Npc : Tracked)
		{
			if (Npc.NpcId == ActiveDlg.NpcId && Npc.DistanceToPlayerCm > 900.0f)
			{
				QuestSub->CloseActiveDialogue();
				bDialogueOpen = false;
				ShowStatusToast(TEXT("Walked out of conversation range."));
				break;
			}
		}
	}

	// SWTOR 3-Choice Dialogue Wheel hotkeys 1-3 take priority over Bar 1 skill casts while dialogue is open
	if (bDialogueOpen && !bBookReaderOpen && QuestSub)
	{
		const FForgeSwtorDialogue ActiveDialogue = QuestSub->GetActiveDialogue();
		if (PC->WasInputKeyJustPressed(EKeys::One) && ActiveDialogue.Choices.IsValidIndex(0))
		{
			SelectSwtorDialogueChoice(ActiveDialogue.Choices[0].ChoiceIndex);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Two) && ActiveDialogue.Choices.IsValidIndex(1))
		{
			SelectSwtorDialogueChoice(ActiveDialogue.Choices[1].ChoiceIndex);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Three) && ActiveDialogue.Choices.IsValidIndex(2))
		{
			SelectSwtorDialogueChoice(ActiveDialogue.Choices[2].ChoiceIndex);
		}
	}
	else if (!bBookReaderOpen && !bKeybindsOverlayVisible && !bLevelingPathsOverlayVisible)
	{
		// Bar 1 WoW hotkeys 1-6 (disabled while Lore Book modal or SWTOR dialogue is open)
		if (PC->WasInputKeyJustPressed(EKeys::One))
		{
			TriggerSkillSlotCast(0, 0);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Two))
		{
			TriggerSkillSlotCast(0, 1);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Three))
		{
			TriggerSkillSlotCast(0, 2);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Four))
		{
			TriggerSkillSlotCast(0, 3);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Five))
		{
			TriggerSkillSlotCast(0, 4);
		}
		else if (PC->WasInputKeyJustPressed(EKeys::Six))
		{
			TriggerSkillSlotCast(0, 5);
		}
	}
}

void AFateHud::RecordFrameTelemetrySample()
{
	const double DeltaSeconds = FApp::GetDeltaTime();
	if (DeltaSeconds <= 0.0)
	{
		return;
	}

	const float FrameTimeMs = FMath::Clamp(static_cast<float>(DeltaSeconds * 1000.0), 0.1f, 1000.0f);
	FrameTimeHistoryMs[FrameTimeWriteIndex] = FrameTimeMs;
	FrameTimeWriteIndex = (FrameTimeWriteIndex + 1) % PerfHistoryCapacity;
	if (FrameTimeSampleCount < PerfHistoryCapacity)
	{
		++FrameTimeSampleCount;
	}
}

void AFateHud::RefreshCachedTelemetry(bool bForce)
{
	const double NowSeconds = FPlatformTime::Seconds();
	if (!bForce && LastTelemetryRefreshTime >= 0.0 && (NowSeconds - LastTelemetryRefreshTime) < TelemetryRefreshIntervalSeconds)
	{
		return;
	}
	LastTelemetryRefreshTime = NowSeconds;

	// Compute smoothed FPS, frame time (ms), and real-time 1% Low FPS from fixed 120-frame ring buffer (zero heap allocs)
	const float LibFps = UForgeSettingsLibrary::GetLiveFps();
	const float LibFrameTimeMs = UForgeSettingsLibrary::GetLiveFrameTimeMs();

	if (FrameTimeSampleCount > 0)
	{
		float SortedMs[PerfHistoryCapacity];
		double SumMs = 0.0;
		const int32 SampleCount = FrameTimeSampleCount;

		for (int32 Idx = 0; Idx < SampleCount; ++Idx)
		{
			const float SampleMs = FrameTimeHistoryMs[Idx];
			SortedMs[Idx] = SampleMs;
			SumMs += static_cast<double>(SampleMs);
		}

		Algo::Sort(MakeArrayView(SortedMs, SampleCount));

		const float AvgMs = static_cast<float>(SumMs / static_cast<double>(SampleCount));
		CachedFrameTimeMs = (LibFrameTimeMs > 0.05f) ? LibFrameTimeMs : AvgMs;
		CachedSmoothedFps = (LibFps > 0.1f)
			? LibFps
			: ((AvgMs > KINDA_SMALL_NUMBER) ? (1000.0f / AvgMs) : 0.0f);

		const int32 SlowTailCount = FMath::Max(1, FMath::CeilToInt(static_cast<float>(SampleCount) * 0.01f));
		double WorstTailSumMs = 0.0;
		for (int32 Idx = SampleCount - SlowTailCount; Idx < SampleCount; ++Idx)
		{
			WorstTailSumMs += static_cast<double>(SortedMs[Idx]);
		}
		const float WorstTailAvgMs = static_cast<float>(WorstTailSumMs / static_cast<double>(SlowTailCount));
		const float RawOnePercentLow = (WorstTailAvgMs > KINDA_SMALL_NUMBER) ? (1000.0f / WorstTailAvgMs) : 0.0f;
		CachedOnePercentLowFps = FMath::Min(RawOnePercentLow, CachedSmoothedFps);
	}
	else
	{
		CachedFrameTimeMs = (LibFrameTimeMs > 0.05f) ? LibFrameTimeMs : 16.67f;
		CachedSmoothedFps = (LibFps > 0.1f) ? LibFps : 60.0f;
		CachedOnePercentLowFps = CachedSmoothedFps;
	}

	// Throttled engine & process telemetry queries (refreshed every 0.25s)
	ActiveGraphicsQuality = UForgeSettingsLibrary::GetGraphicsQualityPreset();
	CachedScreenPercentage = UForgeSettingsLibrary::GetScreenPercentage();
	CachedFrameRateLimit = UForgeSettingsLibrary::GetFrameRateLimit();
	CachedProcessMemoryMB = UForgeSettingsLibrary::GetProcessMemoryMB();
	bCachedVSyncEnabled = UForgeSettingsLibrary::IsVSyncEnabled();

	const FString RawLumenLabel = UForgeSettingsLibrary::GetLumenModeLabel();
	CachedLumenModeLabel = RawLumenLabel.IsEmpty() ? TEXT("OFF") : RawLumenLabel.ToUpper();

	// Throttled live Rust MMO status, wire codec label & camera mode reads
	bCachedMmoConnected = false;
	CachedWireCodecLabel = TEXT("CompactBinary");
	FString ZoneSuffix;
	if (UGameInstance* GameInst = GetGameInstance())
	{
		if (const UForgeMmoSubsystem* MmoSubsystem = GameInst->GetSubsystem<UForgeMmoSubsystem>())
		{
			bCachedMmoConnected = MmoSubsystem->IsConnected();
			const FString ActiveCodec = MmoSubsystem->GetActiveWireCodecLabel();
			if (!ActiveCodec.IsEmpty())
			{
				CachedWireCodecLabel = ActiveCodec;
			}
			if (bCachedMmoConnected && MmoSubsystem->HasJoined())
			{
				const FForgeZoneDescriptor ZoneDesc = MmoSubsystem->GetCurrentZone();
				if (!ZoneDesc.Name.IsEmpty())
				{
					ZoneSuffix = FString::Printf(TEXT(" - %s"), *ZoneDesc.Name);
				}
			}
		}
	}

	CachedMmoStatusText = bCachedMmoConnected
		? FString::Printf(TEXT("CONNECTED [%s] 127.0.0.1:8000%s"), *CachedWireCodecLabel, *ZoneSuffix)
		: FString::Printf(TEXT("OFFLINE [%s] - Local Sandbox"), *CachedWireCodecLabel);

	const TCHAR* CameraModeLabel = TEXT("3rd Person");
	if (const APlayerController* PC = GetOwningPlayerController())
	{
		if (const AForgePlayerCharacter* ForgeChar = Cast<AForgePlayerCharacter>(PC->GetPawn()))
		{
			CameraModeLabel = ForgeChar->IsFirstPerson() ? TEXT("1st Person") : TEXT("3rd Person");
		}
	}

	// Pre-format display strings once per 0.25s so DrawHUD() incurs zero string formatting overhead
	const int32 RoundedFps = FMath::Max(0, FMath::RoundToInt(CachedSmoothedFps));
	const int32 RoundedOnePercentLow = FMath::Max(0, FMath::RoundToInt(CachedOnePercentLowFps));
	const int32 RoundedScalePct = FMath::Clamp(FMath::RoundToInt(CachedScreenPercentage), 25, 200);
	const int32 RoundedRamMB = FMath::Max(0, FMath::RoundToInt(CachedProcessMemoryMB));

	CachedFpsColor = GetFpsStatusColor(static_cast<float>(RoundedFps));
	CachedFpsPrefixText = FString::Printf(TEXT("FPS: %d"), RoundedFps);

	CachedTelemetryDetailLine1 = FString::Printf(
		TEXT(" | 1%% Low: %d | %.1fms | Scale: %d%% | Lumen: %s"),
		RoundedOnePercentLow,
		CachedFrameTimeMs,
		RoundedScalePct,
		*CachedLumenModeLabel);

	const FString CapLabel = (CachedFrameRateLimit <= 0.5f)
		? TEXT("Uncapped")
		: FString::Printf(TEXT("%d"), FMath::RoundToInt(CachedFrameRateLimit));
	const TCHAR* VSyncSuffix = bCachedVSyncEnabled ? TEXT("+VSync") : TEXT("");

	CachedTelemetryDetailLine2 = FString::Printf(
		TEXT("RAM: %d MB | Cap: %s%s | Quality: %s | %s"),
		RoundedRamMB,
		*CapLabel,
		VSyncSuffix,
		*GetGraphicsQualityLabel(ActiveGraphicsQuality),
		CameraModeLabel);

	CachedHudStateLine = FString::Printf(
		TEXT("Bars: %d/6 (F1-F6) | Tomes: %d ([B]) | [F] Talk | [L] 4 Paths | [K] Keys"),
		VisibleSkillBarCount,
		LoadedBooks.Num());

	// Throttled 0.25s quest progression & Valenford objective proximity check
	RefreshQuestAndProgressionCache(!bForce);
}

void AFateHud::RefreshQuestAndProgressionCache(bool bCheckObjectives)
{
	UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!QuestSub)
	{
		return;
	}

	if (bCheckObjectives)
	{
		FString ObjectiveToast;
		if (QuestSub->CompleteActiveObjectiveNearPlayer(GetPlayerWorldLocation(), ObjectiveToast) && !ObjectiveToast.IsEmpty())
		{
			ShowStatusToast(ObjectiveToast);
		}
	}

	CachedProgression = QuestSub->GetPlayerProgression();
	CachedLevelingPaths = QuestSub->GetAllLevelingPaths();
	CachedActiveQuestSummaries = QuestSub->GetActiveQuestSummaries();
	CachedDominantRoleAffinity = QuestSub->GetDominantRoleAffinity();
	CachedCompletedQuestCount = QuestSub->GetCompletedQuestCount();

	const int32 SafeNextXp = FMath::Max(1, CachedProgression.NextLevelXp);
	const int32 XpPercent = (CachedProgression.Level >= 60)
		? 100
		: FMath::Clamp(FMath::RoundToInt((static_cast<float>(CachedProgression.CurrentLevelXp) / static_cast<float>(SafeNextXp)) * 100.0f), 0, 100);

	if (CachedProgression.Level >= 60)
	{
		CachedXpBarText = FString::Printf(
			TEXT("Lv. 60 / 60 (MAX)  |  Total XP: %d  |  Valenford Prosperity: %d%%  |  Ethos: %s"),
			CachedProgression.TotalXp,
			CachedProgression.ValenfordProsperity,
			*CachedDominantRoleAffinity);
	}
	else
	{
		CachedXpBarText = FString::Printf(
			TEXT("Lv. %d / 60  |  XP: %d / %d (%d%%)  |  Valenford Prosperity: %d%%  |  Ethos: %s"),
			CachedProgression.Level,
			CachedProgression.CurrentLevelXp,
			SafeNextXp,
			XpPercent,
			CachedProgression.ValenfordProsperity,
			*CachedDominantRoleAffinity);
	}
}

void AFateHud::UpdateSkillSlotLayout(float ViewW, float ViewH)
{
	const int32 NumBars = FMath::Clamp(VisibleSkillBarCount, 1, MaxSkillBars);

	constexpr float BadgeW = 24.0f;
	constexpr float SlotGap = 4.0f;
	constexpr float BarPadX = 6.0f;
	constexpr float BarPadY = 4.0f;
	constexpr float BarGap = 5.0f;
	constexpr float BottomMargin = 14.0f;

	const float MaxBarBudgetW = FMath::Max(520.0f, ViewW - 48.0f);
	const float SlotW = FMath::Clamp(
		(MaxBarBudgetW - BadgeW - (BarPadX * 2.0f) - ((SlotsPerSkillBar - 1) * SlotGap)) / static_cast<float>(SlotsPerSkillBar),
		42.0f,
		60.0f);

	const float MaxStackBudgetH = FMath::Max(220.0f, ViewH * 0.44f);
	const float SlotH = FMath::Clamp(
		((MaxStackBudgetH - ((NumBars - 1) * BarGap)) / static_cast<float>(NumBars)) - (BarPadY * 2.0f),
		30.0f,
		42.0f);

	const float BarW = BadgeW + (SlotsPerSkillBar * SlotW) + ((SlotsPerSkillBar - 1) * SlotGap) + (BarPadX * 2.0f);
	const float BarH = SlotH + (BarPadY * 2.0f);
	const float StartX = FMath::FloorToFloat((ViewW - BarW) * 0.5f);

	CachedSkillBarGeometry.NumBars = NumBars;
	CachedSkillBarGeometry.StartX = StartX;
	CachedSkillBarGeometry.BarW = BarW;
	CachedSkillBarGeometry.BarH = BarH;
	CachedSkillBarGeometry.BadgeW = BadgeW;
	CachedSkillBarGeometry.BarPadX = BarPadX;
	CachedSkillBarGeometry.BarPadY = BarPadY;
	CachedSkillBarGeometry.BarGap = BarGap;
	CachedSkillBarGeometry.BottomMargin = BottomMargin;
	CachedSkillBarGeometry.SlotW = SlotW;
	CachedSkillBarGeometry.SlotH = SlotH;
	CachedSkillBarGeometry.SlotGap = SlotGap;

	const float SlotsOriginX = StartX + BarPadX + BadgeW;

	for (int32 BarIdx = 0; BarIdx < NumBars; ++BarIdx)
	{
		// Bar 0 sits at the bottom; Bars 1..5 stack upward
		const float BarY = ViewH - BottomMargin - BarH - (BarIdx * (BarH + BarGap));
		const float SlotY = BarY + BarPadY;

		for (int32 SlotIdx = 0; SlotIdx < SlotsPerSkillBar; ++SlotIdx)
		{
			FSkillSlotRect& Rect = CachedSkillSlotRects[BarIdx][SlotIdx];
			Rect.X = SlotsOriginX + (SlotIdx * (SlotW + SlotGap));
			Rect.Y = SlotY;
			Rect.W = SlotW;
			Rect.H = SlotH;
		}
	}

	for (int32 BarIdx = NumBars; BarIdx < MaxSkillBars; ++BarIdx)
	{
		for (int32 SlotIdx = 0; SlotIdx < SlotsPerSkillBar; ++SlotIdx)
		{
			CachedSkillSlotRects[BarIdx][SlotIdx] = FSkillSlotRect{};
		}
	}
}

void AFateHud::UpdateSkillBarInteraction()
{
	APlayerController* PC = GetOwningPlayerController();
	const UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	const bool bDialogueOpen = (QuestSub != nullptr && QuestSub->IsDialogueOpen());
	if (!PC || bBookReaderOpen || bDialogueOpen || bKeybindsOverlayVisible || bLevelingPathsOverlayVisible)
	{
		HoveredBarIndex = INDEX_NONE;
		HoveredSlotIndex = INDEX_NONE;
		bWasCursorVisibleLastFrame = PC ? static_cast<bool>(PC->bShowMouseCursor) : false;
		return;
	}

	const bool bCursorVisibleNow = static_cast<bool>(PC->bShowMouseCursor);
	const int32 PrevHoveredBar = HoveredBarIndex;
	const int32 PrevHoveredSlot = HoveredSlotIndex;

	HoveredBarIndex = INDEX_NONE;
	HoveredSlotIndex = INDEX_NONE;

	const bool bLeftClickJustPressed = PC->WasInputKeyJustPressed(EKeys::LeftMouseButton);

	if (bCursorVisibleNow)
	{
		float MouseX = 0.0f;
		float MouseY = 0.0f;
		if (PC->GetMousePosition(MouseX, MouseY))
		{
			const int32 NumBars = FMath::Clamp(CachedSkillBarGeometry.NumBars, 0, MaxSkillBars);
			for (int32 BarIdx = 0; BarIdx < NumBars; ++BarIdx)
			{
				for (int32 SlotIdx = 0; SlotIdx < SlotsPerSkillBar; ++SlotIdx)
				{
					if (CachedSkillSlotRects[BarIdx][SlotIdx].Contains(MouseX, MouseY))
					{
						HoveredBarIndex = BarIdx;
						HoveredSlotIndex = SlotIdx;
						break;
					}
				}
				if (HoveredBarIndex != INDEX_NONE)
				{
					break;
				}
			}
		}

		if (bLeftClickJustPressed && !bConsumedLeftClickThisFrame && HoveredBarIndex != INDEX_NONE && HoveredSlotIndex != INDEX_NONE)
		{
			bConsumedLeftClickThisFrame = true;
			TriggerSkillSlotCast(HoveredBarIndex, HoveredSlotIndex);
		}
	}
	else if (bWasCursorVisibleLastFrame && bLeftClickJustPressed && !bConsumedLeftClickThisFrame && PrevHoveredBar != INDEX_NONE && PrevHoveredSlot != INDEX_NONE)
	{
		// Cursor was visible and hovered over this slot right as LMB was pressed (even if character Tick hid cursor on LMB-down)
		bConsumedLeftClickThisFrame = true;
		TriggerSkillSlotCast(PrevHoveredBar, PrevHoveredSlot);
	}

	bWasCursorVisibleLastFrame = bCursorVisibleNow;
}

void AFateHud::UpdateQuestHudInteraction()
{
	APlayerController* PC = GetOwningPlayerController();
	UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!PC || !QuestSub || bBookReaderOpen)
	{
		HoveredNpcId.Reset();
		HoveredDialogueChoiceIndex = INDEX_NONE;
		bWasQuestCursorVisibleLastFrame = PC ? static_cast<bool>(PC->bShowMouseCursor) : false;
		return;
	}

	const bool bCursorVisibleNow = static_cast<bool>(PC->bShowMouseCursor);
	const bool bLeftClickJustPressed = PC->WasInputKeyJustPressed(EKeys::LeftMouseButton);
	const bool bDialogueOpen = QuestSub->IsDialogueOpen();

	bool bIsCameraDragging = false;
	if (const AForgePlayerCharacter* ForgeChar = Cast<AForgePlayerCharacter>(PC->GetPawn()))
	{
		bIsCameraDragging = ForgeChar->IsMouseCameraDragging();
	}

	const FString PrevHoveredNpcId = HoveredNpcId;
	const int32 PrevHoveredDialogueChoice = HoveredDialogueChoiceIndex;

	HoveredNpcId.Reset();
	HoveredDialogueChoiceIndex = INDEX_NONE;
	bHoveredModalClose = false;

	float MouseX = 0.0f;
	float MouseY = 0.0f;
	const bool bHasMousePos = bCursorVisibleNow && PC->GetMousePosition(MouseX, MouseY);

	// Check clickable [X] Close button on active SWTOR dialogue or modal overlays first
	if (bHasMousePos && ActiveModalCloseRect.Contains(MouseX, MouseY))
	{
		bHoveredModalClose = true;
		if (bLeftClickJustPressed && !bConsumedLeftClickThisFrame)
		{
			bConsumedLeftClickThisFrame = true;
			if (bDialogueOpen)
			{
				QuestSub->CloseActiveDialogue();
			}
			else if (bLevelingPathsOverlayVisible)
			{
				bLevelingPathsOverlayVisible = false;
			}
			else if (bKeybindsOverlayVisible)
			{
				bKeybindsOverlayVisible = false;
			}
			else if (bBookReaderOpen)
			{
				bBookReaderOpen = false;
			}
			bWasQuestCursorVisibleLastFrame = bCursorVisibleNow;
			return;
		}
	}

	if (bDialogueOpen)
	{
		if (bHasMousePos)
		{
			for (const FDialogueChoiceHitbox& Hitbox : DialogueChoiceHitboxes)
			{
				if (Hitbox.HitRect.Contains(MouseX, MouseY))
				{
					HoveredDialogueChoiceIndex = Hitbox.ChoiceIndex;
					break;
				}
			}
		}

		if (bLeftClickJustPressed && !bConsumedLeftClickThisFrame && !bIsCameraDragging)
		{
			if (HoveredDialogueChoiceIndex != INDEX_NONE)
			{
				bConsumedLeftClickThisFrame = true;
				SelectSwtorDialogueChoice(HoveredDialogueChoiceIndex);
			}
			else if (bWasQuestCursorVisibleLastFrame && PrevHoveredDialogueChoice != INDEX_NONE)
			{
				bConsumedLeftClickThisFrame = true;
				SelectSwtorDialogueChoice(PrevHoveredDialogueChoice);
			}
		}
	}
	else if (!bKeybindsOverlayVisible && !bLevelingPathsOverlayVisible && HoveredBarIndex == INDEX_NONE)
	{
		const FProjectedNpcBadge* ClickedBadge = nullptr;
		if (bHasMousePos)
		{
			// Iterate in reverse (closest NPC badge first, matching painter's-algorithm top layer)
			for (int32 BadgeIdx = ProjectedNpcBadges.Num() - 1; BadgeIdx >= 0; --BadgeIdx)
			{
				const FProjectedNpcBadge& Badge = ProjectedNpcBadges[BadgeIdx];
				if (Badge.HitRect.Contains(MouseX, MouseY))
				{
					HoveredNpcId = Badge.NpcId;
					ClickedBadge = &Badge;
					break;
				}
			}
		}
		else if (bWasQuestCursorVisibleLastFrame && bLeftClickJustPressed && !PrevHoveredNpcId.IsEmpty())
		{
			for (const FProjectedNpcBadge& Badge : ProjectedNpcBadges)
			{
				if (Badge.NpcId == PrevHoveredNpcId)
				{
					ClickedBadge = &Badge;
					break;
				}
			}
		}

		if (bLeftClickJustPressed && !bConsumedLeftClickThisFrame && !bIsCameraDragging && ClickedBadge != nullptr)
		{
			bConsumedLeftClickThisFrame = true;
			if (ClickedBadge->bIsInRange)
			{
				FForgeSwtorDialogue OpenedDialogue;
				if (QuestSub->TryInteractWithNpcById(ClickedBadge->NpcId, OpenedDialogue))
				{
					RefreshQuestAndProgressionCache(false);
				}
			}
			else
			{
				ShowStatusToast(FString::Printf(
					TEXT("Move closer to %s (%.1fm away) to talk ([F] or Click)."),
					*ClickedBadge->NpcName,
					ClickedBadge->DistanceMeters));
			}
		}
	}

	bWasQuestCursorVisibleLastFrame = bCursorVisibleNow;
}

void AFateHud::DrawHUD()
{
	Super::DrawHUD();

	if (!bCachedLabelsInitialized)
	{
		InitializeCachedLabels();
	}

	RecordFrameTelemetrySample();
	ProcessHudHotkeys();
	RefreshCachedTelemetry(false);

	if (!Canvas || !GEngine)
	{
		return;
	}

	UFont* SmallFont = GEngine->GetSmallFont();
	UFont* MediumFont = GEngine->GetMediumFont();
	if (!SmallFont)
	{
		SmallFont = MediumFont;
	}
	if (!MediumFont)
	{
		MediumFont = SmallFont;
	}
	if (!SmallFont || !MediumFont)
	{
		return;
	}

	const float ViewW = Canvas->ClipX;
	const float ViewH = Canvas->ClipY;
	if (ViewW < 100.0f || ViewH < 100.0f)
	{
		return;
	}

	bConsumedLeftClickThisFrame = false;
	ActiveModalCloseRect = FSkillSlotRect{};

	UpdateSkillSlotLayout(ViewW, ViewH);
	UpdateSkillBarInteraction();

	const UForgeQuestNpcSubsystem* ActiveQuestSub = GetQuestNpcSubsystem();
	const bool bDialogueActiveNow = (ActiveQuestSub != nullptr && ActiveQuestSub->IsDialogueOpen() && !bBookReaderOpen);

	// 1. 3D-Projected Floating WoW ! / ? Quest Markers Above NPCs (behind 2D chrome)
	if (!bBookReaderOpen)
	{
		DrawWorldNpcQuestMarkers(MediumFont, SmallFont, ViewW, ViewH);
	}
	else
	{
		ProjectedNpcBadges.Reset();
	}

	// 2. Core MMO HUD Plates, Quest Tracker, Lv. 1-60 XP Bar & Skill Bars
	DrawTopLeftPlate(MediumFont, SmallFont);

	float HelpBottomY = 46.0f;
	DrawHelpOverlay(SmallFont, ViewW, HelpBottomY);
	DrawActiveQuestTracker(SmallFont, ViewW, HelpBottomY + 10.0f);

	// Hide skill bars during SWTOR dialogue so 4-6 bars never overlap the wheel at 720p
	if (!bDialogueActiveNow)
	{
		DrawSkillBars(SmallFont, ViewH);
	}

	float XpBarTopY = bDialogueActiveNow ? (ViewH - 36.0f) : (ViewH - 120.0f);
	if (!bDialogueActiveNow)
	{
		DrawExperienceBar(SmallFont, ViewW, ViewH, XpBarTopY);
	}

	// 3. SWTOR 3-Choice Dialogue Wheel (cleanly anchored when talking to an NPC)
	DialogueChoiceHitboxes.Reset();
	if (bDialogueActiveNow)
	{
		DrawSwtorDialogueWheel(MediumFont, SmallFont, ViewW, ViewH, XpBarTopY - 12.0f);
	}

	// 4. Modal Overlays ([L] 4 Lv.1-60 Paths, [K] Keybinds, [B] 46 Lore Books)
	if (bLevelingPathsOverlayVisible && !bBookReaderOpen)
	{
		DrawLevelingPathsOverlay(MediumFont, SmallFont, ViewW, ViewH);
	}

	if (bKeybindsOverlayVisible && !bBookReaderOpen)
	{
		DrawKeybindsOverlay(MediumFont, SmallFont, ViewW, ViewH);
	}

	if (bBookReaderOpen)
	{
		DrawLoreBookOverlay(MediumFont, SmallFont, ViewW, ViewH);
	}

	if (ActiveRpgPanel != INDEX_NONE && !bBookReaderOpen && !bDialogueActiveNow)
	{
		DrawRpgSystemsPanel(MediumFont, SmallFont, ViewW, ViewH);
	}

	// Process mouse hover & LMB clicks on [X] close buttons, NPC quest markers, and SWTOR dialogue wheel choices
	UpdateQuestHudInteraction();

	// Push HUD hover & modal blocking state back to AForgePlayerCharacter so HUD clicks never hijack camera drag
	if (APlayerController* PC = GetOwningPlayerController())
	{
		if (AForgePlayerCharacter* ForgeChar = Cast<AForgePlayerCharacter>(PC->GetPawn()))
		{
			const bool bAnyModalOpen =
				ActiveRpgPanel != INDEX_NONE ||
				bBookReaderOpen ||
				bKeybindsOverlayVisible ||
				bLevelingPathsOverlayVisible ||
				(ActiveQuestSub != nullptr && ActiveQuestSub->IsDialogueOpen());
			const bool bPointerOverHud =
				bAnyModalOpen ||
				bHoveredModalClose ||
				(HoveredBarIndex != INDEX_NONE) ||
				!HoveredNpcId.IsEmpty() ||
				(HoveredDialogueChoiceIndex != INDEX_NONE);
			ForgeChar->SetHudModalBlocking(bAnyModalOpen);
			ForgeChar->SetHudPointerHovering(bPointerOverHud);
		}
	}

	DrawStatusToast(MediumFont, ViewW);
}

void AFateHud::DrawRpgSystemsPanel(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	if (!Canvas || !GetGameInstance()) return;
	const UForgeRpgSystemsSubsystem* Systems = GetGameInstance()->GetSubsystem<UForgeRpgSystemsSubsystem>();
	if (!Systems) return;
	const EForgeRpgPanel Panel = ActiveRpgPanel == 0 ? EForgeRpgPanel::Professions : (ActiveRpgPanel == 1 ? EForgeRpgPanel::Character : EForgeRpgPanel::RaidBosses);
	const float PanelW = FMath::Min(1080.0f, ViewW - 48.0f);
	const float PanelH = FMath::Min(640.0f, ViewH - 64.0f);
	const float X = (ViewW - PanelW) * 0.5f;
	const float Y = (ViewH - PanelH) * 0.5f;
	DrawFramedBox(X, Y, PanelW, PanelH, FateHudPalette::PanelBg, FateHudPalette::GoldBorder, 2.0f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.28f), X + 2.0f, Y + 2.0f, PanelW - 4.0f, 38.0f);
	DrawText(Systems->GetPanelTitle(Panel), FateHudPalette::TitleGold, X + 16.0f, Y + 9.0f, MediumFont, 0.95f, false);
	const TArray<FString> Lines = Systems->GetPanelLines(Panel);
	float RowY = Y + 54.0f;
	const float MaxY = Y + PanelH - 34.0f;
	for (const FString& Line : Lines)
	{
		if (RowY + 24.0f > MaxY) break;
		if (!Line.IsEmpty())
			DrawWrappedText(Line, SmallFont, 0.88f, FateHudPalette::ParchmentText, X + 18.0f, RowY, PanelW - 36.0f, 40.0f, 1.0f);
		RowY += 25.0f;
	}
	DrawText(TEXT("[C] Character  [P] Professions  [R] Raids  [Esc] Close"),
		FateHudPalette::MutedText, X + 18.0f, Y + PanelH - 26.0f, SmallFont, 0.78f, false);
}
void AFateHud::DrawWorldNpcQuestMarkers(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	ProjectedNpcBadges.Reset();

	const UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!QuestSub || !Canvas)
	{
		return;
	}

	const bool bDialogueOpen = QuestSub->IsDialogueOpen();
	const FVector PlayerLoc = GetPlayerWorldLocation();
	TArray<FForgeQuestNpcInfo> TrackedNpcs = QuestSub->GetTrackedNpcs(PlayerLoc);
	if (TrackedNpcs.Num() <= 0)
	{
		return;
	}

	bool bHasCameraView = false;
	FVector CameraLoc = FVector::ZeroVector;
	FVector CameraForward = FVector::ForwardVector;
	if (const APlayerController* PC = GetOwningPlayerController())
	{
		if (const APlayerCameraManager* CamMgr = PC->PlayerCameraManager)
		{
			bHasCameraView = true;
			CameraLoc = CamMgr->GetCameraLocation();
			CameraForward = CamMgr->GetCameraRotation().Vector();
		}
	}

	// Painter's algorithm: draw farthest NPCs first so closer NPC markers naturally layer in front
	if (bHasCameraView && TrackedNpcs.Num() > 1)
	{
		TrackedNpcs.Sort([&CameraLoc](const FForgeQuestNpcInfo& A, const FForgeQuestNpcInfo& B)
		{
			return FVector::DistSquared(A.WorldLocation, CameraLoc) > FVector::DistSquared(B.WorldLocation, CameraLoc);
		});
	}

	const UWorld* World = GetWorld();
	const double NowSec = World ? World->GetTimeSeconds() : FPlatformTime::Seconds();

	ProjectedNpcBadges.Reserve(TrackedNpcs.Num());

	for (int32 Idx = 0; Idx < TrackedNpcs.Num(); ++Idx)
	{
		const FForgeQuestNpcInfo& Npc = TrackedNpcs[Idx];
		const FVector HeadWorldPos = Npc.WorldLocation + FVector(0.0, 0.0, 222.0);

		float DistFromCameraCm = Npc.DistanceToPlayerCm;
		if (bHasCameraView)
		{
			const FVector ToNpc = HeadWorldPos - CameraLoc;
			if (FVector::DotProduct(CameraForward, ToNpc) <= 0.0)
			{
				continue;
			}
			DistFromCameraCm = static_cast<float>(ToNpc.Size());
		}

		// Smoothly fade out distant nameplates/markers past 55m so horizons stay clean and immersive
		if (DistFromCameraCm > 6200.0f)
		{
			continue;
		}
		const float DistAlpha = FMath::Clamp(1.0f - ((DistFromCameraCm - 4200.0f) / 2000.0f), 0.0f, 1.0f);
		const float DistScale = FMath::Clamp(1.04f - ((DistFromCameraCm - 600.0f) / 8500.0f), 0.72f, 1.04f);

		const FVector Projected = Canvas->Project(HeadWorldPos);
		if (Projected.Z <= 0.0)
		{
			continue;
		}

		const float ScreenX = static_cast<float>(Projected.X);
		const float ScreenY = static_cast<float>(Projected.Y);
		if (ScreenX < -160.0f || ScreenX > (ViewW + 160.0f) || ScreenY < -140.0f || ScreenY > (ViewH + 140.0f))
		{
			continue;
		}

		const bool bIsHovered = (!bDialogueOpen && !HoveredNpcId.IsEmpty() && HoveredNpcId == Npc.NpcId);
		const float BobOffsetY = (Npc.Marker != EForgeQuestMarker::None)
			? (FMath::Sin(static_cast<float>(NowSec * 2.6) + (static_cast<float>(Idx) * 1.4f)) * 3.5f)
			: 0.0f;

		auto WithAlpha = [DistAlpha](FLinearColor Color, float ExtraAlpha = 1.0f) -> FLinearColor
		{
			Color.A *= (DistAlpha * ExtraAlpha);
			return Color;
		};

		const FLinearColor SoftShadow = WithAlpha(FLinearColor(0.02f, 0.02f, 0.03f, 0.88f));

		// Compute borderless floating Name & Title metrics
		const float NameScale = 0.94f * DistScale;
		const float TitleScale = 0.78f * DistScale;
		const FString TitleBracketed = FString::Printf(TEXT("<%s>"), *Npc.NpcTitle);

		float NameW = 0.0f;
		float NameH = 0.0f;
		GetTextSize(Npc.NpcName, NameW, NameH, SmallFont, NameScale);

		float TitleW = 0.0f;
		float TitleH = 0.0f;
		GetTextSize(TitleBracketed, TitleW, TitleH, SmallFont, TitleScale);

		const float LabelW = FMath::Max(NameW, TitleW);
		const float LabelH = NameH + TitleH + 2.0f;
		const float PlateY = FMath::FloorToFloat(ScreenY - LabelH);

		float TopMostY = PlateY;
		float BottomMostY = PlateY + LabelH;

		// Borderless, organic floating WoW-style ! / ? quest glyph (zero boxes, zero heavy borders)
		if (Npc.Marker != EForgeQuestMarker::None)
		{
			FString SymbolText = TEXT("!");
			FLinearColor SymbolColor = FateHudPalette::QuestGoldBang;

			switch (Npc.Marker)
			{
			case EForgeQuestMarker::AvailableGoldBang:
				SymbolText = TEXT("!");
				SymbolColor = FateHudPalette::QuestGoldBang;
				break;
			case EForgeQuestMarker::ClassBranchPurpleBang:
				SymbolText = TEXT("!");
				SymbolColor = FateHudPalette::QuestPurpleBang;
				break;
			case EForgeQuestMarker::InProgressSilverQuestion:
				SymbolText = TEXT("?");
				SymbolColor = FateHudPalette::QuestSilverQuestion;
				break;
			case EForgeQuestMarker::ReadyToTurnInGoldQuestion:
				SymbolText = TEXT("?");
				SymbolColor = FateHudPalette::QuestGoldQuestion;
				break;
			default:
				break;
			}

			if (bIsHovered)
			{
				SymbolColor = FMath::Lerp(SymbolColor, FLinearColor::White, 0.28f);
			}

			const float SymbolScale = (bIsHovered ? 2.10f : 1.92f) * DistScale;
			float SymW = 0.0f;
			float SymH = 0.0f;
			GetTextSize(SymbolText, SymW, SymH, MediumFont, SymbolScale);

			const float SymX = FMath::FloorToFloat(ScreenX - (SymW * 0.5f));
			const float SymY = FMath::FloorToFloat(PlateY - SymH - 4.0f + BobOffsetY);
			TopMostY = FMath::Min(TopMostY, SymY - 2.0f);

			// Crisp, featherweight outline shadow so the pure glyph reads cleanly against sky or forest without any box
			const FLinearColor GlyphOutline = WithAlpha(FLinearColor(0.02f, 0.02f, 0.03f, 0.85f));
			DrawText(SymbolText, GlyphOutline, SymX - 1.2f, SymY, MediumFont, SymbolScale, false);
			DrawText(SymbolText, GlyphOutline, SymX + 1.2f, SymY, MediumFont, SymbolScale, false);
			DrawText(SymbolText, GlyphOutline, SymX, SymY - 1.2f, MediumFont, SymbolScale, false);
			DrawText(SymbolText, GlyphOutline, SymX, SymY + 1.4f, MediumFont, SymbolScale, false);
			DrawText(SymbolText, WithAlpha(SymbolColor), SymX, SymY, MediumFont, SymbolScale, false);
		}

		// Seamless borderless floating NPC Name & Title (clean shadowed typography, no dark box frame)
		const FLinearColor NameColor = WithAlpha(bIsHovered ? FLinearColor(1.00f, 0.94f, 0.68f, 1.0f) : FateHudPalette::TitleGold);
		const FLinearColor TitleColor = WithAlpha(bIsHovered ? FateHudPalette::TitleGold : FateHudPalette::ParchmentText, 0.90f);

		const float NameX = FMath::FloorToFloat(ScreenX - (NameW * 0.5f));
		DrawText(Npc.NpcName, SoftShadow, NameX + 1.2f, PlateY + 1.2f, SmallFont, NameScale, false);
		DrawText(Npc.NpcName, NameColor, NameX, PlateY, SmallFont, NameScale, false);

		const float TitleX = FMath::FloorToFloat(ScreenX - (TitleW * 0.5f));
		const float TitleY = PlateY + NameH + 1.0f;
		DrawText(TitleBracketed, SoftShadow, TitleX + 1.0f, TitleY + 1.0f, SmallFont, TitleScale, false);
		DrawText(TitleBracketed, TitleColor, TitleX, TitleY, SmallFont, TitleScale, false);

		// Subtle, borderless "[F] Talk" prompt only when standing within interaction range
		if (Npc.bIsInRange && !bDialogueOpen)
		{
			const FString TalkPrompt = TEXT("[F] Talk");
			const float PromptScale = 0.82f * DistScale;
			float PromptW = 0.0f;
			float PromptH = 0.0f;
			GetTextSize(TalkPrompt, PromptW, PromptH, SmallFont, PromptScale);

			const float PromptX = FMath::FloorToFloat(ScreenX - (PromptW * 0.5f));
			const float PromptY = TitleY + TitleH + 3.0f;
			BottomMostY = PromptY + PromptH;

			const FLinearColor PromptCol = WithAlpha(bIsHovered ? FateHudPalette::HoverGoldBorder : FateHudPalette::ParchmentText, 0.95f);
			DrawText(TalkPrompt, SoftShadow, PromptX + 1.0f, PromptY + 1.0f, SmallFont, PromptScale, false);
			DrawText(TalkPrompt, PromptCol, PromptX, PromptY, SmallFont, PromptScale, false);
		}

		// Record combined clickable bounding box for seamless LMB NPC interaction
		FProjectedNpcBadge BadgeRecord;
		BadgeRecord.NpcId = Npc.NpcId;
		BadgeRecord.NpcName = Npc.NpcName;
		BadgeRecord.DistanceMeters = Npc.DistanceToPlayerCm * 0.01f;
		BadgeRecord.bIsInRange = Npc.bIsInRange;
		const float HitW = FMath::Max(88.0f, LabelW + 18.0f);
		BadgeRecord.HitRect.X = ScreenX - (HitW * 0.5f);
		BadgeRecord.HitRect.Y = TopMostY;
		BadgeRecord.HitRect.W = HitW;
		BadgeRecord.HitRect.H = FMath::Max(40.0f, BottomMostY - TopMostY + 4.0f);
		ProjectedNpcBadges.Add(MoveTemp(BadgeRecord));
	}
}

void AFateHud::DrawActiveQuestTracker(UFont* SmallFont, float ViewW, float StartY)
{
	const float BoxW = 356.0f;
	const float BoxX = FMath::Max(16.0f, ViewW - BoxW - 16.0f);
	const float BoxY = StartY;

	const int32 SummaryCount = CachedActiveQuestSummaries.Num();
	const int32 DisplayRows = FMath::Clamp(SummaryCount, 1, 4);
	const float RowH = 48.0f;
	const float HeaderH = 24.0f;
	const float BoxH = HeaderH + 12.0f + (DisplayRows * RowH);

	DrawFramedBox(BoxX, BoxY, BoxW, BoxH, FateHudPalette::PanelBg, FateHudPalette::SubtleBorder, 1.5f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.22f), BoxX + 2.0f, BoxY + 2.0f, BoxW - 4.0f, HeaderH);

	const FString HeaderLabel = FString::Printf(
		TEXT("ACTIVE QUESTS (%d/4 Done)  |  [L] 4 Paths"),
		CachedCompletedQuestCount);
	DrawText(HeaderLabel, FateHudPalette::TitleGold, BoxX + 10.0f, BoxY + 6.0f, SmallFont, 0.88f, false);

	float CursorY = BoxY + HeaderH + 6.0f;
	if (SummaryCount <= 0)
	{
		DrawWrappedText(
			TEXT("Speak with Valenford NPCs marked with Gold ! or Purple ! ([F] or Click) to begin your Lv. 1-60 journey."),
			SmallFont,
			0.84f,
			FateHudPalette::MutedText,
			BoxX + 10.0f,
			CursorY,
			BoxW - 20.0f,
			RowH,
			2.0f);
		return;
	}

	for (int32 Idx = 0; Idx < DisplayRows; ++Idx)
	{
		const FString& SummaryLine = CachedActiveQuestSummaries[Idx];
		const bool bReadyToTurnIn = SummaryLine.StartsWith(TEXT("[GOLD ?]")) || SummaryLine.Contains(TEXT("Gold ?")) || SummaryLine.Contains(TEXT("Turn In"));
		const FLinearColor AccentCol = bReadyToTurnIn ? FateHudPalette::QuestGoldQuestion : FateHudPalette::QuestSilverQuestion;
		const FLinearColor TextCol = bReadyToTurnIn ? FateHudPalette::TitleGold : FateHudPalette::ParchmentText;

		DrawRect(AccentCol, BoxX + 8.0f, CursorY + 2.0f, 3.0f, RowH - 8.0f);
		DrawWrappedText(
			SummaryLine,
			SmallFont,
			0.84f,
			TextCol,
			BoxX + 16.0f,
			CursorY,
			BoxW - 24.0f,
			RowH - 2.0f,
			2.0f);
		CursorY += RowH;
	}
}

void AFateHud::DrawExperienceBar(UFont* SmallFont, float ViewW, float ViewH, float& OutTopY)
{
	const FSkillBarGeometry& Geo = CachedSkillBarGeometry;
	const int32 NumBars = FMath::Clamp(Geo.NumBars, 1, MaxSkillBars);
	const float TopOfSkillBarsY = ViewH - Geo.BottomMargin - (NumBars * Geo.BarH) - ((NumBars - 1) * Geo.BarGap);

	const float XpBarW = FMath::Max(520.0f, Geo.BarW);
	const float XpBarH = 22.0f;
	const float XpBarX = FMath::FloorToFloat((ViewW - XpBarW) * 0.5f);
	const float XpBarY = TopOfSkillBarsY - 8.0f - XpBarH;
	OutTopY = XpBarY;

	DrawFramedBox(XpBarX, XpBarY, XpBarW, XpBarH, FateHudPalette::XpTrackBg, FateHudPalette::GoldBorder, 1.5f);

	const float InnerX = XpBarX + 2.0f;
	const float InnerY = XpBarY + 2.0f;
	const float InnerW = XpBarW - 4.0f;
	const float InnerH = XpBarH - 4.0f;

	const float SafeNextXp = static_cast<float>(FMath::Max(1, CachedProgression.NextLevelXp));
	const float FillRatio = (CachedProgression.Level >= 60)
		? 1.0f
		: FMath::Clamp(static_cast<float>(CachedProgression.CurrentLevelXp) / SafeNextXp, 0.0f, 1.0f);

	if (FillRatio > 0.001f)
	{
		const float FillW = InnerW * FillRatio;
		const FLinearColor MainFill = (CachedProgression.Level >= 60)
			? FateHudPalette::XpMasterGoldFill
			: FateHudPalette::XpPurpleFill;
		DrawRect(MainFill, InnerX, InnerY, FillW, InnerH);
		DrawRect(FateHudPalette::XpPurpleSheen, InnerX, InnerY, FillW, InnerH * 0.38f);
	}

	// Classic WoW 20-segment XP bar notch dividers
	constexpr int32 SegmentCount = 20;
	const FLinearColor TickColor(0.05f, 0.04f, 0.07f, 0.52f);
	for (int32 Seg = 1; Seg < SegmentCount; ++Seg)
	{
		const float TickX = InnerX + (InnerW * (static_cast<float>(Seg) / static_cast<float>(SegmentCount)));
		DrawRect(TickColor, TickX, InnerY, 1.0f, InnerH);
	}

	// Centered XP & Valenford Prosperity readout
	static const FString FallbackXpText(TEXT("Lv. 1 / 60  |  XP: 0 / 500 (0%)  |  Valenford Prosperity: 40%"));
	const FString& XpText = CachedXpBarText.IsEmpty() ? FallbackXpText : CachedXpBarText;

	float TextW = 0.0f;
	float TextH = 0.0f;
	GetTextSize(XpText, TextW, TextH, SmallFont, 0.88f);
	const float TextX = XpBarX + FMath::Max(8.0f, (XpBarW - TextW) * 0.5f);
	const float TextY = XpBarY + FMath::Max(2.0f, (XpBarH - TextH) * 0.5f);

	DrawText(XpText, FateHudPalette::DropShadow, TextX + 1.0f, TextY + 1.0f, SmallFont, 0.88f, false);
	DrawText(XpText, FateHudPalette::ParchmentText, TextX, TextY, SmallFont, 0.88f, false);
}

void AFateHud::DrawSwtorDialogueWheel(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH, float BottomAnchorY)
{
	const UForgeQuestNpcSubsystem* QuestSub = GetQuestNpcSubsystem();
	if (!QuestSub || !QuestSub->IsDialogueOpen())
	{
		return;
	}

	const FForgeSwtorDialogue ActiveDialogue = QuestSub->GetActiveDialogue();

	const float PanelW = FMath::Clamp(ViewW * 0.64f, 660.0f, 900.0f);
	const float PanelH = 280.0f;
	const float PanelX = FMath::FloorToFloat((ViewW - PanelW) * 0.5f);
	const float PanelY = FMath::Clamp(BottomAnchorY - PanelH, 138.0f, FMath::Max(138.0f, ViewH - PanelH - 100.0f));

	// Dark-obsidian & antique-gold cinematic SWTOR panel
	DrawFramedBox(PanelX, PanelY, PanelW, PanelH, FLinearColor(0.04f, 0.04f, 0.07f, 0.94f), FateHudPalette::GoldBorder, 2.0f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.28f), PanelX + 2.0f, PanelY + 2.0f, PanelW - 4.0f, 32.0f);

	// Header: NPC Name & Title on left, clickable [X] Close button on right (PIE-safe!)
	const FString SpeakerHeader = FString::Printf(TEXT("%s  --  %s"), *ActiveDialogue.NpcName, *ActiveDialogue.NpcTitle);
	DrawText(SpeakerHeader, FateHudPalette::TitleGold, PanelX + 16.0f, PanelY + 8.0f, MediumFont, 0.95f, false);

	const float CloseBtnW = 92.0f;
	const float CloseBtnH = 24.0f;
	const float CloseBtnX = PanelX + PanelW - CloseBtnW - 8.0f;
	const float CloseBtnY = PanelY + 6.0f;
	ActiveModalCloseRect.X = CloseBtnX;
	ActiveModalCloseRect.Y = CloseBtnY;
	ActiveModalCloseRect.W = CloseBtnW;
	ActiveModalCloseRect.H = CloseBtnH;
	DrawFramedBox(
		CloseBtnX,
		CloseBtnY,
		CloseBtnW,
		CloseBtnH,
		bHoveredModalClose ? FLinearColor(0.42f, 0.14f, 0.12f, 0.96f) : FLinearColor(0.16f, 0.08f, 0.08f, 0.92f),
		bHoveredModalClose ? FateHudPalette::HoverGoldBorder : FateHudPalette::GoldBorder,
		1.5f);
	DrawText(TEXT("[X] Close"), FateHudPalette::TitleGold, CloseBtnX + 14.0f, CloseBtnY + 5.0f, SmallFont, 0.88f, false);

	// Active Quest Subtitle & NPC Spoken Dialogue Strip
	const float SpeechX = PanelX + 14.0f;
	const float SpeechY = PanelY + 42.0f;
	const float SpeechW = PanelW - 28.0f;
	const float SpeechH = 78.0f;
	DrawFramedBox(SpeechX, SpeechY, SpeechW, SpeechH, FLinearColor(0.07f, 0.06f, 0.09f, 0.90f), FateHudPalette::SubtleBorder, 1.0f);
	DrawText(
		FString::Printf(TEXT("Quest: %s"), *ActiveDialogue.QuestTitle),
		FateHudPalette::TitleGold,
		SpeechX + 12.0f,
		SpeechY + 6.0f,
		SmallFont,
		0.88f,
		false);
	DrawWrappedText(
		ActiveDialogue.NpcSpokenLine,
		SmallFont,
		0.94f,
		FateHudPalette::ParchmentText,
		SpeechX + 12.0f,
		SpeechY + 24.0f,
		SpeechW - 24.0f,
		SpeechH - 28.0f,
		3.0f);

	// SWTOR Wheel Hub Emblem (left side) + 3 Clickable Choice Wedges (right side)
	const float WheelAreaY = SpeechY + SpeechH + 10.0f;
	const float HubW = 144.0f;
	const float HubH = 114.0f;
	const float HubX = PanelX + 14.0f;

	DrawFramedBox(HubX, WheelAreaY, HubW, HubH, FLinearColor(0.06f, 0.05f, 0.08f, 0.94f), FateHudPalette::GoldBorder, 1.5f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.18f), HubX + 2.0f, WheelAreaY + 2.0f, HubW - 4.0f, 22.0f);
	DrawText(TEXT("DIALOGUE WHEEL"), FateHudPalette::TitleGold, HubX + 14.0f, WheelAreaY + 6.0f, SmallFont, 0.82f, false);

	DrawText(FString::Printf(TEXT("Vanguard/Tank: %d"), CachedProgression.TankAffinity), FateHudPalette::ToneVanguardGold, HubX + 10.0f, WheelAreaY + 32.0f, SmallFont, 0.82f, false);
	DrawText(FString::Printf(TEXT("Tactical/DPS : %d"), CachedProgression.DpsAffinity), FateHudPalette::ToneTacticalCrimson, HubX + 10.0f, WheelAreaY + 52.0f, SmallFont, 0.82f, false);
	DrawText(FString::Printf(TEXT("Arcane/Heals : %d"), CachedProgression.HealsAffinity), FateHudPalette::ToneCompassionateEmerald, HubX + 10.0f, WheelAreaY + 72.0f, SmallFont, 0.82f, false);
	DrawText(TEXT("Keys [1][2][3] / Click"), FateHudPalette::MutedText, HubX + 10.0f, WheelAreaY + 94.0f, SmallFont, 0.78f, false);

	const float ChoiceStartX = HubX + HubW + 14.0f;
	const float ChoiceW = (PanelX + PanelW - 14.0f) - ChoiceStartX;
	const float ChoiceH = 34.0f;
	const float ChoiceGap = 6.0f;

	FString HoveredReplyPreview;
	const int32 ChoiceCount = FMath::Min(ActiveDialogue.Choices.Num(), 3);
	DialogueChoiceHitboxes.Reserve(ChoiceCount);

	for (int32 Idx = 0; Idx < ChoiceCount; ++Idx)
	{
		const FForgeDialogueChoice& Choice = ActiveDialogue.Choices[Idx];
		const float ChoiceY = WheelAreaY + (Idx * (ChoiceH + ChoiceGap));
		const bool bIsHovered = (HoveredDialogueChoiceIndex == Choice.ChoiceIndex);
		const FLinearColor ToneCol = GetDialogueToneColor(Choice.Tone);
		const FString ToneTag = GetDialogueToneTag(Choice.Tone, Choice.RoleHint);

		// Connecting spoke line from Wheel Hub to Choice Wedge
		DrawRect(bIsHovered ? FateHudPalette::HoverGoldBorder : ToneCol, HubX + HubW, ChoiceY + (ChoiceH * 0.5f) - 1.0f, 14.0f, 2.0f);

		const FLinearColor FillCol = bIsHovered
			? FLinearColor(ToneCol.R * 0.24f, ToneCol.G * 0.24f, ToneCol.B * 0.24f, 0.96f)
			: FLinearColor(0.08f, 0.08f, 0.12f, 0.94f);
		const FLinearColor BorderCol = bIsHovered ? FateHudPalette::HoverGoldBorder : ToneCol;
		DrawFramedBox(ChoiceStartX, ChoiceY, ChoiceW, ChoiceH, FillCol, BorderCol, bIsHovered ? 2.2f : 1.5f);

		// Left colored tone crest stripe + [1]/[2]/[3] key badge
		DrawRect(ToneCol, ChoiceStartX + 2.0f, ChoiceY + 2.0f, 6.0f, ChoiceH - 4.0f);
		const FString KeyTag = FString::Printf(TEXT("[%d]"), Idx + 1);
		DrawText(KeyTag, ToneCol, ChoiceStartX + 14.0f, ChoiceY + 9.0f, SmallFont, 0.94f, false);

		// Wheel label
		DrawText(Choice.WheelLabel, bIsHovered ? FateHudPalette::TitleGold : FateHudPalette::ParchmentText, ChoiceStartX + 46.0f, ChoiceY + 9.0f, SmallFont, 0.92f, false);

		// Right-aligned SWTOR Tone & Role tag ([Vanguard / Tank], [Tactical / DPS], [Compassionate / Heals])
		float TagW = 0.0f;
		float TagH = 0.0f;
		GetTextSize(ToneTag, TagW, TagH, SmallFont, 0.84f);
		DrawText(ToneTag, ToneCol, ChoiceStartX + ChoiceW - TagW - 10.0f, ChoiceY + 10.0f, SmallFont, 0.84f, false);

		if (bIsHovered && !Choice.SpokenReply.IsEmpty())
		{
			HoveredReplyPreview = FString::Printf(TEXT("You say: \"%s\""), *Choice.SpokenReply);
		}

		FDialogueChoiceHitbox Hitbox;
		Hitbox.ChoiceIndex = Choice.ChoiceIndex;
		Hitbox.HitRect.X = ChoiceStartX;
		Hitbox.HitRect.Y = ChoiceY;
		Hitbox.HitRect.W = ChoiceW;
		Hitbox.HitRect.H = ChoiceH;
		DialogueChoiceHitboxes.Add(Hitbox);
	}

	// Bottom spoken-reply preview / instruction strip (wrapped safely inside panel width)
	const float FooterY = PanelY + PanelH - 30.0f;
	DrawRect(FateHudPalette::TelemetryStripBg, PanelX + 4.0f, FooterY - 2.0f, PanelW - 8.0f, 28.0f);
	static const FString DefaultFooterText(TEXT("Hover a wedge to preview your line | [1][2][3] or Click to answer | [F]/[Tab]/[X] Close"));
	const FString& FooterText = HoveredReplyPreview.IsEmpty() ? DefaultFooterText : HoveredReplyPreview;
	DrawWrappedText(FooterText, SmallFont, 0.82f, FateHudPalette::MutedText, PanelX + 14.0f, FooterY + 2.0f, PanelW - 28.0f, 26.0f, 1.0f);
}

void AFateHud::DrawLevelingPathsOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	const float PanelW = FMath::Clamp(ViewW * 0.72f, 680.0f, 920.0f);
	const float PanelH = 422.0f;
	const float PanelX = FMath::FloorToFloat((ViewW - PanelW) * 0.5f);
	const float PanelY = FMath::Clamp(FMath::FloorToFloat((ViewH - PanelH) * 0.40f), 120.0f, FMath::Max(120.0f, ViewH - PanelH - 110.0f));

	DrawFramedBox(PanelX, PanelY, PanelW, PanelH, FLinearColor(0.04f, 0.04f, 0.07f, 0.95f), FateHudPalette::GoldBorder, 2.0f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.28f), PanelX + 2.0f, PanelY + 2.0f, PanelW - 4.0f, 32.0f);

	DrawText(
		TEXT("WORLD OF VELDRIS - 4 COMPLETE LEVEL 1-60 LEVELING PATHS"),
		FateHudPalette::TitleGold,
		PanelX + 16.0f,
		PanelY + 8.0f,
		MediumFont,
		0.95f,
		false);

	const float CloseBtnW = 92.0f;
	const float CloseBtnH = 24.0f;
	const float CloseBtnX = PanelX + PanelW - CloseBtnW - 8.0f;
	const float CloseBtnY = PanelY + 6.0f;
	ActiveModalCloseRect.X = CloseBtnX;
	ActiveModalCloseRect.Y = CloseBtnY;
	ActiveModalCloseRect.W = CloseBtnW;
	ActiveModalCloseRect.H = CloseBtnH;
	DrawFramedBox(
		CloseBtnX,
		CloseBtnY,
		CloseBtnW,
		CloseBtnH,
		bHoveredModalClose ? FLinearColor(0.42f, 0.14f, 0.12f, 0.96f) : FLinearColor(0.16f, 0.08f, 0.08f, 0.92f),
		bHoveredModalClose ? FateHudPalette::HoverGoldBorder : FateHudPalette::GoldBorder,
		1.5f);
	DrawText(TEXT("[X] Close"), FateHudPalette::TitleGold, CloseBtnX + 14.0f, CloseBtnY + 5.0f, SmallFont, 0.88f, false);

	DrawText(
		TEXT("Every path can carry your hero all the way from Level 1 to Level 60 -- solo, grouped, or mixed freely with zero pay-to-win."),
		FateHudPalette::ParchmentText,
		PanelX + 16.0f,
		PanelY + 40.0f,
		SmallFont,
		0.88f,
		false);

	// Use cached paths from UForgeQuestNpcSubsystem (with clean fallback if subsystem is unavailable)
	TArray<FForgeLevelingPathInfo> DisplayPaths = CachedLevelingPaths;
	if (DisplayPaths.Num() == 0)
	{
		DisplayPaths.Reserve(4);
		FForgeLevelingPathInfo P1;
		P1.PathKind = EForgeLevelingPath::LivingTownCampaign;
		P1.PathName = TEXT("Living Towns & SWTOR Campaigns");
		P1.LevelRangeSummary = TEXT("Lv. 1-60 | Story & Settlement Restoration");
		P1.AreasAndActivities = TEXT("Valenford Safe-Zone Plaza, Old River Bridge, Highspire Petitions, SWTOR Choice Chains & Town Prosperity");
		DisplayPaths.Add(P1);

		FForgeLevelingPathInfo P2;
		P2.PathKind = EForgeLevelingPath::WildernessGrindAndDungeons;
		P2.PathName = TEXT("Wilderness Hunts & Dungeons");
		P2.LevelRangeSummary = TEXT("Lv. 1-60 | Open-World Combat, Delving & 46 Lore Books");
		P2.AreasAndActivities = TEXT("Highspire Frontier, Ancient Ruins, 5-Player Dungeons, World Bosses & 46 Collectible 10+ Page Lore Tomes");
		DisplayPaths.Add(P2);

		FForgeLevelingPathInfo P3;
		P3.PathKind = EForgeLevelingPath::ArtisanTradeFrontier;
		P3.PathName = TEXT("Artisan, Miner, Lumberjack & Merchant Frontier");
		P3.LevelRangeSummary = TEXT("Lv. 1-60 | Mining, Blacksmithing, Lumberjacking & Trade");
		P3.AreasAndActivities = TEXT("Ironhollow Ore Outcrop, Scots Pine Lumberjack Forest, Master Forge Contracts & Guild Supply Caravans");
		DisplayPaths.Add(P3);

		FForgeLevelingPathInfo P4;
		P4.PathKind = EForgeLevelingPath::ContestedPvpAndTavern;
		P4.PathName = TEXT("Border PvP, Sieges & Ranked Tavern Mini-Games");
		P4.LevelRangeSummary = TEXT("Lv. 1-60 | 5000-Start ELO Mini-Games, Sieges & Olympiad");
		P4.AreasAndActivities = TEXT("Gilded Stag Tavern 5000-Start ELO Matches, Highspire Border Skirmishes, Rating-Unlocked Skins & Olympiad Arena");
		DisplayPaths.Add(P4);
	}

	const int32 TotalPathXp = FMath::Max(1, CachedProgression.TotalXp);
	const float CardGap = 10.0f;
	const float CardStartY = PanelY + 64.0f;
	const float CardW = PanelW - 32.0f;
	const float CardH = 74.0f;

	for (int32 Idx = 0; Idx < FMath::Min(DisplayPaths.Num(), 4); ++Idx)
	{
		const FForgeLevelingPathInfo& Path = DisplayPaths[Idx];
		const float CardX = PanelX + 16.0f;
		const float CardY = CardStartY + (Idx * (CardH + CardGap));
		const FLinearColor Accent = GetLevelingPathAccentColor(Path.PathKind);

		DrawFramedBox(CardX, CardY, CardW, CardH, FLinearColor(0.07f, 0.07f, 0.11f, 0.94f), Accent, 1.5f);
		DrawRect(Accent, CardX + 2.0f, CardY + 2.0f, 6.0f, CardH - 4.0f);

		const FString TitleLine = FString::Printf(TEXT("%d. %s   --   %s"), Idx + 1, *Path.PathName, *Path.LevelRangeSummary);
		DrawText(TitleLine, FateHudPalette::TitleGold, CardX + 16.0f, CardY + 7.0f, SmallFont, 0.94f, false);

		const FString XpEarnedStr = FString::Printf(TEXT("XP Earned: %d"), Path.XpEarnedOnPath);
		float XpW = 0.0f;
		float XpH = 0.0f;
		GetTextSize(XpEarnedStr, XpW, XpH, SmallFont, 0.90f);
		DrawText(XpEarnedStr, Accent, CardX + CardW - XpW - 14.0f, CardY + 8.0f, SmallFont, 0.90f, false);

		// Mini progress fill bar showing share of earned XP along this path
		const float MiniBarX = CardX + 16.0f;
		const float MiniBarY = CardY + 27.0f;
		const float MiniBarW = CardW - 30.0f;
		const float MiniBarH = 6.0f;
		DrawRect(FateHudPalette::XpTrackBg, MiniBarX, MiniBarY, MiniBarW, MiniBarH);
		if (Path.XpEarnedOnPath > 0)
		{
			const float ShareRatio = FMath::Clamp(static_cast<float>(Path.XpEarnedOnPath) / static_cast<float>(TotalPathXp), 0.04f, 1.0f);
			DrawRect(Accent, MiniBarX, MiniBarY, MiniBarW * ShareRatio, MiniBarH);
		}

		DrawWrappedText(
			Path.AreasAndActivities,
			SmallFont,
			0.86f,
			FateHudPalette::ParchmentText,
			CardX + 16.0f,
			CardY + 38.0f,
			CardW - 30.0f,
			32.0f,
			2.0f);
	}

	// Footer summary strip
	const float FooterY = PanelY + PanelH - 30.0f;
	DrawRect(FateHudPalette::TelemetryStripBg, PanelX + 4.0f, FooterY - 2.0f, PanelW - 8.0f, 28.0f);
	const FString FooterSummary = FString::Printf(
		TEXT("Hero Level: %d/60  |  Total XP: %d  |  Valenford Prosperity: %d%%  |  SWTOR Ethos: %s (Tank %d / DPS %d / Heals %d)"),
		CachedProgression.Level,
		CachedProgression.TotalXp,
		CachedProgression.ValenfordProsperity,
		*CachedDominantRoleAffinity,
		CachedProgression.TankAffinity,
		CachedProgression.DpsAffinity,
		CachedProgression.HealsAffinity);
	DrawText(FooterSummary, FateHudPalette::TitleGold, PanelX + 16.0f, FooterY + 5.0f, SmallFont, 0.88f, false);
}

void AFateHud::DrawTopLeftPlate(UFont* MediumFont, UFont* SmallFont)
{
	const float PlateX = 16.0f;
	const float PlateY = 16.0f;
	const float PlateW = 504.0f;
	const float PlateH = 116.0f;

	DrawFramedBox(PlateX, PlateY, PlateW, PlateH, FateHudPalette::PanelBg, FateHudPalette::GoldBorder, 2.0f);

	// Decorative gold accent stripe along top inner edge
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.28f), PlateX + 2.0f, PlateY + 2.0f, PlateW - 4.0f, 24.0f);

	DrawText(
		CachedPlateTitle,
		FateHudPalette::TitleGold,
		PlateX + 12.0f,
		PlateY + 6.0f,
		MediumFont,
		0.92f,
		false);

	// Cached Rust MMO connection & active wire codec status
	const FLinearColor StatusColor = bCachedMmoConnected ? FateHudPalette::OnlineGreen : FateHudPalette::OfflineAmber;
	DrawRect(StatusColor, PlateX + 12.0f, PlateY + 35.0f, 8.0f, 8.0f);
	DrawText(CachedMmoStatusText, StatusColor, PlateX + 26.0f, PlateY + 31.0f, SmallFont, 0.92f, false);

	// Recessed live performance telemetry strip (zero per-frame heap/stat churn)
	DrawRect(FateHudPalette::TelemetryStripBg, PlateX + 6.0f, PlateY + 48.0f, PlateW - 12.0f, 38.0f);

	const float TelemetryScaleRow1 = 0.92f;
	float FpsPrefixW = 0.0f;
	float FpsPrefixH = 0.0f;
	GetTextSize(CachedFpsPrefixText, FpsPrefixW, FpsPrefixH, SmallFont, TelemetryScaleRow1);

	DrawText(CachedFpsPrefixText, CachedFpsColor, PlateX + 12.0f, PlateY + 51.0f, SmallFont, TelemetryScaleRow1, false);
	DrawText(
		CachedTelemetryDetailLine1,
		FateHudPalette::ParchmentText,
		PlateX + 12.0f + FpsPrefixW,
		PlateY + 51.0f,
		SmallFont,
		TelemetryScaleRow1,
		false);

	DrawText(
		CachedTelemetryDetailLine2,
		FateHudPalette::ParchmentText,
		PlateX + 12.0f,
		PlateY + 69.0f,
		SmallFont,
		0.90f,
		false);

	DrawText(CachedHudStateLine, FateHudPalette::MutedText, PlateX + 12.0f, PlateY + 93.0f, SmallFont, 0.92f, false);
}

void AFateHud::DrawHelpOverlay(UFont* SmallFont, float ViewW, float& OutBottomY)
{
	if (!bHelpOverlayVisible)
	{
		const float PillW = 242.0f;
		const float PillH = 26.0f;
		const float PillX = FMath::Max(16.0f, ViewW - PillW - 16.0f);
		const float PillY = 16.0f;
		DrawFramedBox(PillX, PillY, PillW, PillH, FateHudPalette::PanelBg, FateHudPalette::SubtleBorder, 1.5f);
		DrawText(CachedCollapsedControlsLabel, FateHudPalette::MutedText, PillX + 10.0f, PillY + 6.0f, SmallFont, 0.90f, false);
		OutBottomY = PillY + PillH;
		return;
	}

	const int32 LineCount = CachedHelpLines.Num();
	const float BoxW = 472.0f;
	const float LineH = 17.0f;
	const float BoxH = 18.0f + (LineCount * LineH);
	const float BoxX = FMath::Max(16.0f, ViewW - BoxW - 16.0f);
	const float BoxY = 16.0f;

	DrawFramedBox(BoxX, BoxY, BoxW, BoxH, FateHudPalette::PanelBg, FateHudPalette::GoldBorder, 1.5f);
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.22f), BoxX + 2.0f, BoxY + 2.0f, BoxW - 4.0f, 20.0f);

	for (int32 Idx = 0; Idx < LineCount; ++Idx)
	{
		const FLinearColor LineColor = (Idx == 0) ? FateHudPalette::TitleGold : FateHudPalette::ParchmentText;
		const float LineScale = (Idx == 0) ? 0.92f : 0.88f;
		DrawText(CachedHelpLines[Idx], LineColor, BoxX + 10.0f, BoxY + 6.0f + (Idx * LineH), SmallFont, LineScale, false);
	}

	OutBottomY = BoxY + BoxH;
}

void AFateHud::DrawKeybindsOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	const float PanelW = FMath::Clamp(ViewW * 0.68f, 640.0f, 820.0f);
	const float PanelH = 326.0f;
	const float PanelX = FMath::FloorToFloat((ViewW - PanelW) * 0.5f);
	const float PanelY = FMath::Clamp(FMath::FloorToFloat((ViewH - PanelH) * 0.36f), 140.0f, FMath::Max(140.0f, ViewH - PanelH - 120.0f));

	DrawFramedBox(PanelX, PanelY, PanelW, PanelH, FateHudPalette::PanelBg, FateHudPalette::GoldBorder, 2.0f);

	// Header stripe
	DrawRect(FLinearColor(0.76f, 0.60f, 0.25f, 0.28f), PanelX + 2.0f, PanelY + 2.0f, PanelW - 4.0f, 30.0f);
	DrawText(CachedKeybindsTitle, FateHudPalette::TitleGold, PanelX + 16.0f, PanelY + 8.0f, MediumFont, 0.95f, false);

	const float ColGap = 20.0f;
	const float ColW = (PanelW - 32.0f - ColGap) * 0.5f;
	const float LeftColX = PanelX + 16.0f;
	const float RightColX = LeftColX + ColW + ColGap;
	const float ColHeaderY = PanelY + 42.0f;
	const float RowsStartY = PanelY + 64.0f;
	const float RowH = 20.0f;

	// Vertical center divider between columns
	DrawRect(FateHudPalette::SubtleBorder, LeftColX + ColW + (ColGap * 0.5f) - 0.5f, ColHeaderY, 1.0f, PanelH - 86.0f);

	DrawText(CachedKeybindsLeftHeader, FateHudPalette::TitleGold, LeftColX, ColHeaderY, SmallFont, 0.92f, false);
	DrawText(CachedKeybindsRightHeader, FateHudPalette::TitleGold, RightColX, ColHeaderY, SmallFont, 0.92f, false);

	const int32 LeftCount = CachedKeybindsLeftLines.Num();
	for (int32 Idx = 0; Idx < LeftCount; ++Idx)
	{
		DrawText(CachedKeybindsLeftLines[Idx], FateHudPalette::ParchmentText, LeftColX, RowsStartY + (Idx * RowH), SmallFont, 0.90f, false);
	}

	const int32 RightCount = CachedKeybindsRightLines.Num();
	for (int32 Idx = 0; Idx < RightCount; ++Idx)
	{
		DrawText(CachedKeybindsRightLines[Idx], FateHudPalette::ParchmentText, RightColX, RowsStartY + (Idx * RowH), SmallFont, 0.90f, false);
	}

	// Footer bar
	const float FooterY = PanelY + PanelH - 28.0f;
	DrawRect(FateHudPalette::TelemetryStripBg, PanelX + 4.0f, FooterY - 2.0f, PanelW - 8.0f, 26.0f);
	DrawText(CachedKeybindsFooter, FateHudPalette::MutedText, PanelX + 16.0f, FooterY + 4.0f, SmallFont, 0.88f, false);
}

void AFateHud::DrawSkillBars(UFont* SmallFont, float ViewH)
{
	const FSkillBarGeometry& Geo = CachedSkillBarGeometry;
	const int32 NumBars = FMath::Clamp(Geo.NumBars, 1, MaxSkillBars);

	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : FPlatformTime::Seconds();
	const float GcdRemainingFraction = GetGlobalCooldownRemainingFraction();

	float CastFlashAlpha = 0.0f;
	if (Now < LastCastFlashEndTimeSeconds && CastFlashDurationSeconds > KINDA_SMALL_NUMBER)
	{
		CastFlashAlpha = FMath::Clamp(
			static_cast<float>((LastCastFlashEndTimeSeconds - Now) / static_cast<double>(CastFlashDurationSeconds)),
			0.0f,
			1.0f);
	}

	for (int32 BarIdx = 0; BarIdx < NumBars; ++BarIdx)
	{
		// Bar 0 sits at the bottom; Bars 1..5 stack upward
		const float BarY = ViewH - Geo.BottomMargin - Geo.BarH - (BarIdx * (Geo.BarH + Geo.BarGap));
		const FLinearColor AccentColor = GetSkillBarAccentColor(BarIdx);

		DrawFramedBox(Geo.StartX, BarY, Geo.BarW, Geo.BarH, FateHudPalette::PanelBg, FateHudPalette::GoldBorder, 1.5f);

		// Left bar-number badge (B1..B6) using prebuilt FString cache (zero allocs)
		const float BadgeX = Geo.StartX + Geo.BarPadX;
		const float BadgeY = BarY + Geo.BarPadY;
		DrawRect(FLinearColor(AccentColor.R, AccentColor.G, AccentColor.B, 0.25f), BadgeX, BadgeY, Geo.BadgeW - 4.0f, Geo.SlotH);
		DrawText(
			CachedBarBadgeLabels[BarIdx],
			FateHudPalette::TitleGold,
			BadgeX + 3.0f,
			BadgeY + FMath::Max(4.0f, (Geo.SlotH - 14.0f) * 0.5f),
			SmallFont,
			0.85f,
			false);

		for (int32 SlotIdx = 0; SlotIdx < SlotsPerSkillBar; ++SlotIdx)
		{
			const FSkillSlotRect& Rect = CachedSkillSlotRects[BarIdx][SlotIdx];
			const bool bIsHovered = (BarIdx == HoveredBarIndex && SlotIdx == HoveredSlotIndex);
			const bool bIsCastFlashing = (CastFlashAlpha > 0.0f && BarIdx == LastCastBarIndex && SlotIdx == LastCastSlotIndex);
			const bool bShowGcdSweep = (GcdRemainingFraction > 0.0f) && (BarIdx == 0 || (BarIdx == LastCastBarIndex && SlotIdx == LastCastSlotIndex));

			DrawFramedBox(Rect.X, Rect.Y, Rect.W, Rect.H, FateHudPalette::SlotBg, FateHudPalette::SubtleBorder, 1.0f);

			// Subtle category color accent line at top of slot
			DrawRect(AccentColor, Rect.X + 1.0f, Rect.Y + 1.0f, Rect.W - 2.0f, 2.5f);

			// Subtle gold hover inner tint
			if (bIsHovered)
			{
				DrawRect(FateHudPalette::HoverGoldFill, Rect.X + 1.0f, Rect.Y + 1.0f, Rect.W - 2.0f, Rect.H - 2.0f);
			}

			// Keybind hint (top-left of slot, zero heap allocs)
			const FString& KeyLabel = CachedKeybindLabels[BarIdx][SlotIdx];
			DrawText(KeyLabel, FateHudPalette::TitleGold, Rect.X + 3.0f, Rect.Y + 4.0f, SmallFont, 0.78f, false);

			// Skill label (centered in lower half of slot, zero heap allocs)
			const FString& SkillName = CachedSkillSlotLabels[BarIdx][SlotIdx];
			float LabelW = 0.0f;
			float LabelH = 0.0f;
			GetTextSize(SkillName, LabelW, LabelH, SmallFont, 0.86f);

			const float TextX = Rect.X + FMath::Max(2.0f, (Rect.W - LabelW) * 0.5f);
			const float TextY = Rect.Y + FMath::Max(16.0f, Rect.H - LabelH - 4.0f);
			DrawText(SkillName, FateHudPalette::ParchmentText, TextX, TextY, SmallFont, 0.86f, false);

			// WoW Global Cooldown (1.2s) dark vertical sweep curtain + glowing frontier bar
			if (bShowGcdSweep)
			{
				const float InnerH = FMath::Max(0.0f, Rect.H - 2.0f);
				const float SweepH = InnerH * GcdRemainingFraction;
				const float SweepY = Rect.Y + 1.0f + (InnerH - SweepH);
				DrawRect(FateHudPalette::GcdSweepOverlay, Rect.X + 1.0f, SweepY, Rect.W - 2.0f, SweepH);

				if (GcdRemainingFraction > 0.02f && GcdRemainingFraction < 0.98f)
				{
					DrawRect(FateHudPalette::GcdSweepEdge, Rect.X + 1.0f, SweepY, Rect.W - 2.0f, 1.8f);
				}
			}

			// Cast activation bright-gold flash fill
			if (bIsCastFlashing)
			{
				FLinearColor FlashFill = FateHudPalette::CastFlashGoldFill;
				FlashFill.A *= CastFlashAlpha;
				DrawRect(FlashFill, Rect.X + 1.0f, Rect.Y + 1.0f, Rect.W - 2.0f, Rect.H - 2.0f);
			}

			// Crisp bright-gold border on top for active cast flash or cursor hover
			if (bIsCastFlashing)
			{
				FLinearColor FlashBorder = FateHudPalette::CastFlashGoldBorder;
				FlashBorder.A = bIsHovered ? 1.0f : FMath::Max(0.55f, CastFlashAlpha);
				DrawBorderRect(Rect.X, Rect.Y, Rect.W, Rect.H, FlashBorder, 2.5f);
			}
			else if (bIsHovered)
			{
				DrawBorderRect(Rect.X, Rect.Y, Rect.W, Rect.H, FateHudPalette::HoverGoldBorder, 2.0f);
			}
		}
	}
}

void AFateHud::DrawLoreBookOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	EnsureLoreBooksLoaded();

	// Full-screen dim backdrop
	DrawRect(FateHudPalette::BookDimBackdrop, 0.0f, 0.0f, ViewW, ViewH);

	const float BookW = FMath::Clamp(ViewW * 0.74f, 640.0f, 1080.0f);
	const float BookH = FMath::Clamp(ViewH * 0.68f, 420.0f, 680.0f);
	const float BookX = FMath::FloorToFloat((ViewW - BookW) * 0.5f);
	const float BookY = FMath::Clamp(FMath::FloorToFloat((ViewH - BookH) * 0.44f), 28.0f, ViewH - BookH - 28.0f);

	// Outer leather tome cover with antique gold rim
	DrawFramedBox(BookX, BookY, BookW, BookH, FateHudPalette::BookLeatherCover, FateHudPalette::GoldBorder, 3.0f);

	// Header banner inside cover
	const float HeaderH = 66.0f;
	DrawRect(FLinearColor(0.08f, 0.05f, 0.04f, 0.85f), BookX + 4.0f, BookY + 4.0f, BookW - 8.0f, HeaderH);

	const float FooterH = 38.0f;
	const float PagePad = 14.0f;
	const float SpineW = 14.0f;
	const float PageTop = BookY + HeaderH + 10.0f;
	const float PageH = BookH - HeaderH - FooterH - 20.0f;
	const float PageW = (BookW - (PagePad * 2.0f) - SpineW) * 0.5f;
	const float LeftPageX = BookX + PagePad;
	const float RightPageX = LeftPageX + PageW + SpineW;

	if (!LoadedBooks.IsValidIndex(CurrentBookIndex))
	{
		DrawText(
			TEXT("Veldris Lore Archive - No Lore Books Found"),
			FateHudPalette::TitleGold,
			BookX + 20.0f,
			BookY + 14.0f,
			MediumFont,
			1.05f,
			false);

		DrawFramedBox(LeftPageX, PageTop, BookW - (PagePad * 2.0f), PageH, FateHudPalette::BookParchment, FateHudPalette::SubtleBorder, 1.5f);

		const FString FallbackMsg = FString::Printf(
			TEXT("Could not locate starter_lore_books.json.\nExpected path:\n%s\n\nPress [B] to close the Lore Book Reader."),
			*UForgeLoreLibrary::ResolveDefaultLoreBooksPath());
		DrawWrappedText(FallbackMsg, SmallFont, 1.05f, FateHudPalette::BookInk, LeftPageX + 24.0f, PageTop + 24.0f, BookW - (PagePad * 2.0f) - 48.0f, PageH - 48.0f);
		return;
	}

	const FForgeLoreBook& ActiveBook = LoadedBooks[CurrentBookIndex];

	// Title + Book index
	const FString HeaderTitle = FString::Printf(
		TEXT("%s   (Book %d / %d)"),
		*ActiveBook.Title,
		CurrentBookIndex + 1,
		LoadedBooks.Num());
	DrawText(HeaderTitle, FateHudPalette::TitleGold, BookX + 18.0f, BookY + 12.0f, MediumFont, 1.05f, false);

	// Metadata subtitle: Author, Era, Region, optional Quest Clue
	const FString EraText = (ActiveBook.EraYearsAgo > 0)
		? FString::Printf(TEXT("%d Years Ago"), ActiveBook.EraYearsAgo)
		: TEXT("Current Era");
	FString MetaLine = FString::Printf(
		TEXT("Author: %s   |   Era: %s   |   Region: %s"),
		ActiveBook.Author.IsEmpty() ? TEXT("Unknown Scribe") : *ActiveBook.Author,
		*EraText,
		ActiveBook.RegionTag.IsEmpty() ? TEXT("Veldris") : *ActiveBook.RegionTag);
	if (!ActiveBook.QuestClueTag.IsEmpty())
	{
		MetaLine += FString::Printf(TEXT("   |   Clue: %s"), *ActiveBook.QuestClueTag);
	}
	DrawText(MetaLine, FateHudPalette::ParchmentText, BookX + 18.0f, BookY + 40.0f, SmallFont, 0.96f, false);

	// Twin parchment pages + central book spine
	DrawFramedBox(LeftPageX, PageTop, PageW, PageH, FateHudPalette::BookParchment, FateHudPalette::SubtleBorder, 1.5f);
	DrawFramedBox(RightPageX, PageTop, PageW, PageH, FateHudPalette::BookParchment, FateHudPalette::SubtleBorder, 1.5f);
	DrawRect(FateHudPalette::BookSpineShadow, LeftPageX + PageW, PageTop, SpineW, PageH);
	DrawRect(FLinearColor(0.28f, 0.21f, 0.14f, 0.70f), LeftPageX + PageW + (SpineW * 0.5f) - 1.0f, PageTop, 2.0f, PageH);

	FString LeftPageText;
	FString RightPageText;
	int32 LeftPageNum = 0;
	int32 RightPageNum = 0;
	int32 TotalSpreads = 0;

	const bool bHasSpread = UForgeLoreLibrary::GetTwoPageSpread(
		ActiveBook,
		CurrentSpreadIndex,
		LeftPageText,
		RightPageText,
		LeftPageNum,
		RightPageNum,
		TotalSpreads);

	const int32 TotalPages = ActiveBook.Pages.Num();
	if (bHasSpread)
	{
		const float InnerMargin = 22.0f;
		const float PageTextW = PageW - (InnerMargin * 2.0f);
		const float PageTextH = PageH - (InnerMargin * 2.0f) - 24.0f;

		if (!LeftPageText.IsEmpty())
		{
			DrawWrappedText(
				LeftPageText,
				SmallFont,
				1.02f,
				FateHudPalette::BookInk,
				LeftPageX + InnerMargin,
				PageTop + InnerMargin,
				PageTextW,
				PageTextH,
				4.0f);
		}

		if (!RightPageText.IsEmpty())
		{
			DrawWrappedText(
				RightPageText,
				SmallFont,
				1.02f,
				FateHudPalette::BookInk,
				RightPageX + InnerMargin,
				PageTop + InnerMargin,
				PageTextW,
				PageTextH,
				4.0f);
		}
		else
		{
			DrawText(
				TEXT("~ Finis ~"),
				FateHudPalette::BookInkMuted,
				RightPageX + (PageW * 0.5f) - 34.0f,
				PageTop + (PageH * 0.45f),
				MediumFont,
				0.95f,
				false);
		}

		// Individual page numbers at bottom of left/right parchment
		if (LeftPageNum > 0)
		{
			const FString LeftNumStr = FString::Printf(TEXT("- %d -"), LeftPageNum);
			float NumW = 0.0f;
			float NumH = 0.0f;
			GetTextSize(LeftNumStr, NumW, NumH, SmallFont, 0.95f);
			DrawText(LeftNumStr, FateHudPalette::BookInkMuted, LeftPageX + ((PageW - NumW) * 0.5f), PageTop + PageH - 24.0f, SmallFont, 0.95f, false);
		}

		if (RightPageNum > 0)
		{
			const FString RightNumStr = FString::Printf(TEXT("- %d -"), RightPageNum);
			float NumW = 0.0f;
			float NumH = 0.0f;
			GetTextSize(RightNumStr, NumW, NumH, SmallFont, 0.95f);
			DrawText(RightNumStr, FateHudPalette::BookInkMuted, RightPageX + ((PageW - NumW) * 0.5f), PageTop + PageH - 24.0f, SmallFont, 0.95f, false);
		}
	}

	// Footer bar: combined page summary + keyboard controls
	const float FooterY = BookY + BookH - FooterH;
	DrawRect(FLinearColor(0.08f, 0.05f, 0.04f, 0.85f), BookX + 4.0f, FooterY, BookW - 8.0f, FooterH - 4.0f);

	const FString PageSummary = (RightPageNum > 0)
		? FString::Printf(TEXT("Page %d-%d / %d"), LeftPageNum, RightPageNum, TotalPages)
		: FString::Printf(TEXT("Page %d / %d"), LeftPageNum, TotalPages);

	DrawText(PageSummary, FateHudPalette::TitleGold, BookX + 18.0f, FooterY + 9.0f, SmallFont, 1.0f, false);

	const FString NavHint = TEXT("[ , / . ] Turn Pages    |    [ [ / ] ] Prev / Next Book    |    [ B ] Close");
	float HintW = 0.0f;
	float HintH = 0.0f;
	GetTextSize(NavHint, HintW, HintH, SmallFont, 0.95f);
	DrawText(NavHint, FateHudPalette::ParchmentText, BookX + BookW - HintW - 18.0f, FooterY + 9.0f, SmallFont, 0.95f, false);
}

void AFateHud::DrawStatusToast(UFont* MediumFont, float ViewW)
{
	if (StatusToastMessage.IsEmpty())
	{
		return;
	}

	const UWorld* World = GetWorld();
	const double Now = World ? World->GetTimeSeconds() : 0.0;
	if (Now >= StatusToastExpireTime)
	{
		StatusToastMessage.Reset();
		return;
	}

	const float Remaining = static_cast<float>(StatusToastExpireTime - Now);
	const float Alpha = FMath::Clamp(Remaining / 0.5f, 0.0f, 1.0f);

	float TextW = 0.0f;
	float TextH = 0.0f;
	GetTextSize(StatusToastMessage, TextW, TextH, MediumFont, 0.95f);

	const float ToastW = TextW + 32.0f;
	const float ToastH = TextH + 16.0f;
	const float ToastX = FMath::FloorToFloat((ViewW - ToastW) * 0.5f);
	const bool bOverlapsTopPlates = (ToastX < 528.0f) || (bHelpOverlayVisible && ((ToastX + ToastW) > (ViewW - 496.0f)));
	const float ToastY = bOverlapsTopPlates ? 142.0f : 20.0f;

	FLinearColor Fill = FateHudPalette::PanelBg;
	Fill.A *= Alpha;
	FLinearColor Border = FateHudPalette::GoldBorder;
	Border.A *= Alpha;
	FLinearColor TextCol = FateHudPalette::TitleGold;
	TextCol.A *= Alpha;

	DrawFramedBox(ToastX, ToastY, ToastW, ToastH, Fill, Border, 1.5f);
	DrawText(StatusToastMessage, TextCol, ToastX + 16.0f, ToastY + 8.0f, MediumFont, 0.95f, false);
}

void AFateHud::DrawFramedBox(
	float X,
	float Y,
	float W,
	float H,
	const FLinearColor& FillColor,
	const FLinearColor& BorderColor,
	float BorderThickness)
{
	DrawRect(FillColor, X, Y, W, H);
	DrawBorderRect(X, Y, W, H, BorderColor, BorderThickness);
}

void AFateHud::DrawBorderRect(
	float X,
	float Y,
	float W,
	float H,
	const FLinearColor& BorderColor,
	float BorderThickness)
{
	if (BorderThickness > 0.0f)
	{
		DrawRect(BorderColor, X, Y, W, BorderThickness);
		DrawRect(BorderColor, X, Y + H - BorderThickness, W, BorderThickness);
		DrawRect(BorderColor, X, Y, BorderThickness, H);
		DrawRect(BorderColor, X + W - BorderThickness, Y, BorderThickness, H);
	}
}

void AFateHud::DrawWrappedText(
	const FString& InText,
	UFont* InFont,
	float Scale,
	const FLinearColor& TextColor,
	float X,
	float Y,
	float MaxWidth,
	float MaxHeight,
	float LineSpacing)
{
	if (InText.IsEmpty() || !InFont || MaxWidth <= 10.0f || MaxHeight <= 10.0f)
	{
		return;
	}

	float SampleW = 0.0f;
	float LineH = 14.0f;
	GetTextSize(TEXT("Ag"), SampleW, LineH, InFont, Scale);
	const float StepY = FMath::Max(12.0f, LineH) + LineSpacing;

	// Bounded cache keyed by (Font, Scale, RoundedWidth, Text) to eliminate per-frame string splitting
	const FString CacheKey = FString::Printf(
		TEXT("%p|%d|%d|%s"),
		InFont,
		FMath::RoundToInt(Scale * 100.0f),
		FMath::RoundToInt(MaxWidth),
		*InText);

	TArray<FString>* CachedLines = WrappedTextCache.Find(CacheKey);
	if (!CachedLines)
	{
		if (WrappedTextCache.Num() >= 256)
		{
			WrappedTextCache.Reset();
		}

		TArray<FString> ComputedLines;
		FString Normalized = InText;
		Normalized.ReplaceInline(TEXT("\r\n"), TEXT("\n"));
		Normalized.ReplaceInline(TEXT("\r"), TEXT("\n"));

		TArray<FString> Paragraphs;
		Normalized.ParseIntoArray(Paragraphs, TEXT("\n"), false);

		for (const FString& Paragraph : Paragraphs)
		{
			if (Paragraph.IsEmpty())
			{
				ComputedLines.Add(FString());
				continue;
			}

			TArray<FString> Words;
			Paragraph.ParseIntoArrayWS(Words);

			FString CurrentLine;
			for (const FString& Word : Words)
			{
				const FString Candidate = CurrentLine.IsEmpty() ? Word : (CurrentLine + TEXT(" ") + Word);
				float CandW = 0.0f;
				float CandH = 0.0f;
				GetTextSize(Candidate, CandW, CandH, InFont, Scale);

				if (CandW <= MaxWidth || CurrentLine.IsEmpty())
				{
					CurrentLine = Candidate;
				}
				else
				{
					ComputedLines.Add(CurrentLine);
					CurrentLine = Word;
				}
			}

			if (!CurrentLine.IsEmpty())
			{
				ComputedLines.Add(CurrentLine);
			}
		}

		CachedLines = &WrappedTextCache.Add(CacheKey, MoveTemp(ComputedLines));
	}

	float CursorY = Y;
	const float LimitY = Y + MaxHeight;
	for (const FString& Line : *CachedLines)
	{
		if (CursorY + LineH > LimitY)
		{
			break;
		}
		if (Line.IsEmpty())
		{
			CursorY += StepY * 0.7f;
			continue;
		}
		DrawText(Line, TextColor, X, CursorY, InFont, Scale, false);
		CursorY += StepY;
	}
}

FString AFateHud::GetGraphicsQualityLabel(EForgeGraphicsQuality Quality)
{
	switch (Quality)
	{
	case EForgeGraphicsQuality::Low:
		return TEXT("Low");
	case EForgeGraphicsQuality::Medium:
		return TEXT("Medium");
	case EForgeGraphicsQuality::High:
		return TEXT("High");
	case EForgeGraphicsQuality::Epic:
		return TEXT("Epic");
	case EForgeGraphicsQuality::Cinematic:
		return TEXT("Cinematic");
	default:
		return TEXT("High");
	}
}

FLinearColor AFateHud::GetFpsStatusColor(float Fps)
{
	if (Fps >= 60.0f)
	{
		return FateHudPalette::OnlineGreen;
	}
	if (Fps >= 30.0f)
	{
		return FateHudPalette::TitleGold;
	}
	return FateHudPalette::FpsRed;
}

FString AFateHud::GetSkillBarKeybindLabel(int32 BarIndex, int32 SlotIndex)
{
	static const TCHAR* BaseKeys[12] = {
		TEXT("1"), TEXT("2"), TEXT("3"), TEXT("4"), TEXT("5"), TEXT("6"),
		TEXT("7"), TEXT("8"), TEXT("9"), TEXT("0"), TEXT("-"), TEXT("=")
	};

	const int32 ClampedSlot = FMath::Clamp(SlotIndex, 0, 11);
	const TCHAR* KeyToken = BaseKeys[ClampedSlot];

	switch (BarIndex)
	{
	case 0:
		return FString(KeyToken);
	case 1:
		return FString::Printf(TEXT("S+%s"), KeyToken);
	case 2:
		return FString::Printf(TEXT("C+%s"), KeyToken);
	case 3:
		return FString::Printf(TEXT("A+%s"), KeyToken);
	case 4:
		return FString::Printf(TEXT("X+%s"), KeyToken);
	case 5:
	default:
		return FString::Printf(TEXT("M+%s"), KeyToken);
	}
}

FString AFateHud::GetSkillSlotLabel(int32 BarIndex, int32 SlotIndex)
{
	static const TCHAR* BarSkills[6][12] = {
		{
			TEXT("Strike"), TEXT("Flame"), TEXT("Heal"), TEXT("Mine"),
			TEXT("Chop"), TEXT("Stealth"), TEXT("Lockpick"), TEXT("Jump"),
			TEXT("Parry"), TEXT("Dash"), TEXT("Torch"), TEXT("Camp")
		},
		{
			TEXT("Smelt"), TEXT("Forge"), TEXT("Weave"), TEXT("Skin"),
			TEXT("Herb"), TEXT("Cook"), TEXT("Fish"), TEXT("Tailor"),
			TEXT("Tinker"), TEXT("Alch"), TEXT("Trade"), TEXT("Bank")
		},
		{
			TEXT("Bolt"), TEXT("Frost"), TEXT("Ward"), TEXT("Blink"),
			TEXT("Light"), TEXT("Curse"), TEXT("Mend"), TEXT("Drain"),
			TEXT("Nova"), TEXT("Rune"), TEXT("Gaze"), TEXT("Pact")
		},
		{
			TEXT("Guard"), TEXT("Safe"), TEXT("Deed"), TEXT("Repair"),
			TEXT("Gate"), TEXT("Trap"), TEXT("Alarm"), TEXT("Vault"),
			TEXT("Banner"), TEXT("Siege"), TEXT("Scout"), TEXT("Horn")
		},
		{
			TEXT("Emote"), TEXT("Wave"), TEXT("Bow"), TEXT("Sit"),
			TEXT("Rest"), TEXT("Duel"), TEXT("Party"), TEXT("Guild"),
			TEXT("Map"), TEXT("Lore"), TEXT("Quest"), TEXT("Mail")
		},
		{
			TEXT("HP Pot"), TEXT("MP Pot"), TEXT("Bread"), TEXT("Ale"),
			TEXT("Bandge"), TEXT("Antidt"), TEXT("Oil"), TEXT("Whet"),
			TEXT("Pick"), TEXT("Axe"), TEXT("Mount"), TEXT("Recall")
		}
	};

	const int32 ClampedBar = FMath::Clamp(BarIndex, 0, 5);
	const int32 ClampedSlot = FMath::Clamp(SlotIndex, 0, 11);
	return FString(BarSkills[ClampedBar][ClampedSlot]);
}

FString AFateHud::GetSkillCastDisplayName(int32 BarIndex, int32 SlotIndex)
{
	if (BarIndex == 0)
	{
		static const TCHAR* PrimaryBarCastNames[6] = {
			TEXT("Heroic Strike"),
			TEXT("Ember Bolt"),
			TEXT("Radiant Mend"),
			TEXT("Vein Strike"),
			TEXT("Timber Cleave"),
			TEXT("Shadow Veil")
		};

		if (SlotIndex >= 0 && SlotIndex < 6)
		{
			return FString(PrimaryBarCastNames[SlotIndex]);
		}
	}

	return GetSkillSlotLabel(BarIndex, SlotIndex);
}

FLinearColor AFateHud::GetSkillBarAccentColor(int32 BarIndex)
{
	switch (BarIndex)
	{
	case 0:
		return FLinearColor(0.78f, 0.22f, 0.20f, 0.90f); // Combat Crimson
	case 1:
		return FLinearColor(0.84f, 0.56f, 0.18f, 0.90f); // Profession Amber
	case 2:
		return FLinearColor(0.24f, 0.52f, 0.88f, 0.90f); // Arcane Sapphire
	case 3:
		return FLinearColor(0.72f, 0.60f, 0.24f, 0.90f); // Estate Gold
	case 4:
		return FLinearColor(0.26f, 0.70f, 0.44f, 0.90f); // Social Emerald
	case 5:
	default:
		return FLinearColor(0.62f, 0.36f, 0.78f, 0.90f); // Utility Amethyst
	}
}

FLinearColor AFateHud::GetDialogueToneColor(EForgeDialogueTone Tone)
{
	switch (Tone)
	{
	case EForgeDialogueTone::VanguardNoble:
		return FateHudPalette::ToneVanguardGold;
	case EForgeDialogueTone::BoldTactical:
		return FateHudPalette::ToneTacticalCrimson;
	case EForgeDialogueTone::CompassionateArcane:
	default:
		return FateHudPalette::ToneCompassionateEmerald;
	}
}

FString AFateHud::GetDialogueToneTag(EForgeDialogueTone Tone, const FString& RoleHint)
{
	switch (Tone)
	{
	case EForgeDialogueTone::VanguardNoble:
		return (RoleHint.IsEmpty() || RoleHint.Equals(TEXT("[Tank]"), ESearchCase::IgnoreCase))
			? TEXT("[Vanguard / Tank]")
			: FString::Printf(TEXT("[Vanguard] %s"), *RoleHint);
	case EForgeDialogueTone::BoldTactical:
		return (RoleHint.IsEmpty() || RoleHint.Equals(TEXT("[DPS]"), ESearchCase::IgnoreCase))
			? TEXT("[Tactical / DPS]")
			: FString::Printf(TEXT("[Tactical] %s"), *RoleHint);
	case EForgeDialogueTone::CompassionateArcane:
	default:
		return (RoleHint.IsEmpty() || RoleHint.Equals(TEXT("[Heals]"), ESearchCase::IgnoreCase))
			? TEXT("[Compassionate / Heals]")
			: FString::Printf(TEXT("[Compassionate] %s"), *RoleHint);
	}
}

FLinearColor AFateHud::GetLevelingPathAccentColor(EForgeLevelingPath PathKind)
{
	switch (PathKind)
	{
	case EForgeLevelingPath::LivingTownCampaign:
		return FLinearColor(0.95f, 0.78f, 0.30f, 0.96f); // Royal Gold
	case EForgeLevelingPath::WildernessGrindAndDungeons:
		return FLinearColor(0.32f, 0.60f, 0.96f, 0.96f); // Arcane Sapphire
	case EForgeLevelingPath::ArtisanTradeFrontier:
		return FLinearColor(0.90f, 0.56f, 0.20f, 0.96f); // Forge Amber
	case EForgeLevelingPath::ContestedPvpAndTavern:
	default:
		return FLinearColor(0.86f, 0.28f, 0.30f, 0.96f); // Skirmish Crimson
	}
}
