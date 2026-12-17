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

	// Third-person default: character rotates toward movement direction, camera orbits freely.
	bUseControllerRotationPitch = false;
	bUseControllerRotationYaw = false;
	bUseControllerRotationRoll = false;

	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->bOrientRotationToMovement = true;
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
	CameraBoom->TargetArmLength = DefaultThirdPersonArmLength;
	CameraBoom->SocketOffset = ThirdPersonSocketOffset;
	CameraBoom->bUsePawnControlRotation = true;
	CameraBoom->bEnableCameraLag = true;
	CameraBoom->CameraLagSpeed = 12.0f;

	FollowCamera = CreateDefaultSubobject<UCameraComponent>(TEXT("FollowCamera"));
	FollowCamera->SetupAttachment(CameraBoom, USpringArmComponent::SocketName);
	FollowCamera->bUsePawnControlRotation = false;

	DesiredArmLength = DefaultThirdPersonArmLength;
	LastThirdPersonArmLength = DefaultThirdPersonArmLength;
}

void AForgePlayerCharacter::BeginPlay()
{
	Super::BeginPlay();

	DesiredArmLength = DefaultThirdPersonArmLength;
	LastThirdPersonArmLength = DefaultThirdPersonArmLength;

	if (CameraBoom)
	{
		CameraBoom->TargetArmLength = DesiredArmLength;
		CameraBoom->SocketOffset = ThirdPersonSocketOffset;
		CameraBoom->bUsePawnControlRotation = true;
	}

	if (FollowCamera)
	{
		FollowCamera->bUsePawnControlRotation = false;
	}

	if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
	{
		MoveComp->MaxWalkSpeed = bIsSprinting ? SprintSpeed : WalkSpeed;
	}

	TryAssignFallbackSkeletalMesh();
	AddDefaultInputMappingContext();
	ConfigureLocalPlayerInputMode();
}

void AForgePlayerCharacter::NotifyControllerChanged()
{
	Super::NotifyControllerChanged();
	AddDefaultInputMappingContext();
	ConfigureLocalPlayerInputMode();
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
		PC->SetShowMouseCursor(false);

		FInputModeGameOnly GameOnlyMode;
		GameOnlyMode.SetConsumeCaptureMouseDown(false);
		PC->SetInputMode(GameOnlyMode);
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
			MeshComp->SetSkeletalMeshAsset(LoadedMesh);
			MeshComp->SetRelativeLocation(FVector(0.0f, 0.0f, -88.0f));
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

	// Smoothly interpolate Third-Person <-> First-Person zoom arm & socket offset.
	if (CameraBoom)
	{
		const float TargetLen = bIsFirstPerson ? 0.0f : DesiredArmLength;
		CameraBoom->TargetArmLength = FMath::FInterpTo(CameraBoom->TargetArmLength, TargetLen, DeltaTime, ZoomInterpSpeed);

		const FVector TargetOffset = bIsFirstPerson ? FirstPersonSocketOffset : ThirdPersonSocketOffset;
		CameraBoom->SocketOffset = FMath::VInterpTo(CameraBoom->SocketOffset, TargetOffset, DeltaTime, ZoomInterpSpeed);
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
			EnhancedInput->BindAction(JumpAction, ETriggerEvent::Started, this, &ACharacter::Jump);
			EnhancedInput->BindAction(JumpAction, ETriggerEvent::Completed, this, &ACharacter::StopJumping);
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
	}

	// Zero-config fallback bindings so Spacebar Jump, WASD/Arrows, Mouse Look, Scroll Zoom,
	// V Camera Toggle, and LeftShift Sprint work immediately before Enhanced Input DataAssets exist.
	if (PlayerInputComponent)
	{
		if (!JumpAction)
		{
			PlayerInputComponent->BindAction(TEXT("Jump"), IE_Pressed, this, &ACharacter::Jump);
			PlayerInputComponent->BindAction(TEXT("Jump"), IE_Released, this, &ACharacter::StopJumping);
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

		if (!MoveAction)
		{
			PlayerInputComponent->BindAxis(TEXT("MoveForward"), this, &AForgePlayerCharacter::LegacyMoveForward);
			PlayerInputComponent->BindAxis(TEXT("MoveRight"), this, &AForgePlayerCharacter::LegacyMoveRight);
		}

		if (!LookAction)
		{
			PlayerInputComponent->BindAxis(TEXT("Turn"), this, &APawn::AddControllerYawInput);
			PlayerInputComponent->BindAxis(TEXT("LookUp"), this, &APawn::AddControllerPitchInput);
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
	ApplyMovementInput(MovementVector.Y, MovementVector.X);
}

void AForgePlayerCharacter::HandleLook(const FInputActionValue& Value)
{
	const FVector2D LookAxisVector = Value.Get<FVector2D>();
	if (Controller != nullptr)
	{
		AddControllerYawInput(LookAxisVector.X);
		AddControllerPitchInput(LookAxisVector.Y);
	}
}

void AForgePlayerCharacter::HandleZoom(const FInputActionValue& Value)
{
	AdjustCameraZoom(Value.Get<float>());
}

void AForgePlayerCharacter::LegacyMoveForward(float Value)
{
	if (!FMath::IsNearlyZero(Value))
	{
		ApplyMovementInput(Value, 0.0f);
	}
}

void AForgePlayerCharacter::LegacyMoveRight(float Value)
{
	if (!FMath::IsNearlyZero(Value))
	{
		ApplyMovementInput(0.0f, Value);
	}
}

void AForgePlayerCharacter::LegacyCameraZoom(float Value)
{
	if (!FMath::IsNearlyZero(Value))
	{
		AdjustCameraZoom(Value);
	}
}

void AForgePlayerCharacter::ApplyMovementInput(float ForwardAxis, float RightAxis)
{
	if (Controller == nullptr)
	{
		return;
	}

	const FRotator ControlRot = Controller->GetControlRotation();
	const FRotator YawRot(0.0f, ControlRot.Yaw, 0.0f);

	const FVector ForwardDir = FRotationMatrix(YawRot).GetUnitAxis(EAxis::X);
	const FVector RightDir = FRotationMatrix(YawRot).GetUnitAxis(EAxis::Y);

	if (!FMath::IsNearlyZero(ForwardAxis))
	{
		AddMovementInput(ForwardDir, ForwardAxis);
	}
	if (!FMath::IsNearlyZero(RightAxis))
	{
		AddMovementInput(RightDir, RightAxis);
	}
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

		bUseControllerRotationYaw = true;
		if (UCharacterMovementComponent* MoveComp = GetCharacterMovement())
		{
			MoveComp->bOrientRotationToMovement = false;
		}

		ApplyFirstPersonVisibility(true);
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
			MoveComp->bOrientRotationToMovement = true;
		}

		ApplyFirstPersonVisibility(false);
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
	const float CurrentYaw = GetActorRotation().Yaw;

	const bool bMoved = FVector::DistSquared(CurrentLoc, LastSyncedLocation) > 4.0;
	const bool bTurned = FMath::Abs(FMath::FindDeltaAngleDegrees(CurrentYaw, LastSyncedYaw)) > 1.0f;

	if (!bForceSend && bHasSyncedMmoMovement && !bMoved && !bTurned)
	{
		return false;
	}

	LastSyncedLocation = CurrentLoc;
	LastSyncedYaw = CurrentYaw;
	bHasSyncedMmoMovement = true;
	return Mmo->SendMoveInputFromUnreal(CurrentLoc, CurrentYaw);
}
