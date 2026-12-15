// Copyright Veldris Open Forge. MIT License.

#include "ForgeMmoSubsystem.h"
#include "ForgeBridgeModule.h"

#include "Containers/StringConv.h"
#include "Dom/JsonObject.h"
#include "Dom/JsonValue.h"
#include "Engine/World.h"
#include "IPAddress.h"
#include "Interfaces/IPv4/IPv4Address.h"
#include "Policies/CondensedJsonPrintPolicy.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "Serialization/JsonWriter.h"
#include "SocketSubsystem.h"
#include "SocketTypes.h"
#include "Sockets.h"
#include "Stats/Stats.h"

void UForgeMmoSubsystem::Initialize(FSubsystemCollectionBase& Collection)
{
	Super::Initialize(Collection);
	bInitialized = true;
}

void UForgeMmoSubsystem::Deinitialize()
{
	Disconnect();
	bInitialized = false;
	Super::Deinitialize();
}

ETickableTickType UForgeMmoSubsystem::GetTickableTickType() const
{
	return IsTemplate() ? ETickableTickType::Never : ETickableTickType::Conditional;
}

bool UForgeMmoSubsystem::IsTickable() const
{
	return bInitialized && !IsTemplate() && (Socket != nullptr);
}

TStatId UForgeMmoSubsystem::GetStatId() const
{
	RETURN_QUICK_DECLARE_CYCLE_STAT(UForgeMmoSubsystem, STATGROUP_Tickables);
}

UWorld* UForgeMmoSubsystem::GetTickableGameObjectWorld() const
{
	return GetWorld();
}

bool UForgeMmoSubsystem::ConnectToServer(FString Host, int32 Port)
{
	Disconnect();

	ISocketSubsystem* SocketSubsystem = ISocketSubsystem::Get(PLATFORM_SOCKETSUBSYSTEM);
	if (!SocketSubsystem)
	{
		UE_LOG(LogForgeBridge, Error, TEXT("No platform SocketSubsystem available."));
		OnConnectionChanged.Broadcast(false, TEXT("SocketSubsystem unavailable"));
		return false;
	}

	TSharedRef<FInternetAddr> RemoteAddr = SocketSubsystem->CreateInternetAddr();
	FIPv4Address ParsedIp;
	bool bAddrValid = false;

	if (FIPv4Address::Parse(Host, ParsedIp))
	{
		RemoteAddr->SetIp(ParsedIp.Value);
		RemoteAddr->SetPort(Port);
		bAddrValid = true;
	}
	else
	{
		FAddressInfoResult GAIResult = SocketSubsystem->GetAddressInfo(*Host, nullptr, EAddressInfoFlags::Default, NAME_None);
		if (GAIResult.ReturnCode == SE_NO_ERROR && GAIResult.Results.Num() > 0)
		{
			// Prefer IPv4 (e.g. when resolving "localhost") to match Rust gateway 127.0.0.1:8000.
			TSharedPtr<FInternetAddr> SelectedAddr;
			for (const FAddressInfoResultData& Result : GAIResult.Results)
			{
				if (Result.Address->GetProtocolType() == FNetworkProtocolTypes::IPv4)
				{
					SelectedAddr = Result.Address;
					break;
				}
			}
			RemoteAddr = SelectedAddr.IsValid() ? SelectedAddr.ToSharedRef() : GAIResult.Results[0].Address;
			RemoteAddr->SetPort(Port);
			bAddrValid = true;
		}
	}

	if (!bAddrValid)
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Invalid MMO server host: %s"), *Host);
		OnConnectionChanged.Broadcast(false, FString::Printf(TEXT("Invalid host: %s"), *Host));
		return false;
	}

	Socket = SocketSubsystem->CreateSocket(NAME_Stream, TEXT("ForgeMmoTcpClient"), RemoteAddr->GetProtocolType());
	if (!Socket)
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to allocate TCP FSocket."));
		OnConnectionChanged.Broadcast(false, TEXT("Failed to create TCP socket"));
		return false;
	}

	Socket->SetNonBlocking(true);
	Socket->SetNoDelay(true);
	Socket->SetReuseAddr(true);

	ConnectedHost = Host;
	ConnectedPort = Port;
	bIsConnecting = true;
	bIsConnected = false;

	const bool bStarted = Socket->Connect(*RemoteAddr);
	const ESocketErrors LastError = SocketSubsystem->GetLastErrorCode();

	// Non-blocking TCP connect commonly returns false with SE_EWOULDBLOCK / SE_EINPROGRESS.
	if (!bStarted && LastError != SE_NO_ERROR && LastError != SE_EWOULDBLOCK && LastError != SE_EINPROGRESS)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("TCP connect to %s:%d failed immediately (SocketError=%d)."), *Host, Port, static_cast<int32>(LastError));
		CloseSocketInternal();
		OnConnectionChanged.Broadcast(false, FString::Printf(TEXT("Connect failed to %s:%d"), *Host, Port));
		return false;
	}

	UE_LOG(LogForgeBridge, Log, TEXT("Connecting to Rust MMO Gateway at tcp://%s:%d ..."), *Host, Port);
	return true;
}

