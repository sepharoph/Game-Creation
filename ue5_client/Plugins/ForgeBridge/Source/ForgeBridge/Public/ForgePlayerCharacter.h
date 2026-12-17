// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "GameFramework/Character.h"
#include "InputActionValue.h"
#include "ForgePlayerCharacter.generated.h"

class APlayerController;
class UCameraComponent;
class UForgeMmoSubsystem;
class UInputAction;
class UInputMappingContext;
class USkeletalMeshComponent;
class USpringArmComponent;

DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeCameraPerspectiveChanged, bool, bIsFirstPerson);

/**
 * Native UE 5.9 player character for Fate of the Future (World of Veldris).
 * Implements authentic World of Warcraft default MMO controls out of the box:
 *  - Visible MMO mouse cursor with dual-button capture (LMB 360 free-orbit,
 *    RMB camera + character steering, LMB+RMB two-button run forward)
 *  - Classic WoW keyboard movement: W/Up forward, S/Down backpedal (55%),
 *    A/D keyboard turn (switches to strafe when RMB held), Q/E dedicated strafe
 *  - NumLock / MiddleMouseButton auto-run toggle (cancelled by W/S), LeftShift sprint,
 *    and Spacebar jump synced over CompactBinary (`SendJumpFromUnreal`)
 *  - Smooth scroll-wheel 3rd-person <-> 1st-person zoom + instant `V` perspective toggle
 *  - Optional runtime Paragon Kallari / MetaHuman mesh lookup and `UForgeMmoSubsystem` sync
 */
UCLASS(Blueprintable)
class FORGEBRIDGE_API AForgePlayerCharacter : public ACharacter
{
	GENERATED_BODY()

public:
	AForgePlayerCharacter();

	//~ Begin AActor Interface
	virtual void BeginPlay() override;
	virtual void Tick(float DeltaTime) override;
	//~ End AActor Interface

	//~ Begin APawn Interface
	virtual void NotifyControllerChanged() override;
	virtual void SetupPlayerInputComponent(class UInputComponent* PlayerInputComponent) override;
	//~ End APawn Interface

	/** Smoothly zoom the camera arm in or out; scrolling past the threshold seamlessly enters/exits First-Person. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Camera")
	void AdjustCameraZoom(float WheelDelta);

	/** Instantly switch between First-Person and the last used Third-Person distance. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Camera")
	void ToggleFirstThirdPerson();

	/** Instantly switch between First-Person and Third-Person perspective (Blueprint/HUD alias). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Camera")
	void ToggleCameraPerspective();

	/** Explicitly set First-Person or Third-Person camera perspective. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Camera")
	void SetFirstPersonMode(bool bEnableFirstPerson);

	/** True if currently in First-Person camera perspective. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Camera")
	bool IsFirstPerson() const { return bIsFirstPerson; }

	/** True if currently in First-Person camera perspective (HUD/Blueprint alias). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Camera")
	bool IsInFirstPerson() const { return bIsFirstPerson; }

	/** True while the player is dragging or steering the WoW camera with LMB/RMB (prevents accidental HUD clicks). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Camera")
	bool IsMouseCameraDragging() const { return bIsMouseCameraDragging || bWasDraggingWhenReleasedThisFrame; }

	/** Called by HUD when the mouse pointer hovers interactive UI so LMB clicks never hijack into camera drag. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Input")
	void SetHudPointerHovering(bool bHovering) { bHudPointerHovering = bHovering; }

	/** Called by HUD while a modal overlay (Dialogue, Lore Reader, Keybinds, Leveling Paths) blocks world controls. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Input")
	void SetHudModalBlocking(bool bBlocking);

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Input")
	bool IsHudPointerHovering() const { return bHudPointerHovering; }

	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Input")
	bool IsHudModalBlocking() const { return bHudModalBlocking; }

	/** Begin sprinting by raising `MaxWalkSpeed` to `SprintSpeed`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void StartSprinting();

	/** Stop sprinting and restore `MaxWalkSpeed` to `WalkSpeed`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void StopSprinting();

	/** True while the character is actively sprinting. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Movement")
	bool IsSprinting() const { return bIsSprinting; }

	/** Toggle classic WoW auto-run on or off (bound to NumLock and Middle Mouse Button). */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void ToggleAutoRun();

