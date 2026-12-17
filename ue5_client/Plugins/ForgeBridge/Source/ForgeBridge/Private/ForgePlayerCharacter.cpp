// Copyright Veldris Open Forge. MIT License.

#include "ForgePlayerCharacter.h"
#include "ForgeBridgeModule.h"
#include "ForgeMmoSubsystem.h"

#include "Animation/AnimInstance.h"
#include "Camera/CameraComponent.h"
#include "Components/CapsuleComponent.h"
#include "Components/InputComponent.h"
#include "Components/SkeletalMeshComponent.h"
#include "Engine/GameInstance.h"
#include "Engine/LocalPlayer.h"
#include "Engine/SkeletalMesh.h"
#include "EnhancedInputComponent.h"
#include "EnhancedInputSubsystems.h"
#include "GameFramework/CharacterMovementComponent.h"
#include "GameFramework/Controller.h"
#include "GameFramework/PlayerController.h"
#include "GameFramework/SpringArmComponent.h"
#include "InputCoreTypes.h"
#include "Misc/PackageName.h"
#include "UObject/SoftObjectPath.h"
#include "UObject/UObjectGlobals.h"

AForgePlayerCharacter::AForgePlayerCharacter()
{
	PrimaryActorTick.bCanEverTick = true;

	if (UCapsuleComponent* CapsuleComp = GetCapsuleComponent())
	{
		CapsuleComp->InitCapsuleSize(42.0f, 96.0f);
	}

	if (USkeletalMeshComponent* CharacterMesh = GetMesh())
	{
		CharacterMesh->SetRelativeLocationAndRotation(FVector(0.0f, 0.0f, -96.0f), FRotator(0.0f, -90.0f, 0.0f));
	}

	// Authentic WoW camera decoupling: character facing is controlled explicitly by RMB steering
	// and A/D keyboard turning, never snapped automatically by controller yaw or movement direction.
	bUseControllerRotationPitch = false;
	bUseControllerRotationYaw = false;
	bUseControllerRotationRoll = false;

	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->bOrientRotationToMovement = false;
		MoveComp->RotationRate = FRotator(0.0f, 540.0f, 0.0f);
		MoveComp->JumpZVelocity = 560.0f;
		MoveComp->AirControl = 0.35f;
		MoveComp->MaxWalkSpeed = WalkSpeed;
		MoveComp->MinAnalogWalkSpeed = 20.0f;
		MoveComp->BrakingDecelerationWalking = 2000.0f;
		MoveComp->BrakingDecelerationFalling = 1500.0f;
	}

	CameraBoom = CreateDefaultSubobject<USpringArmComponent>(TEXT("CameraBoom"));
	CameraBoom->SetupAttachment(RootComponent);
	CameraBoom->SetUsingAbsoluteRotation(true);
	CameraBoom->TargetArmLength = DefaultThirdPersonArmLength;
	CameraBoom->SocketOffset = ThirdPersonSocketOffset;
	CameraBoom->TargetOffset = ThirdPersonTargetOffset;
	CameraBoom->bUsePawnControlRotation = false;
	CameraBoom->bEnableCameraLag = true;
	CameraBoom->CameraLagSpeed = 12.0f;

	FollowCamera = CreateDefaultSubobject<UCameraComponent>(TEXT("FollowCamera"));
	FollowCamera->SetupAttachment(CameraBoom, USpringArmComponent::SocketName);
	FollowCamera->bUsePawnControlRotation = false;

	DesiredArmLength = DefaultThirdPersonArmLength;
	LastThirdPersonArmLength = DefaultThirdPersonArmLength;
	CameraPitch = DefaultCameraPitch;
}

void AForgePlayerCharacter::BeginPlay()
{
	Super::BeginPlay();

	DesiredArmLength = FMath::Clamp(DefaultThirdPersonArmLength, MinThirdPersonArmLength, MaxThirdPersonArmLength);
	LastThirdPersonArmLength = DesiredArmLength;
	OrbitYawOffset = 0.0f;
	CameraPitch = FMath::Clamp(DefaultCameraPitch, MinCameraPitch, MaxCameraPitch);

	bAutoRunEnabled = false;
	bLeftMouseHeld = false;
	bRightMouseHeld = false;
	bIsMouseCameraDragging = false;
	bWasDraggingWhenReleasedThisFrame = false;
	bHasSavedCursorPosition = false;
	bStrafeLeftHeld = false;
	bStrafeRightHeld = false;
	bWasManualForwardActive = false;

	if (CameraBoom)
	{
		CameraBoom->SetUsingAbsoluteRotation(true);
		CameraBoom->bUsePawnControlRotation = false;
		CameraBoom->TargetArmLength = bIsFirstPerson ? 0.0f : DesiredArmLength;
		CameraBoom->SocketOffset = bIsFirstPerson ? FirstPersonSocketOffset : ThirdPersonSocketOffset;
		CameraBoom->TargetOffset = bIsFirstPerson ? FirstPersonTargetOffset : ThirdPersonTargetOffset;
	}

	if (FollowCamera)
	{
		FollowCamera->bUsePawnControlRotation = false;
	}

	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->bOrientRotationToMovement = false;
		MoveComp->MaxWalkSpeed = bIsSprinting ? SprintSpeed : WalkSpeed;
	}

	TryAssignFallbackSkeletalMesh();
	AddDefaultInputMappingContext();
	ConfigureLocalPlayerInputMode();
	SyncCameraAndControllerRotation();
}