void UForgeMmoSubsystem::CloseSocketInternal()
{
	if (Socket)
	{
		Socket->Close();
		if (ISocketSubsystem* SocketSubsystem = ISocketSubsystem::Get(PLATFORM_SOCKETSUBSYSTEM))
		{
			SocketSubsystem->DestroySocket(Socket);
		}
		Socket = nullptr;
	}

	bIsConnecting = false;
	bIsConnected = false;
	LocalEntityId = FForgeEntityId();
	PendingOutboundBytes.Reset();
	InboundByteBuffer.Reset();
}

void UForgeMmoSubsystem::Disconnect()
{
	const bool bWasOpen = (Socket != nullptr) || bIsConnected || bIsConnecting;
	CloseSocketInternal();

	if (bWasOpen)
	{
		OnConnectionChanged.Broadcast(false, TEXT("Disconnected"));
	}
}

void UForgeMmoSubsystem::Tick(float DeltaTime)
{
	if (!Socket)
	{
		return;
	}

	if (bIsConnecting)
	{
		const ESocketConnectionState State = Socket->GetConnectionState();
		if (State == SCS_ConnectionError)
		{
			HandleSocketError(FString::Printf(TEXT("Connection refused by %s:%d"), *ConnectedHost, ConnectedPort));
			return;
		}

		if (State == SCS_Connected)
		{
			bIsConnecting = false;
			bIsConnected = true;
			UE_LOG(LogForgeBridge, Log, TEXT("Connected to Rust MMO Gateway at tcp://%s:%d"), *ConnectedHost, ConnectedPort);
			OnConnectionChanged.Broadcast(true, FString::Printf(TEXT("Connected to %s:%d"), *ConnectedHost, ConnectedPort));
		}
	}

	if (bIsConnected)
	{
		FlushOutboundBuffer();
		PollInboundSocket();
	}
}

void UForgeMmoSubsystem::HandleSocketError(const FString& Reason)
{
	UE_LOG(LogForgeBridge, Warning, TEXT("ForgeMmoSubsystem socket error: %s"), *Reason);
	CloseSocketInternal();
	OnConnectionChanged.Broadcast(false, Reason);
}

bool UForgeMmoSubsystem::EnqueueJsonObject(const TSharedRef<FJsonObject>& JsonObj)
{
	if (!Socket)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Cannot send MMO message: not connected."));
		return false;
	}

	FString OutputString;
	const TSharedRef<TJsonWriter<TCHAR, TCondensedJsonPrintPolicy<TCHAR>>> Writer =
		TJsonWriterFactory<TCHAR, TCondensedJsonPrintPolicy<TCHAR>>::Create(&OutputString);

	if (!FJsonSerializer::Serialize(JsonObj, Writer))
	{
		UE_LOG(LogForgeBridge, Error, TEXT("Failed to serialize ClientMessage JSON."));
		return false;
	}

	OutputString.AppendChar(TEXT('\n'));

	FTCHARToUTF8 Utf8(*OutputString);
	PendingOutboundBytes.Append(reinterpret_cast<const uint8*>(Utf8.Get()), Utf8.Length());

	if (bIsConnected)
	{
		FlushOutboundBuffer();
	}

	return true;
}