	/** Explicitly enable or disable WoW auto-run. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void SetAutoRun(bool bEnableAutoRun);

	/** True while classic WoW auto-run is active. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Movement")
	bool IsAutoRunning() const { return bAutoRunEnabled; }

	/**
	 * Register optional MetaHuman skeletal mesh components from Blueprint so the
	 * head/face/hair meshes cleanly hide in First-Person (`SetOwnerNoSee(true)`).
	 */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MetaHuman")
	void RegisterMetaHumanMeshes(
		USkeletalMeshComponent* BodyMesh,
		USkeletalMeshComponent* FaceMesh,
		USkeletalMeshComponent* HairMesh);

	/** Retrieve the active GameInstance `UForgeMmoSubsystem`. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|MMO")
	UForgeMmoSubsystem* GetMmoSubsystem() const;

	/** Immediately push this character's Unreal location & yaw to the Rust MMO server. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|MMO")
	bool SyncMovementToMmoServer(bool bForceSend = false);

	/** Blueprint hook invoked whenever First-Person <-> Third-Person perspective switches. */
	UFUNCTION(BlueprintImplementableEvent, Category = "ForgeBridge|Camera")
	void OnCameraPerspectiveChanged(bool bNewFirstPerson);

	/** Blueprint hook invoked after `RegisterMetaHumanMeshes` completes. */
	UFUNCTION(BlueprintImplementableEvent, Category = "ForgeBridge|MetaHuman")
	void OnMetaHumanRigBound();

	UPROPERTY(BlueprintAssignable, Category = "ForgeBridge|Camera")
	FOnForgeCameraPerspectiveChanged OnPerspectiveChanged;

	FORCEINLINE USpringArmComponent* GetCameraBoom() const { return CameraBoom; }
	FORCEINLINE UCameraComponent* GetFollowCamera() const { return FollowCamera; }

protected:
	void HandleMove(const FInputActionValue& Value);
	void HandleLook(const FInputActionValue& Value);
	void HandleZoom(const FInputActionValue& Value);
	void HandleStrafe(const FInputActionValue& Value);

	void HandleJumpPressed();
	void HandleJumpReleased();
	void HandleStrafeLeftPressed();
	void HandleStrafeLeftReleased();
	void HandleStrafeRightPressed();
	void HandleStrafeRightReleased();

	void LegacyMoveForward(float Value);
	void LegacyMoveRight(float Value);
	void LegacyCameraZoom(float Value);

	void AddDefaultInputMappingContext();
	void ConfigureLocalPlayerInputMode();
	void TryAssignFallbackSkeletalMesh();
	void UpdateWowControls(float DeltaTime);
	void ApplyWowMouseLook(float DeltaX, float DeltaY);
	void SyncCameraAndControllerRotation();
	void ApplyFirstPersonVisibility(bool bHideHead);