void AForgePlayerCharacter::NotifyControllerChanged()
{
	Super::NotifyControllerChanged();
	AddDefaultInputMappingContext();
	ConfigureLocalPlayerInputMode();
	SyncCameraAndControllerRotation();
}

void AForgePlayerCharacter::AddDefaultInputMappingContext()
{
	if (!DefaultMappingContext)
	{
		return;
	}

	if (APlayerController* PC = Cast<APlayerController>(Controller))
	{
		if (UEnhancedInputLocalPlayerSubsystem* InputSubsystem =
			ULocalPlayer::GetSubsystem<UEnhancedInputLocalPlayerSubsystem>(PC->GetLocalPlayer()))
		{
			InputSubsystem->AddMappingContext(DefaultMappingContext, 0);
		}
	}
}

void AForgePlayerCharacter::ConfigureLocalPlayerInputMode()
{
	if (!IsLocallyControlled())
	{
		return;
	}

	if (APlayerController* PC = Cast<APlayerController>(Controller))
	{
		PC->bShowMouseCursor = true;
		PC->bEnableClickEvents = true;
		PC->bEnableMouseOverEvents = true;

		FInputModeGameAndUI GameAndUiMode;
		GameAndUiMode.SetHideCursorDuringCapture(true);
		GameAndUiMode.SetLockMouseToViewportBehavior(EMouseLockMode::DoNotLock);
		PC->SetInputMode(GameAndUiMode);
	}
}

void AForgePlayerCharacter::TryAssignFallbackSkeletalMesh()
{
	USkeletalMeshComponent* MeshComp = GetMesh();
	if (!MeshComp || MeshComp->GetSkeletalMeshAsset() != nullptr)
	{
		return;
	}

	// Safe optional lookup: prioritizes verified AAA rigged Paragon Kallari character first,
	// then falls back to MetaHuman / UE5 Manny / Quinn assets if present on disk.
	static const TCHAR* CandidateMeshPaths[] = {
		TEXT("/Game/ParagonKallari/Characters/Heroes/Kallari/Meshes/Kallari.Kallari"),
		TEXT("/Game/ParagonKallari/Characters/Heroes/Kallari/Skins/DeathLotus/Meshes/Kallari_DeathLotus.Kallari_DeathLotus"),
		TEXT("/Game/MetaHumans/Player/Body/SKM_PlayerBody.SKM_PlayerBody"),
		TEXT("/Game/MetaHumans/Hero/Body/SKM_HeroBody.SKM_HeroBody"),
		TEXT("/Game/MetaHumans/Common/Female/Medium/NormalWeight/Body/f_med_nrw_body.f_med_nrw_body"),
		TEXT("/Game/MetaHumans/Common/Male/Medium/NormalWeight/Body/m_med_nrw_body.m_med_nrw_body"),
		TEXT("/Game/Characters/Mannequins/Meshes/SKM_Manny_Simple.SKM_Manny_Simple"),
		TEXT("/Game/Characters/Mannequins/Meshes/SKM_Manny.SKM_Manny"),
		TEXT("/Game/Characters/Mannequins/Meshes/SKM_Quinn_Simple.SKM_Quinn_Simple"),
		TEXT("/Game/Characters/Mannequins/Meshes/SKM_Quinn.SKM_Quinn"),
		TEXT("/Game/Characters/Player/SKM_Player.SKM_Player")
	};

	for (const TCHAR* RawPath : CandidateMeshPaths)
	{
		const FSoftObjectPath CandidatePath(RawPath);
		const FString LongPackageName = CandidatePath.GetLongPackageName();
		if (LongPackageName.IsEmpty() || !FPackageName::DoesPackageExist(LongPackageName))
		{
			continue;
		}

		if (USkeletalMesh* LoadedMesh = LoadObject<USkeletalMesh>(nullptr, *CandidatePath.ToString()))
		{
			const float GroundedMeshZ = GetCapsuleComponent()
				? -GetCapsuleComponent()->GetUnscaledCapsuleHalfHeight()
				: -96.0f;
			MeshComp->SetSkeletalMeshAsset(LoadedMesh);
			MeshComp->SetRelativeLocation(FVector(0.0f, 0.0f, GroundedMeshZ));
			MeshComp->SetRelativeRotation(FRotator(0.0f, -90.0f, 0.0f));

			if (LongPackageName.StartsWith(TEXT("/Game/ParagonKallari/")))
			{
				const FString KallariAnimPackage(TEXT("/Game/ParagonKallari/Characters/Heroes/Kallari/Kallari_AnimBlueprint"));
				if (FPackageName::DoesPackageExist(KallariAnimPackage))
				{
					if (UClass* AnimBPClass = LoadClass<UAnimInstance>(
						nullptr,
						TEXT("/Game/ParagonKallari/Characters/Heroes/Kallari/Kallari_AnimBlueprint.Kallari_AnimBlueprint_C")))
					{
						MeshComp->SetAnimationMode(EAnimationMode::AnimationBlueprint);
						MeshComp->SetAnimInstanceClass(AnimBPClass);
						UE_LOG(LogForgeBridge, Log, TEXT("Assigned Kallari AnimBlueprint: %s"), *AnimBPClass->GetPathName());
					}
				}
			}

			ApplyFirstPersonVisibility(bIsFirstPerson);
			UE_LOG(LogForgeBridge, Log, TEXT("Assigned fallback player skeletal mesh: %s"), *CandidatePath.ToString());
			return;
		}
	}
}