void UForgeMmoSubsystem::FlushOutboundBuffer()
{
	if (!Socket || !bIsConnected || PendingOutboundBytes.Num() == 0)
	{
		return;
	}

	int32 TotalSent = 0;
	while (TotalSent < PendingOutboundBytes.Num())
	{
		int32 BytesSent = 0;
		const bool bSentOk = Socket->Send(
			PendingOutboundBytes.GetData() + TotalSent,
			PendingOutboundBytes.Num() - TotalSent,
			BytesSent);

		if (!bSentOk)
		{
			ISocketSubsystem* SocketSubsystem = ISocketSubsystem::Get(PLATFORM_SOCKETSUBSYSTEM);
			const ESocketErrors Err = SocketSubsystem ? SocketSubsystem->GetLastErrorCode() : SE_NO_ERROR;
			if (Err == SE_EWOULDBLOCK)
			{
				break;
			}
			HandleSocketError(TEXT("Socket send failed"));
			return;
		}

		if (BytesSent <= 0)
		{
			break;
		}

		TotalSent += BytesSent;
	}

	if (TotalSent > 0)
	{
		PendingOutboundBytes.RemoveAt(0, TotalSent, EAllowShrinking::No);
	}
}

void UForgeMmoSubsystem::PollInboundSocket()
{
	if (!Socket || !bIsConnected)
	{
		return;
	}

	uint32 PendingSize = 0;
	while (Socket && Socket->HasPendingData(PendingSize) && PendingSize > 0)
	{
		const int32 ReadCap = static_cast<int32>(FMath::Min<uint32>(PendingSize, 65536u));
		const int32 OldNum = InboundByteBuffer.Num();
		InboundByteBuffer.AddUninitialized(ReadCap);

		int32 BytesRead = 0;
		const bool bOk = Socket->Recv(InboundByteBuffer.GetData() + OldNum, ReadCap, BytesRead, ESocketReceiveFlags::None);
		if (!bOk)
		{
			InboundByteBuffer.SetNum(OldNum, EAllowShrinking::No);
			HandleSocketError(TEXT("Socket recv failed"));
			return;
		}

		if (BytesRead == 0)
		{
			InboundByteBuffer.SetNum(OldNum, EAllowShrinking::No);
			HandleSocketError(TEXT("Server closed connection"));
			return;
		}

		InboundByteBuffer.SetNum(OldNum + BytesRead, EAllowShrinking::No);
	}

	// Extract complete '\n'-delimited NDJSON frames.
	int32 SearchStart = 0;
	while (SearchStart < InboundByteBuffer.Num())
	{
		int32 NewlineIndex = INDEX_NONE;
		for (int32 i = SearchStart; i < InboundByteBuffer.Num(); ++i)
		{
			if (InboundByteBuffer[i] == static_cast<uint8>('\n'))
			{
				NewlineIndex = i;
				break;
			}
		}

		if (NewlineIndex == INDEX_NONE)
		{
			break;
		}

		int32 LineLen = NewlineIndex - SearchStart;
		if (LineLen > 0 && InboundByteBuffer[NewlineIndex - 1] == static_cast<uint8>('\r'))
		{
			--LineLen;
		}

		if (LineLen > 0)
		{
			const ANSICHAR* RawPtr = reinterpret_cast<const ANSICHAR*>(InboundByteBuffer.GetData() + SearchStart);
			FUTF8ToTCHAR Utf8Converter(RawPtr, LineLen);
			FString Line(FStringView(Utf8Converter.Get(), Utf8Converter.Length()));
			ProcessNdjsonLine(Line);

			// Guard against re-entrant Disconnect() triggered by a Blueprint event handler.
			if (!bIsConnected || !Socket)
			{
				return;
			}
		}

		SearchStart = NewlineIndex + 1;
	}

	if (SearchStart > 0 && SearchStart <= InboundByteBuffer.Num())
	{
		InboundByteBuffer.RemoveAt(0, SearchStart, EAllowShrinking::No);
	}

	// Detect graceful peer FIN (readable socket with 0 bytes pending) or socket error.
	if (Socket && Socket->Wait(ESocketWaitConditions::WaitForRead, FTimespan::Zero()))
	{
		uint8 PeekByte = 0;
		int32 PeekRead = 0;
		const bool bPeekOk = Socket->Recv(&PeekByte, 1, PeekRead, ESocketReceiveFlags::Peek);
		if (!bPeekOk)
		{
			ISocketSubsystem* SocketSubsystem = ISocketSubsystem::Get(PLATFORM_SOCKETSUBSYSTEM);
			const ESocketErrors Err = SocketSubsystem ? SocketSubsystem->GetLastErrorCode() : SE_NO_ERROR;
			if (Err != SE_EWOULDBLOCK)
			{
				HandleSocketError(TEXT("Lost connection to MMO server"));
				return;
			}
		}
		else if (PeekRead == 0)
		{
			HandleSocketError(TEXT("Server closed connection"));
			return;
		}
	}

	// Detect silent peer drop when socket reports ConnectionError.
	if (Socket && Socket->GetConnectionState() == SCS_ConnectionError)
	{
		HandleSocketError(TEXT("Lost connection to MMO server"));
	}
}

