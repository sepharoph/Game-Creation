// Copyright Veldris Open Forge. MIT License.

#include "ForgeBridgeModule.h"
#include "ForgeLoreLibrary.h"

DEFINE_LOG_CATEGORY(LogForgeBridge);

void FForgeBridgeModule::StartupModule()
{
	UE_LOG(LogForgeBridge, Log, TEXT("ForgeBridge module started (MIT Open-Source UE5.5 <-> Rust MMO Bridge)."));
}

void FForgeBridgeModule::ShutdownModule()
{
	UForgeLoreLibrary::ClearCache();
	UE_LOG(LogForgeBridge, Log, TEXT("ForgeBridge module shut down."));
}

IMPLEMENT_MODULE(FForgeBridgeModule, ForgeBridge)