void AForgePlayerCharacter::Tick(float DeltaTime)
{
	Super::Tick(DeltaTime);

	if (IsLocallyControlled())
	{
		UpdateWowControls(DeltaTime);
	}

	// Smoothly interpolate Third-Person <-> First-Person zoom arm & socket offset.
	if (CameraBoom)
	{
		const float TargetLen = bIsFirstPerson ? 0.0f : DesiredArmLength;
		CameraBoom->TargetArmLength = FMath::FInterpTo(CameraBoom->TargetArmLength, TargetLen, DeltaTime, ZoomInterpSpeed);

		const FVector DesiredSocketOffset = bIsFirstPerson ? FirstPersonSocketOffset : ThirdPersonSocketOffset;
		CameraBoom->SocketOffset = FMath::VInterpTo(CameraBoom->SocketOffset, DesiredSocketOffset, DeltaTime, ZoomInterpSpeed);

		const FVector DesiredTargetOffset = bIsFirstPerson ? FirstPersonTargetOffset : ThirdPersonTargetOffset;
		CameraBoom->TargetOffset = FMath::VInterpTo(CameraBoom->TargetOffset, DesiredTargetOffset, DeltaTime, ZoomInterpSpeed);
	}

	// Throttled authoritative movement sync to the Rust MMO server.
	if (bAutoSyncMmoMovement && IsLocallyControlled())
	{
		TimeSinceLastMmoSync += DeltaTime;
		if (TimeSinceLastMmoSync >= MmoSyncIntervalSeconds)
		{
			TimeSinceLastMmoSync = 0.0f;
			SyncMovementToMmoServer(false);
		}
	}
}