void UForgeMmoSubsystem::ProcessNdjsonLine(const FString& Line)
{
	TSharedPtr<FJsonObject> RootObj;
	const TSharedRef<TJsonReader<>> Reader = TJsonReaderFactory<>::Create(Line);
	if (!FJsonSerializer::Deserialize(Reader, RootObj) || !RootObj.IsValid())
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Ignoring malformed NDJSON from server: %s"), *Line);
		return;
	}

	FString MsgType;
	if (!RootObj->TryGetStringField(TEXT("type"), MsgType))
	{
		return;
	}

	if (MsgType == TEXT("Welcome"))
	{
		FForgeEntityId Entity;
		FForgeZoneDescriptor Zone;
		const TSharedPtr<FJsonObject>* EntityObj = nullptr;
		const TSharedPtr<FJsonObject>* ZoneObj = nullptr;

		if (RootObj->TryGetObjectField(TEXT("entity"), EntityObj) && EntityObj)
		{
			ParseEntityIdJson(*EntityObj, Entity);
		}
		if (RootObj->TryGetObjectField(TEXT("zone"), ZoneObj) && ZoneObj)
		{
			ParseZoneJson(*ZoneObj, Zone);
		}

		LocalEntityId = Entity;
		CurrentZone = Zone;
		UE_LOG(LogForgeBridge, Log, TEXT("MMO Welcome: Entity=%lld (gen %d) Zone=%s"), static_cast<long long>(Entity.Id), Entity.Generation, *Zone.Name);
		OnWelcome.Broadcast(Entity, Zone);
	}
	else if (MsgType == TEXT("ZoneHandoff"))
	{
		FForgeZoneDescriptor FromZone;
		FForgeZoneDescriptor ToZone;
		const TSharedPtr<FJsonObject>* FromObj = nullptr;
		const TSharedPtr<FJsonObject>* ToObj = nullptr;

		if (RootObj->TryGetObjectField(TEXT("from_zone"), FromObj) && FromObj)
		{
			ParseZoneJson(*FromObj, FromZone);
		}
		if (RootObj->TryGetObjectField(TEXT("to_zone"), ToObj) && ToObj)
		{
			ParseZoneJson(*ToObj, ToZone);
		}

		CurrentZone = ToZone;
		UE_LOG(LogForgeBridge, Log, TEXT("Seamless Zone Handoff: %s -> %s"), *FromZone.Name, *ToZone.Name);
		OnZoneHandoff.Broadcast(FromZone, ToZone);
	}
	else if (MsgType == TEXT("WorldDelta"))
	{
		FForgeWorldDelta Delta;

		double TickNum = 0.0;
		if (RootObj->TryGetNumberField(TEXT("tick"), TickNum))
		{
			Delta.Tick = static_cast<int64>(TickNum);
		}

		double WorldHourNum = 12.0;
		if (RootObj->TryGetNumberField(TEXT("world_hour"), WorldHourNum))
		{
			Delta.WorldHour = static_cast<float>(WorldHourNum);
		}

		const TSharedPtr<FJsonObject>* ZoneObj = nullptr;
		if (RootObj->TryGetObjectField(TEXT("zone"), ZoneObj) && ZoneObj)
		{
			ParseZoneJson(*ZoneObj, Delta.Zone);
			CurrentZone = Delta.Zone;
		}

		if (TSharedPtr<FJsonValue> SafeScaleVal = RootObj->TryGetField(TEXT("safe_scale")))
		{
			FVector RustSafeScale = FVector::OneVector;
			if (SafeScaleVal->Type != EJson::Null && ParseVec3Json(SafeScaleVal, RustSafeScale))
			{
				// Convert Rust Y-up scale (X, Y, Z) to Unreal Z-up scale (X, Z, Y).
				Delta.SafeScale = FVector(RustSafeScale.X, RustSafeScale.Z, RustSafeScale.Y);
				Delta.bHasSafeScale = true;
			}
		}

		const TArray<TSharedPtr<FJsonValue>>* PlayersArray = nullptr;
		if (RootObj->TryGetArrayField(TEXT("nearby_players"), PlayersArray) && PlayersArray)
		{
			Delta.NearbyPlayers.Reserve(PlayersArray->Num());
			for (const TSharedPtr<FJsonValue>& Entry : *PlayersArray)
			{
				if (Entry.IsValid() && Entry->Type == EJson::Object)
				{
					FForgeReplicatedPlayer Player;
					if (ParseReplicatedPlayerJson(Entry->AsObject(), Player))
					{
						Delta.NearbyPlayers.Add(MoveTemp(Player));
					}
				}
			}
		}

		LatestWorldDelta = Delta;
		OnWorldDelta.Broadcast(Delta);
	}
	else if (MsgType == TEXT("CombatEvent"))
	{
		const TSharedPtr<FJsonObject>* OutcomeObj = nullptr;
		if (RootObj->TryGetObjectField(TEXT("outcome"), OutcomeObj) && OutcomeObj)
		{
			FForgeCombatOutcome Outcome;
			if (ParseCombatOutcomeJson(*OutcomeObj, Outcome))
			{
				OnCombatEvent.Broadcast(Outcome);
			}
		}
	}
	else if (MsgType == TEXT("ActionNotice"))
	{
		bool bOk = false;
		FString Message;
		RootObj->TryGetBoolField(TEXT("ok"), bOk);
		RootObj->TryGetStringField(TEXT("message"), Message);
		OnActionNotice.Broadcast(bOk, Message);
	}
}

