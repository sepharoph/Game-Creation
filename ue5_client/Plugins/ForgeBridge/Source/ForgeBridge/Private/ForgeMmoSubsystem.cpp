// Copyright Veldris Open Forge. MIT License.

#include "ForgeMmoSubsystem.h"
#include "ForgeBinaryCodec.h"
#include "ForgeBridgeModule.h"

#include "Containers/StringConv.h"
#include "Dom/JsonObject.h"
#include "Dom/JsonValue.h"
#include "Engine/World.h"
#include "HAL/PlatformTime.h"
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

static_assert(
	static_cast<uint8>(EForgeStarterSkill::FighterStrike) == static_cast<uint8>(EForgeBinaryStarterSkill::FighterStrike) &&
	static_cast<uint8>(EForgeStarterSkill::MageBolt) == static_cast<uint8>(EForgeBinaryStarterSkill::MageBolt),
	"EForgeStarterSkill discriminants must match Rust net_proto::codec::StarterSkill");

static_assert(
	static_cast<uint8>(EForgeProfessionUniform::CombatArmor) == static_cast<uint8>(EForgeBinaryUniform::CombatArmor) &&
	static_cast<uint8>(EForgeProfessionUniform::MinersOutfit) == static_cast<uint8>(EForgeBinaryUniform::MinersOutfit) &&
	static_cast<uint8>(EForgeProfessionUniform::LumberjackGear) == static_cast<uint8>(EForgeBinaryUniform::LumberjackGear) &&
	static_cast<uint8>(EForgeProfessionUniform::SkinnersGear) == static_cast<uint8>(EForgeBinaryUniform::SkinnersGear) &&
	static_cast<uint8>(EForgeProfessionUniform::BlacksmithApron) == static_cast<uint8>(EForgeBinaryUniform::BlacksmithApron) &&
	static_cast<uint8>(EForgeProfessionUniform::WeaversRobes) == static_cast<uint8>(EForgeBinaryUniform::WeaversRobes),
	"EForgeProfessionUniform discriminants must match Rust net_proto::codec::ProfessionUniform");

static_assert(
	static_cast<uint8>(EForgePvpFlagKind::Neutral) == static_cast<uint8>(EForgeBinaryPvpFlag::Neutral) &&
	static_cast<uint8>(EForgePvpFlagKind::Flagged) == static_cast<uint8>(EForgeBinaryPvpFlag::Flagged) &&
	static_cast<uint8>(EForgePvpFlagKind::Chaotic) == static_cast<uint8>(EForgeBinaryPvpFlag::Chaotic),
	"EForgePvpFlagKind discriminants must match Rust net_proto::codec::PvpFlagState");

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

FString UForgeMmoSubsystem::GetActiveWireCodecLabel() const
{
	return (ActiveWireCodec == EForgeWireCodec::CompactBinary)
		? TEXT("CompactBinary")
		: TEXT("JsonNdjson");
}

bool UForgeMmoSubsystem::ConnectToServer(FString Host, int32 Port)
{
	return ConnectToServerWithCodec(MoveTemp(Host), Port, EForgeWireCodec::CompactBinary);
}

bool UForgeMmoSubsystem::ConnectToServerWithCodec(FString Host, int32 Port, EForgeWireCodec Codec)
{
	Disconnect();

	ActiveWireCodec = Codec;
	TotalBytesSent = 0;
	TotalBytesReceived = 0;
	MoveSequenceCounter = 0;
	PingNonceCounter = 0;
	LastTimestampMs = 0;
	LastSentRustPositionMeters = FVector::ZeroVector;
	LastSentYawRadians = 0.0f;
	bHasJoinedBinarySession = false;
	bSentBinaryNegotiation = false;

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

	UE_LOG(LogForgeBridge, Log, TEXT("Connecting to Rust MMO Gateway at tcp://%s:%d (Codec=%s) ..."), *Host, Port, *GetActiveWireCodecLabel());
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
	bHasJoinedBinarySession = false;
	bSentBinaryNegotiation = false;
	LocalEntityId = FForgeEntityId();
	PendingOutboundBytes.Reset();
	InboundByteBuffer.Reset();
	BinaryInboundBuffer.Reset();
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
			UE_LOG(
				LogForgeBridge,
				Log,
				TEXT("Connected to Rust MMO Gateway at tcp://%s:%d (Codec=%s)"),
				*ConnectedHost,
				ConnectedPort,
				*GetActiveWireCodecLabel());

			if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
			{
				SendInitialBinaryNegotiationFrames();
			}

			OnConnectionChanged.Broadcast(
				true,
				FString::Printf(TEXT("Connected to %s:%d (%s)"), *ConnectedHost, ConnectedPort, *GetActiveWireCodecLabel()));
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

bool UForgeMmoSubsystem::EnqueueBinaryFrame(const TArray<uint8>& FrameBytes)
{
	if (!Socket)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("Cannot send binary MMO frame: not connected."));
		return false;
	}

	if (FrameBytes.Num() == 0)
	{
		return false;
	}

	PendingOutboundBytes.Append(FrameBytes);

	if (bIsConnected)
	{
		FlushOutboundBuffer();
	}

	return true;
}