void AForgePlayerCharacter::SetupPlayerInputComponent(UInputComponent* PlayerInputComponent)
{
	Super::SetupPlayerInputComponent(PlayerInputComponent);

	if (UEnhancedInputComponent* EnhancedInput = Cast<UEnhancedInputComponent>(PlayerInputComponent))
	{
		if (JumpAction)
		{
			EnhancedInput->BindAction(JumpAction, ETriggerEvent::Started, this, &AForgePlayerCharacter::HandleJumpPressed);
			EnhancedInput->BindAction(JumpAction, ETriggerEvent::Completed, this, &AForgePlayerCharacter::HandleJumpReleased);
		}

		if (MoveAction)
		{
			EnhancedInput->BindAction(MoveAction, ETriggerEvent::Triggered, this, &AForgePlayerCharacter::HandleMove);
		}

		if (LookAction)
		{
			EnhancedInput->BindAction(LookAction, ETriggerEvent::Triggered, this, &AForgePlayerCharacter::HandleLook);
		}

		if (ZoomAction)
		{
			EnhancedInput->BindAction(ZoomAction, ETriggerEvent::Triggered, this, &AForgePlayerCharacter::HandleZoom);
		}

		if (ToggleCameraAction)
		{
			EnhancedInput->BindAction(ToggleCameraAction, ETriggerEvent::Started, this, &AForgePlayerCharacter::ToggleFirstThirdPerson);
		}

		if (SprintAction)
		{
			EnhancedInput->BindAction(SprintAction, ETriggerEvent::Started, this, &AForgePlayerCharacter::StartSprinting);
			EnhancedInput->BindAction(SprintAction, ETriggerEvent::Completed, this, &AForgePlayerCharacter::StopSprinting);
			EnhancedInput->BindAction(SprintAction, ETriggerEvent::Canceled, this, &AForgePlayerCharacter::StopSprinting);
		}

		if (StrafeAction)
		{
			EnhancedInput->BindAction(StrafeAction, ETriggerEvent::Triggered, this, &AForgePlayerCharacter::HandleStrafe);
		}

		if (AutoRunAction)
		{
			EnhancedInput->BindAction(AutoRunAction, ETriggerEvent::Started, this, &AForgePlayerCharacter::ToggleAutoRun);
		}
	}

	// Zero-config WoW default fallback bindings so Spacebar Jump, WASD/Arrows, Q/E Strafe,
	// NumLock/MiddleMouse AutoRun, Scroll Zoom, V Camera Toggle, and LeftShift Sprint
	// work immediately on pressing Play without requiring Enhanced Input DataAssets.
	if (PlayerInputComponent)
	{
		if (!JumpAction)
		{
			PlayerInputComponent->BindAction(TEXT("Jump"), IE_Pressed, this, &AForgePlayerCharacter::HandleJumpPressed);
			PlayerInputComponent->BindAction(TEXT("Jump"), IE_Released, this, &AForgePlayerCharacter::HandleJumpReleased);
		}

		if (!ToggleCameraAction)
		{
			PlayerInputComponent->BindAction(TEXT("ToggleCameraView"), IE_Pressed, this, &AForgePlayerCharacter::ToggleFirstThirdPerson);
			PlayerInputComponent->BindAction(TEXT("ToggleCameraPerspective"), IE_Pressed, this, &AForgePlayerCharacter::ToggleFirstThirdPerson);
		}

		if (!SprintAction)
		{
			PlayerInputComponent->BindAction(TEXT("Sprint"), IE_Pressed, this, &AForgePlayerCharacter::StartSprinting);
			PlayerInputComponent->BindAction(TEXT("Sprint"), IE_Released, this, &AForgePlayerCharacter::StopSprinting);
		}

		if (!AutoRunAction)
		{
			PlayerInputComponent->BindAction(TEXT("AutoRun"), IE_Pressed, this, &AForgePlayerCharacter::ToggleAutoRun);
		}

		if (!StrafeAction)
		{
			PlayerInputComponent->BindAction(TEXT("StrafeLeft"), IE_Pressed, this, &AForgePlayerCharacter::HandleStrafeLeftPressed);
			PlayerInputComponent->BindAction(TEXT("StrafeLeft"), IE_Released, this, &AForgePlayerCharacter::HandleStrafeLeftReleased);
			PlayerInputComponent->BindAction(TEXT("StrafeRight"), IE_Pressed, this, &AForgePlayerCharacter::HandleStrafeRightPressed);
			PlayerInputComponent->BindAction(TEXT("StrafeRight"), IE_Released, this, &AForgePlayerCharacter::HandleStrafeRightReleased);
		}

		if (!MoveAction)
		{
			PlayerInputComponent->BindAxis(TEXT("MoveForward"), this, &AForgePlayerCharacter::LegacyMoveForward);
			PlayerInputComponent->BindAxis(TEXT("MoveRight"), this, &AForgePlayerCharacter::LegacyMoveRight);
		}

		if (!ZoomAction)
		{
			PlayerInputComponent->BindAxis(TEXT("CameraZoom"), this, &AForgePlayerCharacter::LegacyCameraZoom);
		}
	}
}

void AForgePlayerCharacter::HandleMove(const FInputActionValue& Value)
{
	const FVector2D MovementVector = Value.Get<FVector2D>();
	EnhancedForwardAxis = static_cast<float>(MovementVector.Y);
	EnhancedTurnOrStrafeAxis = static_cast<float>(MovementVector.X);
}

void AForgePlayerCharacter::HandleLook(const FInputActionValue& Value)
{
	const FVector2D LookAxisVector = Value.Get<FVector2D>();
	EnhancedLookDeltaX += static_cast<float>(LookAxisVector.X);
	EnhancedLookDeltaY += static_cast<float>(LookAxisVector.Y);
	bHasEnhancedLookThisFrame = true;
}

void AForgePlayerCharacter::HandleZoom(const FInputActionValue& Value)
{
	AdjustCameraZoom(Value.Get<float>());
}

void AForgePlayerCharacter::HandleStrafe(const FInputActionValue& Value)
{
	EnhancedStrafeAxis = FMath::Clamp(Value.Get<float>(), -1.0f, 1.0f);
}

void AForgePlayerCharacter::HandleJumpPressed()
{
	if (bHudModalBlocking)
	{
		return;
	}

	const bool bCouldJump = CanJump();
	Jump();

	if (bCouldJump && bAutoSyncMmoMovement && IsLocallyControlled())
	{
		if (UForgeMmoSubsystem* Mmo = GetMmoSubsystem())
		{
			if (Mmo->IsConnected() && Mmo->HasJoined())
			{
				const FVector JumpLoc = GetActorLocation();
				const float JumpYaw = static_cast<float>(GetActorRotation().Yaw);
				Mmo->SendJumpFromUnreal(JumpLoc, JumpYaw);

				// Reset movement sync clock & anchor so same-frame Tick never sends a dt=0 SpeedHack MoveInput
				TimeSinceLastMmoSync = 0.0f;
				LastSyncedLocation = JumpLoc;
				LastSyncedYaw = JumpYaw;
				bHasSyncedMmoMovement = true;
			}
		}
	}
}