// ---- Outbound ClientMessage Implementations ----

bool UForgeMmoSubsystem::SendJoin(const FString& PlayerName, EForgeArchetype Archetype)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("Join"));
	Obj->SetStringField(TEXT("player_name"), PlayerName);
	Obj->SetStringField(TEXT("archetype"), ArchetypeToString(Archetype));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendMoveInput(const FVector& RustPositionMeters, float YawRadians)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("MoveInput"));

	// glam::Vec3 serializes as a 3-element JSON float array [x, y, z].
	TArray<TSharedPtr<FJsonValue>> PosArr;
	PosArr.Reserve(3);
	PosArr.Add(MakeShared<FJsonValueNumber>(RustPositionMeters.X));
	PosArr.Add(MakeShared<FJsonValueNumber>(RustPositionMeters.Y));
	PosArr.Add(MakeShared<FJsonValueNumber>(RustPositionMeters.Z));
	Obj->SetArrayField(TEXT("position"), PosArr);
	Obj->SetNumberField(TEXT("yaw"), YawRadians);

	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendMoveInputFromUnreal(const FVector& UnrealLocationCm, float UnrealYawDegrees)
{
	return SendMoveInput(UnrealCmToRustMeters(UnrealLocationCm), FMath::DegreesToRadians(UnrealYawDegrees));
}

