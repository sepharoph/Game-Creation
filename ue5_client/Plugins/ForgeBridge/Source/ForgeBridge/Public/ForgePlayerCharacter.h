// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "GameFramework/Character.h"
#include "InputActionValue.h"
#include "ForgePlayerCharacter.generated.h"

class UCameraComponent;
class UForgeMmoSubsystem;
class UInputAction;
class UInputMappingContext;
class USkeletalMeshComponent;
class USpringArmComponent;

DECLARE_DYNAMIC_MULTICAST_DELEGATE_OneParam(FOnForgeCameraPerspectiveChanged, bool, bIsFirstPerson);

/**
 * Native UE 5.9 player character for Fate of the Future (Veldris).
 * Features:
 *  - Native Spacebar Jump (`Jump()` / `StopJumping()`) and LeftShift Sprint
 *  - Smooth scroll-wheel Third-Person <-> First-Person camera zoom + instant `V` toggle
 *  - WASD / Arrow movement & mouse-look via Enhanced Input with zero-config legacy fallback
 *  - Optional runtime MetaHuman / Character mesh lookup and `UForgeMmoSubsystem` sync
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

	/** Explicitly set First-Person or Third-Person camera perspective. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Camera")
	void SetFirstPersonMode(bool bEnableFirstPerson);

	/** True if currently in First-Person camera perspective. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Camera")
	bool IsFirstPerson() const { return bIsFirstPerson; }

	/** True if currently in First-Person camera perspective (HUD/Blueprint alias). */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Camera")
	bool IsInFirstPerson() const { return bIsFirstPerson; }

	/** Begin sprinting by raising `MaxWalkSpeed` to `SprintSpeed`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void StartSprinting();

	/** Stop sprinting and restore `MaxWalkSpeed` to `WalkSpeed`. */
	UFUNCTION(BlueprintCallable, Category = "ForgeBridge|Movement")
	void StopSprinting();

	/** True while the character is actively sprinting. */
	UFUNCTION(BlueprintPure, Category = "ForgeBridge|Movement")
	bool IsSprinting() const { return bIsSprinting; }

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

	void LegacyMoveForward(float Value);
	void LegacyMoveRight(float Value);
	void LegacyCameraZoom(float Value);

	void AddDefaultInputMappingContext();
	void ConfigureLocalPlayerInputMode();
	void TryAssignFallbackSkeletalMesh();
	void ApplyMovementInput(float ForwardAxis, float RightAxis);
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

	// ---- Movement Tuning ----

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "50.0"))
	float WalkSpeed = 520.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Movement", meta = (ClampMin = "100.0"))
	float SprintSpeed = 820.0f;

	// ---- Camera Tuning ----

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float DefaultThirdPersonArmLength = 420.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float MinThirdPersonArmLength = 140.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float MaxThirdPersonArmLength = 900.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float FirstPersonSnapThreshold = 90.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float ZoomStepSize = 55.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	float ZoomInterpSpeed = 12.0f;

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector ThirdPersonSocketOffset = FVector(0.0f, 0.0f, 55.0f);

	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "ForgeBridge|Camera")
	FVector FirstPersonSocketOffset = FVector(12.0f, 0.0f, 64.0f);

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
	bool bIsFirstPerson = false;
	bool bIsSprinting = false;
	float DesiredArmLength = 420.0f;
	float LastThirdPersonArmLength = 420.0f;

	bool bHasSyncedMmoMovement = false;
	float TimeSinceLastMmoSync = 0.0f;
	FVector LastSyncedLocation = FVector::ZeroVector;
	float LastSyncedYaw = 0.0f;
};
