// Copyright Veldris Open Forge. MIT License.

#include "FateHud.h"

#include "Algo/Sort.h"
#include "Containers/ArrayView.h"
#include "Engine/Canvas.h"
#include "Engine/Engine.h"
#include "Engine/Font.h"
#include "Engine/GameInstance.h"
#include "Engine/World.h"
#include "ForgeMmoSubsystem.h"
#include "ForgePlayerCharacter.h"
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
	CachedCollapsedControlsLabel = TEXT("[H] Controls | [K] Keys");

	CachedHelpLines.Reset();
	CachedHelpLines.Reserve(5);
	CachedHelpLines.Add(TEXT("WOW CONTROLS  ([H] Hide | [K] Keybinds)"));
	CachedHelpLines.Add(TEXT("W/S Move & Backpedal | A/D Turn (Strafe w/ RMB) | Q/E Strafe"));
	CachedHelpLines.Add(TEXT("LMB Orbit Camera | RMB Steer | LMB+RMB Run | NumLock/MMB Auto-Run"));
	CachedHelpLines.Add(TEXT("Space Jump | Scroll/V 1st-3rd | 1-6 or Click Cast | F1-F6 Bars"));
	CachedHelpLines.Add(TEXT("F7-F11 Perf/Quality/FPS/VSync | B 46 Books ([ / ]  , / .)"));

	CachedKeybindsTitle = TEXT("WORLD OF VELDRIS - WOW KEYBINDS REFERENCE  ([K] Close)");
	CachedKeybindsLeftHeader = TEXT("MOVEMENT & CAMERA (WOW DEFAULT)");
	CachedKeybindsRightHeader = TEXT("ACTION BARS, GRAPHICS & ARCHIVE");
	CachedKeybindsFooter = TEXT("Tip: Hover & Left-Click any Action Bar slot with the MMO cursor or press 1-6 to cast (1.2s GCD).");

	CachedKeybindsLeftLines.Reset();
	CachedKeybindsLeftLines.Reserve(9);
	CachedKeybindsLeftLines.Add(TEXT("W / S           : Move Forward / Backpedal"));
	CachedKeybindsLeftLines.Add(TEXT("A / D           : Turn Left / Right (Strafe w/ RMB)"));
	CachedKeybindsLeftLines.Add(TEXT("Q / E           : Strafe Left / Right"));
	CachedKeybindsLeftLines.Add(TEXT("LMB Drag        : Orbit Camera Freely"));
	CachedKeybindsLeftLines.Add(TEXT("RMB Drag        : Steer Character & Camera"));
	CachedKeybindsLeftLines.Add(TEXT("LMB + RMB       : Hold Both to Run Forward"));
	CachedKeybindsLeftLines.Add(TEXT("NumLock / MMB   : Toggle Auto-Run"));
	CachedKeybindsLeftLines.Add(TEXT("Space / Shift   : Jump / Sprint"));
	CachedKeybindsLeftLines.Add(TEXT("Scroll / V      : Smooth Zoom / 1st-3rd Toggle"));

	CachedKeybindsRightLines.Reset();
	CachedKeybindsRightLines.Reserve(9);
	CachedKeybindsRightLines.Add(TEXT("1 - 6 / Click   : Cast Bar 1 Skill (1.2s GCD)"));
	CachedKeybindsRightLines.Add(TEXT("F1 - F6         : Show 1 to 6 Action Bars"));
	CachedKeybindsRightLines.Add(TEXT("F7 / F8         : Step Graphics Quality (- / +)"));
	CachedKeybindsRightLines.Add(TEXT("F9              : Auto-Optimize GPU / TSR / Lumen"));
	CachedKeybindsRightLines.Add(TEXT("F10             : Cycle FPS Cap (60/120/Uncapped)"));
	CachedKeybindsRightLines.Add(TEXT("F11             : Toggle VSync ON / OFF"));
	CachedKeybindsRightLines.Add(TEXT("B               : Open / Close 46 Lore Books"));
	CachedKeybindsRightLines.Add(TEXT("[ / ]  &  , / . : Switch Lore Book / Turn Pages"));
	CachedKeybindsRightLines.Add(TEXT("H / K           : Toggle Controls Strip / Keybinds"));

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
	}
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

	if (PC->WasInputKeyJustPressed(EKeys::F1))
	{
		SetVisibleSkillBars(1);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F2))
	{
		SetVisibleSkillBars(2);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F3))
	{
		SetVisibleSkillBars(3);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F4))
	{
		SetVisibleSkillBars(4);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F5))
	{
		SetVisibleSkillBars(5);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F6))
	{
		SetVisibleSkillBars(6);
	}

	if (PC->WasInputKeyJustPressed(EKeys::F7))
	{
		StepGraphicsQuality(-1);
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F8))
	{
		StepGraphicsQuality(1);
	}

	if (PC->WasInputKeyJustPressed(EKeys::F9))
	{
		RunAutoOptimizeGraphics();
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F10))
	{
		CycleFrameRateLimit();
	}
	else if (PC->WasInputKeyJustPressed(EKeys::F11))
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

	// Bar 1 WoW hotkeys 1-6 (disabled while full-screen Lore Book modal is open)
	if (!bBookReaderOpen)
	{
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
		TEXT("Skill Bars: %d/6 (F1-F6)  |  Lore Tomes: %d ([B])  |  [K] Keybinds"),
		VisibleSkillBarCount,
		LoadedBooks.Num());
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
	if (!PC || bBookReaderOpen)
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

		if (bLeftClickJustPressed && HoveredBarIndex != INDEX_NONE && HoveredSlotIndex != INDEX_NONE)
		{
			TriggerSkillSlotCast(HoveredBarIndex, HoveredSlotIndex);
		}
	}
	else if (bWasCursorVisibleLastFrame && bLeftClickJustPressed && PrevHoveredBar != INDEX_NONE && PrevHoveredSlot != INDEX_NONE)
	{
		// Cursor was visible and hovered over this slot right as LMB was pressed (even if character Tick hid cursor on LMB-down)
		TriggerSkillSlotCast(PrevHoveredBar, PrevHoveredSlot);
	}

	bWasCursorVisibleLastFrame = bCursorVisibleNow;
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

	UpdateSkillSlotLayout(ViewW, ViewH);
	UpdateSkillBarInteraction();

	DrawTopLeftPlate(MediumFont, SmallFont);
	DrawHelpOverlay(SmallFont, ViewW);
	DrawSkillBars(SmallFont, ViewH);

	if (bKeybindsOverlayVisible && !bBookReaderOpen)
	{
		DrawKeybindsOverlay(MediumFont, SmallFont, ViewW, ViewH);
	}

	if (bBookReaderOpen)
	{
		DrawLoreBookOverlay(MediumFont, SmallFont, ViewW, ViewH);
	}

	DrawStatusToast(MediumFont, ViewW);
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