void AForgePlayerCharacter::HandleJumpReleased()
{
	StopJumping();
}

void AForgePlayerCharacter::HandleStrafeLeftPressed()
{
	bStrafeLeftHeld = true;
}

void AForgePlayerCharacter::HandleStrafeLeftReleased()
{
	bStrafeLeftHeld = false;
}

void AForgePlayerCharacter::HandleStrafeRightPressed()
{
	bStrafeRightHeld = true;
}

void AForgePlayerCharacter::HandleStrafeRightReleased()
{
	bStrafeRightHeld = false;
}

void AForgePlayerCharacter::LegacyMoveForward(float Value)
{
	LegacyForwardAxis = Value;
}

void AForgePlayerCharacter::LegacyMoveRight(float Value)
{
	LegacyTurnOrStrafeAxis = Value;
}

void AForgePlayerCharacter::LegacyCameraZoom(float Value)
{
	if (!FMath::IsNearlyZero(Value))
	{
		AdjustCameraZoom(Value);
	}
}

void AForgePlayerCharacter::ApplyWowMouseLook(float DeltaX, float DeltaY)
{
	const float AbsDelta = FMath::Abs(DeltaX) + FMath::Abs(DeltaY);
	if (AbsDelta <= KINDA_SMALL_NUMBER)
	{
		return;
	}

	MouseDragAccumulatedDelta += AbsDelta;

	const float YawDelta = DeltaX * MouseSensitivity;
	const float PitchSign = bInvertMouseY ? -1.0f : 1.0f;
	const float PitchDelta = DeltaY * MouseSensitivity * PitchSign;

	CameraPitch = FMath::Clamp(CameraPitch + PitchDelta, MinCameraPitch, MaxCameraPitch);

	if (bRightMouseHeld)
	{
		// RMB (alone or with LMB): turn BOTH camera and character facing smoothly.
		const float NewCameraWorldYaw = FMath::UnwindDegrees(
			static_cast<float>(GetActorRotation().Yaw) + OrbitYawOffset + YawDelta);
		OrbitYawOffset = 0.0f;
		SetActorRotation(FRotator(0.0f, NewCameraWorldYaw, 0.0f));
	}
	else if (bLeftMouseHeld)
	{
		// LMB ONLY: free-orbit 360 degrees around the character without rotating the character actor.
		OrbitYawOffset = FMath::UnwindDegrees(OrbitYawOffset + YawDelta);
	}
}

void AForgePlayerCharacter::SyncCameraAndControllerRotation()
{
	const float CameraWorldYaw = FMath::UnwindDegrees(
		static_cast<float>(GetActorRotation().Yaw) + OrbitYawOffset);
	const FRotator CameraWorldRot(CameraPitch, CameraWorldYaw, 0.0f);

	if (CameraBoom)
	{
		CameraBoom->SetWorldRotation(CameraWorldRot);
	}

	if (Controller)
	{
		Controller->SetControlRotation(CameraWorldRot);
	}
}

void AForgePlayerCharacter::SetHudModalBlocking(bool bBlocking)
{
	bHudModalBlocking = bBlocking;
	if (bHudModalBlocking)
	{
		bIsMouseCameraDragging = false;
		bLeftMouseHeld = false;
		bRightMouseHeld = false;
		bHasSavedCursorPosition = false;
		bAutoRunEnabled = false;
		MouseDragAccumulatedDelta = 0.0f;
		MouseHoldDuration = 0.0f;

		if (APlayerController* PC = Cast<APlayerController>(Controller))
		{
			PC->bShowMouseCursor = true;
		}
	}
}

