// Copyright Veldris Open Forge. MIT License.

#pragma once

#include "CoreMinimal.h"
#include "Modules/ModuleManager.h"

DECLARE_LOG_CATEGORY_EXTERN(LogForgeBridge, Log, All);

/**
 * Runtime module for ForgeBridge: connects Unreal Engine 5.5 clients to the
 * authoritative Rust Multi-Zone MMO Server (NDJSON over TCP) and plain-text
 * AI-Agent-authored game data.
 */
class FORGEBRIDGE_API FForgeBridgeModule : public IModuleInterface
{
public:
	virtual void StartupModule() override;
	virtual void ShutdownModule() override;
};