uint64 UForgeMmoSubsystem::GetMonotonicTimestampMs()
{
	const double NowSeconds = FPlatformTime::Seconds();
	const uint64 CandidateMs = (NowSeconds > 0.0)
		? static_cast<uint64>(NowSeconds * 1000.0)
		: 0ull;
	if (CandidateMs < LastTimestampMs)
	{
		return LastTimestampMs;
	}
	LastTimestampMs = CandidateMs;
	return CandidateMs;
}

void UForgeMmoSubsystem::SendInitialBinaryNegotiationFrames()
{
	if (bSentBinaryNegotiation || ActiveWireCodec != EForgeWireCodec::CompactBinary || !Socket)
	{
		return;
	}

	bSentBinaryNegotiation = true;

	// Send ONLY an immediate binary Ping so the Rust `:8000` gateway auto-negotiates
	// CompactBinary on byte 0 (`0xA1`) and returns Pong without injecting a bogus
	// spawn position. The player character sends the first real MoveInput from its
	// true PlayerStart location once joined.
	const uint64 NowMs = GetMonotonicTimestampMs();

	TArray<uint8> NegotiationBytes;
	NegotiationBytes.Reserve(32);
	FForgeBinaryCodec::EncodePing(NowMs, ++PingNonceCounter, NegotiationBytes);

	EnqueueBinaryFrame(NegotiationBytes);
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
		TotalBytesSent += static_cast<int64>(BytesSent);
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

	TArray<uint8>& ActiveInboundBuffer =
		(ActiveWireCodec == EForgeWireCodec::CompactBinary) ? BinaryInboundBuffer : InboundByteBuffer;

	uint32 PendingSize = 0;
	while (Socket && Socket->HasPendingData(PendingSize) && PendingSize > 0)
	{
		const int32 ReadCap = static_cast<int32>(FMath::Min<uint32>(PendingSize, 65536u));
		const int32 OldNum = ActiveInboundBuffer.Num();
		ActiveInboundBuffer.AddUninitialized(ReadCap);

		int32 BytesRead = 0;
		const bool bOk = Socket->Recv(ActiveInboundBuffer.GetData() + OldNum, ReadCap, BytesRead, ESocketReceiveFlags::None);
		if (!bOk)
		{
			ActiveInboundBuffer.SetNum(OldNum, EAllowShrinking::No);
			HandleSocketError(TEXT("Socket recv failed"));
			return;
		}

		if (BytesRead == 0)
		{
			ActiveInboundBuffer.SetNum(OldNum, EAllowShrinking::No);
			HandleSocketError(TEXT("Server closed connection"));
			return;
		}

		ActiveInboundBuffer.SetNum(OldNum + BytesRead, EAllowShrinking::No);
		TotalBytesReceived += static_cast<int64>(BytesRead);
	}

	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		FForgeDecodedBinaryServerPacket DecodedPacket;
		FString DecodeError;

		while (bIsConnected && Socket)
		{
			const EForgeBinaryDecodeStatus Status =
				FForgeBinaryCodec::TryDecodeNextServerFrame(BinaryInboundBuffer, DecodedPacket, &DecodeError);

			if (Status == EForgeBinaryDecodeStatus::Incomplete)
			{
				break;
			}

			if (Status == EForgeBinaryDecodeStatus::ProtocolError)
			{
				UE_LOG(LogForgeBridge, Warning, TEXT("CompactBinary decode failure: %s"), *DecodeError);
				HandleSocketError(FString::Printf(TEXT("Binary protocol error: %s"), *DecodeError));
				return;
			}

			ProcessDecodedBinaryPacket(DecodedPacket);

			// Guard against re-entrant Disconnect() triggered by a Blueprint event handler.
			if (!bIsConnected || !Socket)
			{
				return;
			}
		}
	}
	else
	{
		// Extract complete '\n'-delimited NDJSON frames.
		int32 SearchStart = 0;
		while (SearchStart < InboundByteBuffer.Num())
		{
			int32 NewlineIndex = INDEX_NONE;
			for (int32 Idx = SearchStart; Idx < InboundByteBuffer.Num(); ++Idx)
			{
				if (InboundByteBuffer[Idx] == static_cast<uint8>('\n'))
				{
					NewlineIndex = Idx;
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

FForgeZoneDescriptor UForgeMmoSubsystem::MakeZoneDescriptorFromId(uint16 ZoneId)
{
	FForgeZoneDescriptor Desc;
	Desc.Id = static_cast<int32>(ZoneId);
	if (ZoneId == 0u)
	{
		Desc.Name = TEXT("Valenford Safe Town (Zone 0)");
		Desc.bIsSafeTown = true;
	}
	else if (ZoneId == 1u)
	{
		Desc.Name = TEXT("Redridge Contested Mine & Wilds (Zone 1)");
		Desc.bIsSafeTown = false;
	}
	else
	{
		Desc.Name = FString::Printf(TEXT("Zone %u"), static_cast<uint32>(ZoneId));
		Desc.bIsSafeTown = false;
	}
	return Desc;
}

void UForgeMmoSubsystem::ProcessDecodedBinaryPacket(const FForgeDecodedBinaryServerPacket& Packet)
{
	switch (Packet.Type)
	{
	case EForgeBinaryServerPacketType::WorldDeltaBatch:
	{
		bHasJoinedBinarySession = true;

		const FForgeBinaryWorldDeltaBatch& Batch = Packet.WorldDelta;
		FForgeWorldDelta Delta;
		Delta.Tick = static_cast<int64>(Batch.Tick);
		Delta.WorldHour = Batch.WorldHour;
		Delta.Zone = MakeZoneDescriptorFromId(Batch.ZoneId);
		Delta.bHasSafeScale = false;
		Delta.SafeScale = FVector::OneVector;

		Delta.NearbyPlayers.Reserve(Batch.Entities.Num());
		for (const FForgeBinaryEntityDelta& Ent : Batch.Entities)
		{
			FForgeReplicatedPlayer Player;
			Player.Entity.Id = static_cast<int64>(Ent.EntityId);
			Player.Entity.Generation = 1;
			Player.Name = FString::Printf(TEXT("Entity_%llu"), static_cast<unsigned long long>(Ent.EntityId));
			Player.ZoneId = static_cast<int32>(Ent.ZoneId);
			Player.PositionMeters = Ent.PositionMeters;
			Player.UnrealLocation = Ent.UnrealLocation;
			Player.Yaw = Ent.Yaw;
			Player.Uniform = static_cast<EForgeProfessionUniform>(Ent.State.Uniform);
			Player.PvpState = FForgePvpFlagState();
			Player.PvpState.Kind = static_cast<EForgePvpFlagKind>(Ent.State.PvpFlag);
			Player.HpFraction = FForgeBinaryCodec::HpFractionFromByte(Ent.State.HpByte);
			Player.OreMined = 0;
			Delta.NearbyPlayers.Add(MoveTemp(Player));
		}

		CurrentZone = Delta.Zone;
		LatestWorldDelta = Delta;
		OnWorldDelta.Broadcast(Delta);
		break;
	}

	case EForgeBinaryServerPacketType::CombatHit:
	{
		const FForgeBinaryCombatHit& Hit = Packet.CombatHit;
		FForgeCombatOutcome Outcome;
		Outcome.Attacker.Id = static_cast<int64>(Hit.AttackerId);
		Outcome.Attacker.Generation = 1;
		Outcome.Target.Id = static_cast<int64>(Hit.TargetId);
		Outcome.Target.Generation = 1;
		Outcome.Skill = static_cast<EForgeStarterSkill>(Hit.Skill);
		Outcome.Damage = Hit.Damage;
		Outcome.TargetHpRemaining = FForgeBinaryCodec::HpFractionFromByte(Hit.TargetHpByte);
		Outcome.bLethalKill = Hit.bLethalKill;
		Outcome.AttackerPvpState = FForgePvpFlagState();
		Outcome.AttackerPvpState.Kind = static_cast<EForgePvpFlagKind>(Hit.AttackerPvp);
		Outcome.KillerDropChance = 0.0f;

		OnCombatEvent.Broadcast(Outcome);
		break;
	}

	case EForgeBinaryServerPacketType::ZoneHandoff:
	{
		bHasJoinedBinarySession = true;

		const FForgeBinaryZoneHandoff& Handoff = Packet.ZoneHandoff;
		const FForgeZoneDescriptor FromZone = MakeZoneDescriptorFromId(Handoff.FromZone);
		const FForgeZoneDescriptor ToZone = MakeZoneDescriptorFromId(Handoff.ToZone);

		if (!LocalEntityId.IsValid() && Handoff.EntityId > 0ull)
		{
			LocalEntityId.Id = static_cast<int64>(Handoff.EntityId);
			LocalEntityId.Generation = 1;
		}

		CurrentZone = ToZone;
		UE_LOG(
			LogForgeBridge,
			Log,
			TEXT("Binary Seamless Zone Handoff: Entity=%llu %s -> %s (Token=%llu)"),
			static_cast<unsigned long long>(Handoff.EntityId),
			*FromZone.Name,
			*ToZone.Name,
			static_cast<unsigned long long>(Handoff.HandoffToken));
		OnZoneHandoff.Broadcast(FromZone, ToZone);
		break;
	}

	case EForgeBinaryServerPacketType::Pong:
	{
		bHasJoinedBinarySession = true;

		const FForgeBinaryPong& Pong = Packet.Pong;
		const uint64 NowMs = GetMonotonicTimestampMs();
		const int64 RttMs = (NowMs >= Pong.ClientTimeMs)
			? static_cast<int64>(NowMs - Pong.ClientTimeMs)
			: 0;

		const FString Notice = FString::Printf(
			TEXT("CompactBinary Pong (RTT=%lld ms, Nonce=%u, ServerTime=%llu)"),
			static_cast<long long>(RttMs),
			Pong.Nonce,
			static_cast<unsigned long long>(Pong.ServerTimeMs));
		UE_LOG(LogForgeBridge, Verbose, TEXT("%s"), *Notice);
		OnActionNotice.Broadcast(true, Notice);
		break;
	}

	case EForgeBinaryServerPacketType::None:
	default:
		break;
	}
}

// ---- Outbound ClientMessage Implementations ----

bool UForgeMmoSubsystem::SendJoin(const FString& PlayerName, EForgeArchetype Archetype)
{
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		if (!Socket)
		{
			UE_LOG(LogForgeBridge, Warning, TEXT("Cannot join binary MMO session: not connected."));
			return false;
		}

		// CompactBinary auto-negotiates on byte 0 (`0xA1`) via binary Ping;
		// never inject raw JSON bytes onto an active binary stream.
		UE_LOG(
			LogForgeBridge,
			Verbose,
			TEXT("SendJoin(%s) acknowledged in CompactBinary mode (auto-negotiated via binary Ping)."),
			*PlayerName);
		if (bIsConnected && !bSentBinaryNegotiation)
		{
			SendInitialBinaryNegotiationFrames();
		}
		return true;
	}

	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("Join"));
	Obj->SetStringField(TEXT("player_name"), PlayerName);
	Obj->SetStringField(TEXT("archetype"), ArchetypeToString(Archetype));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendMoveInput(const FVector& RustPositionMeters, float YawRadians)
{
	return SendMoveInputWithSprint(RustPositionMeters, YawRadians, false);
}

bool UForgeMmoSubsystem::SendMoveInputWithSprint(const FVector& RustPositionMeters, float YawRadians, bool bIsSprinting)
{
	LastSentRustPositionMeters = RustPositionMeters;
	LastSentYawRadians = YawRadians;

	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		TArray<uint8> Frame;
		if (!FForgeBinaryCodec::EncodeMoveInput(
				++MoveSequenceCounter,
				GetMonotonicTimestampMs(),
				RustPositionMeters,
				YawRadians,
				bIsSprinting,
				Frame))
		{
			UE_LOG(LogForgeBridge, Warning, TEXT("Failed to encode CompactBinary MoveInput (non-finite or out-of-range coordinates)."));
			return false;
		}
		return EnqueueBinaryFrame(Frame);
	}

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
	return SendMoveInputFromUnrealWithSprint(UnrealLocationCm, UnrealYawDegrees, false);
}

bool UForgeMmoSubsystem::SendMoveInputFromUnrealWithSprint(const FVector& UnrealLocationCm, float UnrealYawDegrees, bool bIsSprinting)
{
	return SendMoveInputWithSprint(UnrealCmToRustMeters(UnrealLocationCm), FMath::DegreesToRadians(UnrealYawDegrees), bIsSprinting);
}

bool UForgeMmoSubsystem::SendJump(const FVector& RustPositionMeters, float YawRadians)
{
	LastSentRustPositionMeters = RustPositionMeters;
	LastSentYawRadians = YawRadians;

	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		TArray<uint8> Frame;
		if (!FForgeBinaryCodec::EncodeJump(
				++MoveSequenceCounter,
				GetMonotonicTimestampMs(),
				RustPositionMeters,
				YawRadians,
				Frame))
		{
			UE_LOG(LogForgeBridge, Warning, TEXT("Failed to encode CompactBinary Jump (non-finite or out-of-range coordinates)."));
			return false;
		}
		return EnqueueBinaryFrame(Frame);
	}

	return SendMoveInput(RustPositionMeters, YawRadians);
}

bool UForgeMmoSubsystem::SendJumpFromUnreal(const FVector& UnrealLocationCm, float UnrealYawDegrees)
{
	return SendJump(UnrealCmToRustMeters(UnrealLocationCm), FMath::DegreesToRadians(UnrealYawDegrees));
}

bool UForgeMmoSubsystem::SendPing()
{
	if (ActiveWireCodec != EForgeWireCodec::CompactBinary)
	{
		UE_LOG(LogForgeBridge, Verbose, TEXT("SendPing ignored in JsonNdjson mode (binary-only opcode 0x04)."));
		return false;
	}

	TArray<uint8> Frame;
	if (!FForgeBinaryCodec::EncodePing(GetMonotonicTimestampMs(), ++PingNonceCounter, Frame))
	{
		return false;
	}
	return EnqueueBinaryFrame(Frame);
}

bool UForgeMmoSubsystem::SendEquipUniform(EForgeProfessionUniform Uniform)
{
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("SendEquipUniform is only supported in JsonNdjson mode; refusing to emit JSON onto CompactBinary stream."));
		return false;
	}

	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("EquipUniform"));
	Obj->SetStringField(TEXT("uniform"), UniformToString(Uniform));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendAttemptMine()
{
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("SendAttemptMine is only supported in JsonNdjson mode; refusing to emit JSON onto CompactBinary stream."));
		return false;
	}

	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("AttemptMine"));
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendCastStarterSkill(EForgeStarterSkill Skill, bool bHasExplicitTarget, FForgeEntityId TargetEntity)
{
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		const bool bTargetValid = bHasExplicitTarget && TargetEntity.IsValid();
		const uint64 WireTargetId = bTargetValid ? static_cast<uint64>(TargetEntity.Id) : 0ull;

		TArray<uint8> Frame;
		if (!FForgeBinaryCodec::EncodeCastSkill(
				static_cast<EForgeBinaryStarterSkill>(Skill),
				bTargetValid,
				WireTargetId,
				LastSentYawRadians,
				Frame))
		{
			UE_LOG(LogForgeBridge, Warning, TEXT("Failed to encode CompactBinary CastSkill."));
			return false;
		}
		return EnqueueBinaryFrame(Frame);
	}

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
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("SendAdvanceClock is only supported in JsonNdjson mode; refusing to emit JSON onto CompactBinary stream."));
		return false;
	}

	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("AdvanceClock"));
	Obj->SetNumberField(TEXT("hours"), Hours);
	return EnqueueJsonObject(Obj);
}

bool UForgeMmoSubsystem::SendDepositSafe(int64 Gold)
{
	if (ActiveWireCodec == EForgeWireCodec::CompactBinary)
	{
		UE_LOG(LogForgeBridge, Warning, TEXT("SendDepositSafe is only supported in JsonNdjson mode; refusing to emit JSON onto CompactBinary stream."));
		return false;
	}

	TSharedRef<FJsonObject> Obj = MakeShared<FJsonObject>();
	Obj->SetStringField(TEXT("type"), TEXT("DepositSafe"));
	// Emit exact JSON integer token so Rust serde_json u64 never sees a float like 100.0.
	Obj->SetField(TEXT("gold"), MakeShared<FJsonValueNumberString>(LexToString(FMath::Max<int64>(0, Gold))));
	return EnqueueJsonObject(Obj);
}

// ---- Coordinate Helpers ----

FVector UForgeMmoSubsystem::RustMetersToUnrealCm(const FVector& RustPosMeters)
{
	return FForgeBinaryCodec::RustMetersToUnrealCm(RustPosMeters);
}

FVector UForgeMmoSubsystem::UnrealCmToRustMeters(const FVector& UnrealCm)
{
	return FForgeBinaryCodec::UnrealCmToRustMeters(UnrealCm);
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