void AForgePlayerCharacter::UpdateWowControls(float DeltaTime)
{
	APlayerController* PC = Cast<APlayerController>(Controller);
	if (!PC)
	{
		return;
	}

	// Clear single-frame drag-release latch from the previous tick.
	bWasDraggingWhenReleasedThisFrame = false;

	if (bHudModalBlocking)
	{
		bIsMouseCameraDragging = false;
		bLeftMouseHeld = false;
		bRightMouseHeld = false;
		bHasSavedCursorPosition = false;
		bSuppressMouseDragUntilRelease =
			PC->IsInputKeyDown(EKeys::LeftMouseButton) || PC->IsInputKeyDown(EKeys::RightMouseButton);
		if (!PC->bShowMouseCursor)
		{
			PC->bShowMouseCursor = true;
		}
		EnhancedLookDeltaX = 0.0f;
		EnhancedLookDeltaY = 0.0f;
		bHasEnhancedLookThisFrame = false;
		SyncCameraAndControllerRotation();
		return;
	}

	const bool bWasLeftMouseHeld = bLeftMouseHeld;
	const bool bWasRightMouseHeld = bRightMouseHeld;
	const bool bWasAnyMouseHeld = bWasLeftMouseHeld || bWasRightMouseHeld;
	const bool bWasDragging = bIsMouseCameraDragging;

	const bool bRawLeftDown = PC->IsInputKeyDown(EKeys::LeftMouseButton);
	const bool bRawRightDown = PC->IsInputKeyDown(EKeys::RightMouseButton);
	const bool bRawAnyDown = bRawLeftDown || bRawRightDown;

	if (!bRawAnyDown)
	{
		bSuppressMouseDragUntilRelease = false;
	}
	else if (!bWasAnyMouseHeld && bHudPointerHovering && bRawLeftDown && !bRawRightDown)
	{
		// Pointer pressed over an interactive HUD element (skill bar, NPC badge, button):
		// suppress camera drag and keep cursor visible so HUD click fires cleanly.
		bSuppressMouseDragUntilRelease = true;
	}

	bLeftMouseHeld = bRawLeftDown && !bSuppressMouseDragUntilRelease;
	bRightMouseHeld = bRawRightDown && !bSuppressMouseDragUntilRelease;
	const bool bAnyMouseHeld = bLeftMouseHeld || bRightMouseHeld;

	constexpr float MouseDragThreshold = 1.5f;
	constexpr float MouseDragHoldSeconds = 0.18f;

	if (bAnyMouseHeld)
	{
		if (!bWasAnyMouseHeld)
		{
			bHasSavedCursorPosition = PC->GetMousePosition(SavedCursorX, SavedCursorY);
			MouseDragAccumulatedDelta = 0.0f;
			MouseHoldDuration = 0.0f;
		}

		MouseHoldDuration += DeltaTime;

		// Hide MMO cursor cleanly while holding LMB or RMB to orbit/steer camera.
		if (PC->bShowMouseCursor)
		{
			PC->bShowMouseCursor = false;
		}

		float MouseDeltaX = 0.0f;
		float MouseDeltaY = 0.0f;
		if (bHasEnhancedLookThisFrame)
		{
			MouseDeltaX = EnhancedLookDeltaX;
			MouseDeltaY = EnhancedLookDeltaY;
		}
		else
		{
			PC->GetInputMouseDelta(MouseDeltaX, MouseDeltaY);
		}

		ApplyWowMouseLook(MouseDeltaX, MouseDeltaY);

		// When RMB is held (alone or with LMB), immediately align character facing to camera world yaw
		// and clear any leftover LMB OrbitYawOffset so steering feels 100% authentic WoW.
		if (bRightMouseHeld && (!bWasRightMouseHeld || !FMath::IsNearlyZero(OrbitYawOffset, KINDA_SMALL_NUMBER)))
		{
			const float CameraWorldYaw = FMath::UnwindDegrees(
				static_cast<float>(GetActorRotation().Yaw) + OrbitYawOffset);
			OrbitYawOffset = 0.0f;
			SetActorRotation(FRotator(0.0f, CameraWorldYaw, 0.0f));
		}

		// Mark active drag when RMB is steering/chording or LMB moved/held past click threshold.
		bIsMouseCameraDragging =
			bRightMouseHeld ||
			(MouseDragAccumulatedDelta >= MouseDragThreshold) ||
			(MouseHoldDuration >= MouseDragHoldSeconds);
	}
	else
	{
		if (bWasAnyMouseHeld)
		{
			// Restore cursor right where the drag started if the player actually orbited/steered.
			if (bHasSavedCursorPosition && bWasDragging)
			{
				PC->SetMouseLocation(FMath::RoundToInt(SavedCursorX), FMath::RoundToInt(SavedCursorY));
			}
			bHasSavedCursorPosition = false;

			// Keep drag flag true on this exact release frame so HUD click-on-release ignores drags.
			bWasDraggingWhenReleasedThisFrame = bWasDragging;
		}

		bIsMouseCameraDragging = false;
		MouseDragAccumulatedDelta = 0.0f;
		MouseHoldDuration = 0.0f;

		if (!PC->bShowMouseCursor)
		{
			PC->bShowMouseCursor = true;
		}
	}

	// ---- Classic WoW Keyboard & Two-Button Movement ----
	const float ForwardAxis = FMath::Clamp(LegacyForwardAxis + EnhancedForwardAxis, -1.0f, 1.0f);
	const float TurnOrStrafeAxis = FMath::Clamp(LegacyTurnOrStrafeAxis + EnhancedTurnOrStrafeAxis, -1.0f, 1.0f);

	const bool bManualForwardActive = !FMath::IsNearlyZero(ForwardAxis);
	const bool bJustPressedForwardOrBack = bManualForwardActive && !bWasManualForwardActive;
	const bool bBackpedalPressed =
		(ForwardAxis < -KINDA_SMALL_NUMBER) ||
		PC->WasInputKeyJustPressed(EKeys::S) ||
		PC->WasInputKeyJustPressed(EKeys::Down);

	// Classic WoW auto-run cancels automatically whenever W or S (or Up/Down) is pressed.
	if (bAutoRunEnabled && (bJustPressedForwardOrBack || bBackpedalPressed))
	{
		bAutoRunEnabled = false;
	}
	bWasManualForwardActive = bManualForwardActive;

	const bool bTwoButtonRun = bLeftMouseHeld && bRightMouseHeld;

	float FinalForwardInput = 0.0f;
	if (ForwardAxis > KINDA_SMALL_NUMBER)
	{
		FinalForwardInput = ForwardAxis;
	}
	else if (ForwardAxis < -KINDA_SMALL_NUMBER)
	{
		// Authentic WoW Backpedal: slower backward movement while keeping character facing forward.
		FinalForwardInput = ForwardAxis * BackpedalScale;
	}
	else if (bTwoButtonRun || bAutoRunEnabled)
	{
		FinalForwardInput = 1.0f;
	}

	// Dedicated Q/E strafe + contextual A/D (keyboard turn normally; strafe when RMB held).
	float StrafeInput = EnhancedStrafeAxis;
	if (bStrafeLeftHeld)
	{
		StrafeInput -= 1.0f;
	}
	if (bStrafeRightHeld)
	{
		StrafeInput += 1.0f;
	}

	if (!FMath::IsNearlyZero(TurnOrStrafeAxis))
	{
		if (bRightMouseHeld)
		{
			StrafeInput += TurnOrStrafeAxis;
		}
		else
		{
			const float YawDelta = TurnOrStrafeAxis * KeyboardTurnRateDegPerSec * DeltaTime;
			const float NewActorYaw = FMath::UnwindDegrees(static_cast<float>(GetActorRotation().Yaw) + YawDelta);
			SetActorRotation(FRotator(0.0f, NewActorYaw, 0.0f));

			// When holding LMB to inspect the character while turning with A/D, keep camera world yaw steady.
			if (bLeftMouseHeld)
			{
				OrbitYawOffset = FMath::UnwindDegrees(OrbitYawOffset - YawDelta);
			}
		}
	}

	StrafeInput = FMath::Clamp(StrafeInput, -1.0f, 1.0f);

	if (!FMath::IsNearlyZero(FinalForwardInput))
	{
		AddMovementInput(GetActorForwardVector(), FinalForwardInput);
	}
	if (!FMath::IsNearlyZero(StrafeInput))
	{
		AddMovementInput(GetActorRightVector(), StrafeInput * StrafeScale);
	}

	// Classic WoW smart camera follow-behind: smoothly ease OrbitYawOffset back to 0 when moving without LMB/RMB.
	const bool bIsMovingHorizontally = !FMath::IsNearlyZero(FinalForwardInput) || !FMath::IsNearlyZero(StrafeInput);
	if (bIsMovingHorizontally && !bLeftMouseHeld && !bRightMouseHeld && !FMath::IsNearlyZero(OrbitYawOffset, 0.05f))
	{
		OrbitYawOffset = FMath::FInterpTo(OrbitYawOffset, 0.0f, DeltaTime, CameraFollowBehindSpeed);
		if (FMath::Abs(OrbitYawOffset) < 0.05f)
		{
			OrbitYawOffset = 0.0f;
		}
	}

	// Sync CameraBoom world rotation and Controller ControlRotation cleanly (zero jitter in 3rd & 1st person).
	SyncCameraAndControllerRotation();

	// Reset per-frame Enhanced Input latches.
	EnhancedForwardAxis = 0.0f;
	EnhancedTurnOrStrafeAxis = 0.0f;
	EnhancedStrafeAxis = 0.0f;
	EnhancedLookDeltaX = 0.0f;
	EnhancedLookDeltaY = 0.0f;
	bHasEnhancedLookThisFrame = false;
}