	UPROPERTY(VisibleAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Camera", meta = (AllowPrivateAccess = "true"))
	TObjectPtr<USpringArmComponent> CameraBoom;

	UPROPERTY(VisibleAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Camera", meta = (AllowPrivateAccess = "true"))
	TObjectPtr<UCameraComponent> FollowCamera;

	// ---- Enhanced Input Assets ----

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputMappingContext> DefaultMappingContext;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> MoveAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> LookAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> JumpAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> ZoomAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> ToggleCameraAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> SprintAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> StrafeAction;

	UPROPERTY(EditAnywhere, BlueprintReadOnly, Category = "ForgeBridge|Input")
	TObjectPtr<UInputAction> AutoRunAction;

	// ---- WoW Movement Tuning ----

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "50.0"))
	float WalkSpeed = 560.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "100.0"))
	float SprintSpeed = 840.0f;

	/** Classic WoW backpedal movement scale when pressing S/Down (keeps character facing forward). */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "0.1", ClampMax = "1.0"))
	float BackpedalScale = 0.55f;

	/** Classic WoW strafe speed multiplier for Q/E and RMB + A/D strafing. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "0.1", ClampMax = "1.0"))
	float StrafeScale = 0.90f;

	/** Degrees per second for classic WoW A/D keyboard turning when RMB is not held. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "30.0", ClampMax = "360.0"))
	float KeyboardTurnRateDegPerSec = 165.0f;

	// ---- WoW Camera Tuning ----

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera", meta = (ClampMin = "0.1", ClampMax = "10.0"))
	float MouseSensitivity = 2.2f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	bool bInvertMouseY = false;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera", meta = (ClampMin = "-89.0", ClampMax = "0.0"))
	float MinCameraPitch = -80.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera", meta = (ClampMin = "0.0", ClampMax = "89.0"))
	float MaxCameraPitch = 75.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float DefaultCameraPitch = -16.0f;

	/** Interp speed for classic WoW smart follow-behind when moving after an LMB free-orbit. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera", meta = (ClampMin = "0.0"))
	float CameraFollowBehindSpeed = 5.5f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float DefaultThirdPersonArmLength = 420.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float MinThirdPersonArmLength = 120.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float MaxThirdPersonArmLength = 650.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float FirstPersonSnapThreshold = 90.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float ZoomStepSize = 55.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float ZoomInterpSpeed = 12.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector ThirdPersonSocketOffset = FVector(0.0f, 0.0f, 0.0f);

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector FirstPersonSocketOffset = FVector(12.0f, 0.0f, 0.0f);

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector ThirdPersonTargetOffset = FVector(0.0f, 0.0f, 55.0f);

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector FirstPersonTargetOffset = FVector(0.0f, 0.0f, 64.0f);

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	bool bHideHeadInFirstPerson = true;

	// ---- MetaHuman Mesh References ----

	UPROPERTY(BlueprintReadOnly, Category = "ForgeBridge|MetaHuman")
	TObjectPtr<USkeletalMeshComponent> MetaHumanBodyMesh;

	UPROPERTY(BlueprintReadOnly, Category = "ForgeBridge|MetaHuman")
	TObjectPtr<USkeletalMeshComponent> MetaHumanFaceMesh;

	UPROPERTY(BlueprintReadOnly, Category = "ForgeBridge|MetaHuman")
	TObjectPtr<USkeletalMeshComponent> MetaHumanHairMesh;

	// ---- Rust MMO Replication Sync ----

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO")
	bool bAutoSyncMmoMovement = true;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|MMO", meta = (ClampMin = "0.02", ClampMax = "1.0"))
	float MmoSyncIntervalSeconds = 0.05f;

private:
	// Camera state
	bool bIsFirstPerson = false;
	bool bIsSprinting = false;
	bool bAutoRunEnabled = false;
	float DesiredArmLength = 420.0f;
	float LastThirdPersonArmLength = 420.0f;
	float OrbitYawOffset = 0.0f;
	float CameraPitch = -16.0f;

	// WoW dual-mouse capture & drag state
	bool bHudPointerHovering = false;
	bool bHudModalBlocking = false;
	bool bSuppressMouseDragUntilRelease = false;
	bool bLeftMouseHeld = false;
	bool bRightMouseHeld = false;
	bool bIsMouseCameraDragging = false;
	bool bWasDraggingWhenReleasedThisFrame = false;
	bool bHasSavedCursorPosition = false;
	float SavedCursorX = 0.0f;
	float SavedCursorY = 0.0f;
	float MouseDragAccumulatedDelta = 0.0f;
	float MouseHoldDuration = 0.0f;
	bool bHasEnhancedLookThisFrame = false;
	float EnhancedLookDeltaX = 0.0f;
	float EnhancedLookDeltaY = 0.0f;

	// Movement input accumulators
	float LegacyForwardAxis = 0.0f;
	float LegacyTurnOrStrafeAxis = 0.0f;
	float EnhancedForwardAxis = 0.0f;
	float EnhancedTurnOrStrafeAxis = 0.0f;
	float EnhancedStrafeAxis = 0.0f;
	bool bStrafeLeftHeld = false;
	bool bStrafeRightHeld = false;
	bool bWasManualForwardActive = false;

	// MMO sync state
	bool bHasSyncedMmoMovement = false;
	float TimeSinceLastMmoSync = 0.0f;
	FVector LastSyncedLocation = FVector::ZeroVector;
	float LastSyncedYaw = 0.0f;
};
