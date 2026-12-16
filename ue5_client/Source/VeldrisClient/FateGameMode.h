// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "GameFramework/GameModeBase.h"
#include "FateGameMode.generated.h"

/**
 * Default playable GameMode for Fate of the Future (World of Veldris).
 * Applies saved / auto-tuned graphics & frame-rate preferences on startup,
 * spawns AForgePlayerCharacter with AFateHud, and initiates a non-blocking
 * TCP connection to the local Rust authoritative MMO server on BeginPlay.
 */
UCLASS(Blueprintable)
class VELDRISCLIENT_API AFateGameMode : public AGameModeBase
{
	GENERATED_BODY()

public:
	AFateGameMode();

	//~ Begin AActor Interface
	virtual void BeginPlay() override;
	//~ End AActor Interface

protected:
	/** Automatically connect to the Rust MMO server when gameplay starts. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|MMO")
	bool bAutoConnectToMmoServer = true;

	/** Default Rust MMO gateway host address. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|MMO")
	FString DefaultMmoHost = TEXT("127.0.0.1");

	/** Default Rust MMO gateway TCP port. */
	UPROPERTY(EditAnywhere, BlueprintReadWrite, Category = "Fate|MMO", meta = (ClampMin = "1", ClampMax = "65535"))
	int32 DefaultMmoPort = 8000;
};