void AForgePlayerCharacter::AdjustCameraZoom(float WheelDelta)
{
	if (FMath::IsNearlyZero(WheelDelta))
	{
		return;
	}

	// Positive scroll wheel zooms IN (reduces arm length); negative zooms OUT.
	if (bIsFirstPerson)
	{
		if (WheelDelta < 0.0f)
		{
			DesiredArmLength = FMath::Clamp(MinThirdPersonArmLength, MinThirdPersonArmLength, MaxThirdPersonArmLength);
			LastThirdPersonArmLength = DesiredArmLength;
			SetFirstPersonMode(false);
		}
		return;
	}

	const float NextLength = DesiredArmLength - (WheelDelta * ZoomStepSize);
	if (NextLength <= FirstPersonSnapThreshold)
	{
		SetFirstPersonMode(true);
	}
	else
	{
		DesiredArmLength = FMath::Clamp(NextLength, MinThirdPersonArmLength, MaxThirdPersonArmLength);
		LastThirdPersonArmLength = DesiredArmLength;
	}
}

void AForgePlayerCharacter::ToggleFirstThirdPerson()
{
	SetFirstPersonMode(!bIsFirstPerson);
}

void AForgePlayerCharacter::ToggleCameraPerspective()
{
	ToggleFirstThirdPerson();
}