bool UForgeMmoSubsystem::SendEquipUniform(EForgeProfessionUniform Uniform)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("EquipUniform"));
	Obj->SetStringField(TEXT("uniform"), UniformToString(Uniform));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendAttemptMine()
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("AttemptMine"));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendCastStarterSkill(EForgeStarterSkill Skill, bool bHasExplicitTarget, FForgeEntityId TargetEntity)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("CastStarterSkill"));
	if (bHasExplicitTarget && TargetEntity.IsValid())
	{
		Obj->SetObjectField(TEXT("target"), MakeEntityIdJson(TargetEntity));
	}
	else
	{
		Obj->SetField(TEXT("target"), MakeShared<FJsonValueNull>());
	}
	Obj->SetStringField(TEXT("skill"), StarterSkillToString(Skill));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendCastStarterSkillAutoTarget(EForgeStarterSkill Skill)
{
	return SendCastStarterSkill(Skill, false, FForgeEntityId());
}

bool UForgeMmoSubsystem::SendAdvanceClock(float Hours)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("AdvanceClock"));
	Obj->SetNumberField(TEXT("hours"), Hours);
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendDepositSafe(int64 Gold)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("DepositSafe"));
	// Emit exact JSON integer token so Rust serde_json u64 never sees a float like 100.0.
	Obj->SetField(TEXT("gold"), MakeShared<FJsonValueNumberString>(LexToString(FMath::Max<int64>(0, Gold))));
	return EnqueueJsonObject(Obj);
}

// ---- Coordinate Helpers ----

FVector UForgeMmoSubsystem::RustMetersToUnrealCm(const FVector& RustPosMeters)
{
	return FVector(RustPosMeters.X * 100.0, RustPosMeters.Z * 100.0, RustPosMeters.Y * 100.0);
}

FVector UForgeMmoSubsystem::UnrealCmToRustMeters(const FVector& UnrealCm)
{
	return FVector(UnrealCm.X * 0.01, UnrealCm.Z * 0.01, UnrealCm.Y * 0.01);
}

// ---- Wire Enum & Struct Converters ----

FString UForgeMmoSubsystem::ArchetypeToString(EForgeArchetype Archetype)
{
	switch (Archetype)
	{
	case EForgeArchetype::Mage:
		return TEXT("Mage");
	case EForgeArchetype::Fighter:
	default:
		return TEXT("Fighter");
	}
}

FString UForgeMmoSubsystem::StarterSkillToString(EForgeStarterSkill Skill)
{
	switch (Skill)
	{
	case EForgeStarterSkill::MageBolt:
		return TEXT("MageBolt");
	case EForgeStarterSkill::FighterStrike:
	default:
		return TEXT("FighterStrike");
	}
}

EForgeStarterSkill UForgeMmoSubsystem::StringToStarterSkill(const FString& Value)
{
	if (Value == TEXT("MageBolt"))
	{
		return EForgeStarterSkill::MageBolt;
	}
	return EForgeStarterSkill::FighterStrike;
}

FString UForgeMmoSubsystem::UniformToString(EForgeProfessionUniform Uniform)
{
	switch (Uniform)
	{
	case EForgeProfessionUniform::MinersOutfit:    return TEXT("MinersOutfit");
	case EForgeProfessionUniform::LumberjackGear:  return TEXT("LumberjackGear");
	case EForgeProfessionUniform::SkinnersGear:    return TEXT("SkinnersGear");
	case EForgeProfessionUniform::BlacksmithApron: return TEXT("BlacksmithApron");
	case EForgeProfessionUniform::WeaversRobes:    return TEXT("WeaversRobes");
	case EForgeProfessionUniform::CombatArmor:
	default:                                       return TEXT("CombatArmor");
	}
}

EForgeProfessionUniform UForgeMmoSubsystem::StringToUniform(const FString& Value)
{
	if (Value == TEXT("MinersOutfit"))    return EForgeProfessionUniform::MinersOutfit;
	if (Value == TEXT("LumberjackGear"))  return EForgeProfessionUniform::LumberjackGear;
	if (Value == TEXT("SkinnersGear"))    return EForgeProfessionUniform::SkinnersGear;
	if (Value == TEXT("BlacksmithApron")) return EForgeProfessionUniform::BlacksmithApron;
	if (Value == TEXT("WeaversRobes"))    return EForgeProfessionUniform::WeaversRobes;
	return EForgeProfessionUniform::CombatArmor;
}