void AFateHud::DrawHelpOverlay(UFont* SmallFont, float ViewW)
{
	if (!bHelpOverlayVisible)
	{
		const float PillW = 162.0f;
		const float PillH = 26.0f;
		const float PillX = FMath::Max(16.0f, ViewW - PillW - 16.0f);
		const float PillY = 16.0f;
		DrawFramedBox(PillX, PillY, PillW, PillH, FateHudPalette::PanelBg, FateHudPalette::SubtleBorder, 1.5f);
		DrawText(CachedCollapsedControlsLabel, FateHudPalette::MutedText, PillX + 10.0f, PillY + 6.0f, SmallFont, 0.92f, false);
		return;
	}

	const int32 LineCount = CachedHelpLines.Num();
	const float BoxW = 456.0f;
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
}

void AFateHud::DrawKeybindsOverlay(UFont* MediumFont, UFont* SmallFont, float ViewW, float ViewH)
{
	const float PanelW = FMath::Clamp(ViewW * 0.66f, 620.0f, 780.0f);
	const float PanelH = 286.0f;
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
	const bool bOverlapsTopPlates = (ToastX < 528.0f) || (bHelpOverlayVisible && ((ToastX + ToastW) > (ViewW - 480.0f)));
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

	FString Normalized = InText;
	Normalized.ReplaceInline(TEXT("\r\n"), TEXT("\n"));
	Normalized.ReplaceInline(TEXT("\r"), TEXT("\n"));

	TArray<FString> Paragraphs;
	Normalized.ParseIntoArray(Paragraphs, TEXT("\n"), false);

	float CursorY = Y;
	const float LimitY = Y + MaxHeight;

	for (const FString& Paragraph : Paragraphs)
	{
		if (CursorY + LineH > LimitY)
		{
			break;
		}

		if (Paragraph.IsEmpty())
		{
			CursorY += StepY * 0.7f;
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
				if (CursorY + LineH > LimitY)
				{
					return;
				}
				DrawText(CurrentLine, TextColor, X, CursorY, InFont, Scale, false);
				CursorY += StepY;
				CurrentLine = Word;
			}
		}

		if (!CurrentLine.IsEmpty())
		{
			if (CursorY + LineH > LimitY)
			{
				return;
			}
			DrawText(CurrentLine, TextColor, X, CursorY, InFont, Scale, false);
			CursorY += StepY;
		}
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