void AForgePlayerCharacter::SetFirstPersonMode(bool bEnableFirstPerson)
{
	if (bIsFirstPerson == bEnableFirstPerson)
	{
		return;
	}

	bIsFirstPerson = bEnableFirstPerson;

	if (bIsFirstPerson)
	{
		if (DesiredArmLength >= MinThirdPersonArmLength)
		{
			LastThirdPersonArmLength = DesiredArmLength;
		}
		DesiredArmLength = 0.0f;

		if (CameraBoom)
		{
			CameraBoom->bDoCollisionTest = false;
			CameraBoom->bEnableCameraLag = false;
		}

		// Align camera straight ahead with character facing on entering 1st-person (unless holding LMB).
		if (!bLeftMouseHeld)
		{
			OrbitYawOffset = 0.0f;
		}

		bUseControllerRotationYaw = false;
		if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
		{
			MoveComp->bOrientRotationToMovement = false;
		}

		ApplyFirstPersonVisibility(true);
		SyncCameraAndControllerRotation();
	}
	else
	{
		DesiredArmLength = FMath::Clamp(LastThirdPersonArmLength, MinThirdPersonArmLength, MaxThirdPersonArmLength);

		if (CameraBoom)
		{
			CameraBoom->bDoCollisionTest = true;
			CameraBoom->bEnableCameraLag = true;
		}

		bUseControllerRotationYaw = false;
		if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
		{
			MoveComp->bOrientRotationToMovement = false;
		}

		ApplyFirstPersonVisibility(false);
		SyncCameraAndControllerRotation();
	}

	OnCameraPerspectiveChanged(bIsFirstPerson);
	OnPerspectiveChanged.Broadcast(bIsFirstPerson);
}

void AForgePlayerCharacter::RegisterMetaHumanMeshes(
	USkeletalMeshComponent* BodyMesh,
	USkeletalMeshComponent* FaceMesh,
	USkeletalMeshComponent* HairMesh)
{
	MetaHumanBodyMesh = BodyMesh;
	MetaHumanFaceMesh = FaceMesh;
	MetaHumanHairMesh = HairMesh;

	ApplyFirstPersonVisibility(bIsFirstPerson);
	OnMetaHumanRigBound();
}

void AForgePlayerCharacter::StartSprinting()
{
	bIsSprinting = true;
	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->MaxWalkSpeed = SprintSpeed;
	}
}

void AForgePlayerCharacter::StopSprinting()
{
	bIsSprinting = false;
	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->MaxWalkSpeed = WalkSpeed;
	}
}

void AForgePlayerCharacter::ToggleAutoRun()
{
	SetAutoRun(!bAutoRunEnabled);
}

void AForgePlayerCharacter::SetAutoRun(bool bEnableAutoRun)
{
	bAutoRunEnabled = bEnableAutoRun;
}

void AForgePlayerCharacter::ApplyFirstPersonVisibility(bool bHideHead)
{
	const bool bHideInFirstPerson = bHideHead && bHideHeadInFirstPerson;

	if (MetaHumanFaceMesh)
	{
		MetaHumanFaceMesh->SetOwnerNoSee(bHideInFirstPerson);
	}
	if (MetaHumanHairMesh)
	{
		MetaHumanHairMesh->SetOwnerNoSee(bHideInFirstPerson);
	}

	// If no dedicated MetaHuman face/hair components are bound, hide the single-piece base mesh
	// in First-Person so 3rd-person shows the full AAA hero and 1st-person is completely unobstructed.
	if (!MetaHumanFaceMesh && !MetaHumanHairMesh)
	{
		if (USkeletalMeshComponent* MeshComp = GetMesh())
		{
			MeshComp->SetOwnerNoSee(bHideInFirstPerson);
		}
	}
}

UForgeMmoSubsystem* AForgePlayerCharacter::GetMmoSubsystem() const
{
	if (const UGameInstance* GI = GetGameInstance())
	{
		return GI->GetSubsystem<UForgeMmoSubsystem>();
	}
	return nullptr;
}

bool AForgePlayerCharacter::SyncMovementToMmoServer(bool bForceSend)
{
	UForgeMmoSubsystem* Mmo = GetMmoSubsystem();
	if (!Mmo || !Mmo->IsConnected() || !Mmo->HasJoined())
	{
		return false;
	}

	const FVector CurrentLoc = GetActorLocation();
	const float CurrentYaw = static_cast<float>(GetActorRotation().Yaw);

	const bool bMoved = FVector::DistSquared(CurrentLoc, LastSyncedLocation) > 4.0;
	const bool bTurned = FMath::Abs(FMath::FindDeltaAngleDegrees(CurrentYaw, LastSyncedYaw)) > 1.0f;

	if (!bForceSend && bHasSyncedMmoMovement && !bMoved && !bTurned)
	{
		return false;
	}

	LastSyncedLocation = CurrentLoc;
	LastSyncedYaw = CurrentYaw;
	bHasSyncedMmoMovement = true;
	return Mmo->SendMoveInputFromUnrealWithSprint(CurrentLoc, CurrentYaw, IsSprinting());
}