TSharedRef<FJsonObject> UForgeMmoSubsystem::MakeEntityIdJson(const FForgeEntityId& Entity)
{
	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	// Emit exact JSON integer tokens for Rust core_ecs::EntityId { id: u64, generation: u32 }.
	Obj->SetField(TEXT("id"), MakeShared<FJsonValueNumberString>(LexToString(FMath::Max<int64>(0, Entity.Id))));
	Obj->SetField(TEXT("generation"), MakeShared<FJsonValueNumberString>(LexToString(FMath::Max<int32>(0, Entity.Generation))));
	return Obj;
}

bool UForgeMmoSubsystem::ParseEntityIdJson(const TSharedPtr<FJsonObject>& Obj, FForgeEntityId& OutEntity)
{
	if (!Obj.IsValid())
	{
		return false;
	}

	double IdNum = 0.0;
	double GenNum = 0.0;
	if (!Obj->TryGetNumberField(TEXT("id"), IdNum))
	{
		return false;
	}
	Obj->TryGetNumberField(TEXT("generation"), GenNum);
	OutEntity.Id = static_cast<int64>(IdNum);
	OutEntity.Generation = static_cast<int32>(GenNum);
	return true;
}

bool UForgeMmoSubsystem::ParseZoneJson(const TSharedPtr<FJsonObject>& Obj, FForgeZoneDescriptor& OutZone)
{
	if (!Obj.IsValid())
	{
		return false;
	}

	double IdNum = 0.0;
	Obj->TryGetNumberField(TEXT("id"), IdNum);
	OutZone.Id = static_cast<int32>(IdNum);
	Obj->TryGetStringField(TEXT("name"), OutZone.Name);
	Obj->TryGetBoolField(TEXT("is_safe_town"), OutZone.bIsSafeTown);
	return true;
}

bool UForgeMmoSubsystem::ParseVec3Json(const TSharedPtr<FJsonValue>& Val, FVector& OutVec)
{
	if (!Val.IsValid())
	{
		return false;
	}

	if (Val->Type == EJson::Array)
	{
		const TArray<TSharedPtr<FJsonValue>>& Arr = Val->AsArray();
		if (Arr.Num() >= 3 && Arr[0].IsValid() && Arr[1].IsValid() && Arr[2].IsValid())
		{
			OutVec.X = Arr[0]->AsNumber();
			OutVec.Y = Arr[1]->AsNumber();
			OutVec.Z = Arr[2]->AsNumber();
			return true;
		}
	}
	else if (Val->Type == EJson::Object)
	{
		const TSharedPtr<FJsonObject>& Obj = Val->AsObject();
		if (Obj.IsValid())
		{
			double X = 0.0, Y = 0.0, Z = 0.0;
			Obj->TryGetNumberField(TEXT("x"), X);
			Obj->TryGetNumberField(TEXT("y"), Y);
			Obj->TryGetNumberField(TEXT("z"), Z);
			OutVec = FVector(X, Y, Z);
			return true;
		}
	}

	return false;
}

void UForgeMmoSubsystem::ParsePvpStateJson(const TSharedPtr<FJsonValue>& Val, FForgePvpFlagState& OutState)
{
	OutState = FForgePvpFlagState();
	if (!Val.IsValid())
	{
		return;
	}

	if (Val->Type == EJson::String)
	{
		// Unit variant `"Neutral"`
		OutState.Kind = EForgePvpFlagKind::Neutral;
		return;
	}

	if (Val->Type == EJson::Object)
	{
		const TSharedPtr<FJsonObject>& Obj = Val->AsObject();
		if (!Obj.IsValid())
		{
			return;
		}

		const TSharedPtr<FJsonObject>* InnerObj = nullptr;

		if (Obj->TryGetObjectField(TEXT("Flagged"), InnerObj) && InnerObj && InnerObj->IsValid())
		{
			OutState.Kind = EForgePvpFlagKind::Flagged;
			double Remaining = 0.0;
			(*InnerObj)->TryGetNumberField(TEXT("remaining_secs"), Remaining);
			OutState.RemainingSecs = static_cast<float>(Remaining);
		}
		else if (Obj->TryGetObjectField(TEXT("Chaotic"), InnerObj) && InnerObj && InnerObj->IsValid())
		{
			OutState.Kind = EForgePvpFlagKind::Chaotic;
			double KarmaNum = 0.0;
			double PkNum = 0.0;
			(*InnerObj)->TryGetNumberField(TEXT("karma"), KarmaNum);
			(*InnerObj)->TryGetNumberField(TEXT("pk_count"), PkNum);
			OutState.Karma = static_cast<int32>(KarmaNum);
			OutState.PkCount = static_cast<int32>(PkNum);
		}
	}
}

