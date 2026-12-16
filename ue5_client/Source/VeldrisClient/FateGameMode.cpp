// Copyright Veldris Open Forge. MIT License.

#include "FateGameMode.h"
#include "FateHud.h"

#include "Engine/GameInstance.h"
#include "ForgeMmoSubsystem.h"
#include "ForgePlayerCharacter.h"

AFateGameMode::AFateGameMode()
{
	DefaultPawnClass = AForgePlayerCharacter::StaticClass();
	HUDClass = AFateHud::StaticClass();
}

void AFateGameMode::BeginPlay()
{
	Super::BeginPlay();

	if (!bAutoConnectToMmoServer)
	{
		return;
	}

	UGameInstance* GameInst = GetGameInstance();
	if (!GameInst)
	{
		UE_LOG(LogTemp, Warning, TEXT("AFateGameMode: GameInstance unavailable; skipping MMO server connection."));
		return;
	}

	UForgeMmoSubsystem* MmoSubsystem = GameInst->GetSubsystem<UForgeMmoSubsystem>();
	if (!MmoSubsystem)
	{
		UE_LOG(LogTemp, Warning, TEXT("AFateGameMode: UForgeMmoSubsystem unavailable; running in local sandbox mode."));
		return;
	}

	if (!MmoSubsystem->IsConnected())
	{
		UE_LOG(LogTemp, Log, TEXT("AFateGameMode: Attempting connection to Rust MMO server at %s:%d..."), *DefaultMmoHost, DefaultMmoPort);
		const bool bInitiated = MmoSubsystem->ConnectToServer(DefaultMmoHost, DefaultMmoPort);
		if (bInitiated)
		{
			UE_LOG(LogTemp, Log, TEXT("AFateGameMode: MMO TCP connection initiated to %s:%d."), *DefaultMmoHost, DefaultMmoPort);
		}
		else
		{
			UE_LOG(LogTemp, Warning, TEXT("AFateGameMode: Could not reach MMO server at %s:%d; continuing in Local Sandbox mode."), *DefaultMmoHost, DefaultMmoPort);
		}
	}
	else
	{
		UE_LOG(LogTemp, Log, TEXT("AFateGameMode: UForgeMmoSubsystem already connected to Rust MMO server."));
	}
}