bool UForgeMmoSubsystem::ParseReplicatedPlayerJson(const TSharedPtr<FJsonObject>& Obj, FForgeReplicatedPlayer& OutPlayer)
{
	if (!Obj.IsValid())
	{
		return false;
	}

	const TSharedPtr<FJsonObject>* EntityObj = nullptr;
	if (Obj->TryGetObjectField(TEXT("entity"), EntityObj) && EntityObj)
	{
		ParseEntityIdJson(*EntityObj, OutPlayer.Entity);
	}

	Obj->TryGetStringField(TEXT("name"), OutPlayer.Name);

	double ZoneIdNum = 0.0;
	Obj->TryGetNumberField(TEXT("zone_id"), ZoneIdNum);
	OutPlayer.ZoneId = static_cast<int32>(ZoneIdNum);

	if (ParseVec3Json(Obj->TryGetField(TEXT("position")), OutPlayer.PositionMeters))
	{
		OutPlayer.UnrealLocation = RustMetersToUnrealCm(OutPlayer.PositionMeters);
	}

	double YawNum = 0.0;
	Obj->TryGetNumberField(TEXT("yaw"), YawNum);
	OutPlayer.Yaw = static_cast<float>(YawNum);

	FString UniformStr;
	if (Obj->TryGetStringField(TEXT("uniform"), UniformStr))
	{
		OutPlayer.Uniform = StringToUniform(UniformStr);
	}

	ParsePvpStateJson(Obj->TryGetField(TEXT("pvp_state")), OutPlayer.PvpState);

	double HpFrac = 1.0;
	Obj->TryGetNumberField(TEXT("hp_fraction"), HpFrac);
	OutPlayer.HpFraction = static_cast<float>(HpFrac);

	double OreNum = 0.0;
	Obj->TryGetNumberField(TEXT("ore_mined"), OreNum);
	OutPlayer.OreMined = static_cast<int32>(OreNum);

	return true;
}

bool UForgeMmoSubsystem::ParseCombatOutcomeJson(const TSharedPtr<FJsonObject>& Obj, FForgeCombatOutcome& OutOutcome)
{
	if (!Obj.IsValid())
	{
		return false;
	}

	const TSharedPtr<FJsonObject>* AttackerObj = nullptr;
	const TSharedPtr<FJsonObject>* TargetObj = nullptr;
	if (Obj->TryGetObjectField(TEXT("attacker"), AttackerObj) && AttackerObj)
	{
		ParseEntityIdJson(*AttackerObj, OutOutcome.Attacker);
	}
	if (Obj->TryGetObjectField(TEXT("target"), TargetObj) && TargetObj)
	{
		ParseEntityIdJson(*TargetObj, OutOutcome.Target);
	}

	FString SkillStr;
	if (Obj->TryGetStringField(TEXT("skill"), SkillStr))
	{
		OutOutcome.Skill = StringToStarterSkill(SkillStr);
	}

	double DamageNum = 0.0;
	double HpRemNum = 0.0;
	double DropChanceNum = 0.0;
	Obj->TryGetNumberField(TEXT("damage"), DamageNum);
	Obj->TryGetNumberField(TEXT("target_hp_remaining"), HpRemNum);
	Obj->TryGetBoolField(TEXT("lethal_kill"), OutOutcome.bLethalKill);
	Obj->TryGetNumberField(TEXT("killer_drop_chance"), DropChanceNum);

	OutOutcome.Damage = static_cast<float>(DamageNum);
	OutOutcome.TargetHpRemaining = static_cast<float>(HpRemNum);
	OutOutcome.KillerDropChance = static_cast<float>(DropChanceNum);

	ParsePvpStateJson(Obj->TryGetField(TEXT("attacker_pvp_state")), OutOutcome.AttackerPvpState);
	return true;
}
