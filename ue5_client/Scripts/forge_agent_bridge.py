"""
Veldris — Unreal Engine 5.5 AI-Agent-Native Editor Bridge (`agent_bus` <-> UE5).

Run inside Unreal Engine 5.5 Editor (`Tools -> Execute Python Script` or Output Log Python):
  - Connects live to the open-source MIT Rust `agent_bus` at `tcp://127.0.0.1:7777`
    using the exact newline-delimited JSON (NDJSON) protocol in `engine/crates/agent_bus/src/lib.rs`.
  - Reads declarative region JSONs (`game_data/regions/valenford_outskirts.json` or
    `durnwick_ironhollow.json`) or queries live entities via `SnapshotEntities`.
  - Spawns labeled, folder-organized UE 5.5 `StaticMeshActor`s via `EditorActorSubsystem`
    (the non-deprecated UE 5.5 subsystem API, with clean fallback) using exact
    meter-to-centimeter conversion matching `UForgeMmoSubsystem::RustMetersToUnrealCm`.
  - Writes `ue5.active_region` to the shared Agent Blackboard and publishes
    `ue5.scene_synced` over Agent-to-Agent Pub/Sub.

Can also be dry-run or self-tested outside UE5 with standard Python 3.9+:
  python ue5_client/Scripts/forge_agent_bridge.py --region valenford_outskirts.json
  python ue5_client/Scripts/forge_agent_bridge.py --self-test
"""

from __future__ import annotations

import argparse
import contextlib
import json
import math
import socket
import threading
import uuid
from pathlib import Path
from typing import Any, Dict, Iterable, List, Optional, Tuple

try:
    import unreal  # type: ignore
except ImportError:
    unreal = None  # Allows offline dry-run & unit testing outside UE5 Editor


AGENT_BUS_HOST = "127.0.0.1"
AGENT_BUS_PORT = 7777
DEFAULT_AGENT_ID = "UE5EditorBridge"
UE_SCALE_CM = 100.0  # Rust engine uses meters; Unreal Engine 5 uses centimeters

# Unit variants of `agent_bus::AgentCommand` (`#[serde(tag = "op", content = "args")]`).
# Serde adjacent tagging rejects an `"args"` key on unit variants.
UNIT_COMMANDS = frozenset({"Ping", "GetTelemetry", "SnapshotEntities"})

# Complete mapping for every `world_schema::EntityVisualKind` variant -> UE5 StaticMesh path.
# Replace these `/Engine/BasicShapes/*` placeholders with imported Fab / Quixel Megascans
# assets placed under `/Game/Veldris/...` (see `ue5_client/UE5_QUICKSTART.md`).
DEFAULT_MESH_MAP: Dict[str, str] = {
    "CastleSpire": "/Engine/BasicShapes/Cylinder.Cylinder",
    "BuildingTavern": "/Engine/BasicShapes/Cube.Cube",
    "BuildingStoneHouse": "/Engine/BasicShapes/Cube.Cube",
    "TreePine": "/Engine/BasicShapes/Cone.Cone",
    "AncientStatue": "/Engine/BasicShapes/Cylinder.Cylinder",
    "OreVein": "/Engine/BasicShapes/Sphere.Sphere",
    "PhysicalSafe": "/Engine/BasicShapes/Cube.Cube",
    "TownNpc": "/Engine/BasicShapes/Cylinder.Cylinder",
    "TownGuard": "/Engine/BasicShapes/Cylinder.Cylinder",
    "PlayerCharacter": "/Engine/BasicShapes/Cylinder.Cylinder",
}


def _log_info(message: str, unreal_mod: Any = None) -> None:
    u = unreal if unreal_mod is None else unreal_mod
    if u is not None and hasattr(u, "log"):
        u.log(message)
    else:
        print(message)


def _log_warn(message: str, unreal_mod: Any = None) -> None:
    u = unreal if unreal_mod is None else unreal_mod
    if u is not None and hasattr(u, "log_warning"):
        u.log_warning(message)
    else:
        print(f"WARNING: {message}")


def rust_pos_to_ue5_cm(pos: Iterable[float]) -> Tuple[float, float, float]:
    """Convert Rust right-handed Y-up meters (X, Y, Z) -> UE5 left-handed Z-up cm (X, Z, Y).

    Matches `UForgeMmoSubsystem::RustMetersToUnrealCm` in `ForgeMmoSubsystem.cpp`.
    """
    vals = list(pos)
    if len(vals) != 3:
        raise ValueError(f"Expected 3-element position [x, y, z], got {vals!r}")
    return (
        float(vals[0]) * UE_SCALE_CM,
        float(vals[2]) * UE_SCALE_CM,
        float(vals[1]) * UE_SCALE_CM,
    )


def rust_scale_to_ue5(scale: Iterable[float]) -> Tuple[float, float, float]:
    """Convert Rust (X, Y-height, Z) scale meters -> UE5 (X, Z, Y-height) scale factors.

    UE5 `/Engine/BasicShapes/*` meshes are 100 cm (1 m) unit primitives, so meter
    extents map 1:1 to Unreal 3D scale factors after swapping Y and Z.
    """
    vals = list(scale)
    if len(vals) != 3:
        raise ValueError(f"Expected 3-element scale [sx, sy, sz], got {vals!r}")
    return (float(vals[0]), float(vals[2]), float(vals[1]))


def build_agent_request(
    op: str,
    args: Optional[Any] = None,
    *,
    agent_id: str = DEFAULT_AGENT_ID,
    request_id: Optional[str] = None,
) -> Dict[str, Any]:
    """Construct a wire-exact `agent_bus::AgentRequest` dict."""
    if op in UNIT_COMMANDS:
        if args is not None:
            raise ValueError(f"Unit command '{op}' must not include args")
        command: Dict[str, Any] = {"op": op}
    else:
        if args is None:
            raise ValueError(f"Command '{op}' requires args")
        command = {"op": op, "args": args}

    return {
        "request_id": request_id or f"ue5-{uuid.uuid4().hex[:10]}",
        "agent_id": agent_id,
        "command": command,
    }


class AgentBusClient:
    """Line-buffered TCP NDJSON client for Rust `agent_bus` (`tcp://127.0.0.1:7777`).

    Safely handles TCP packet fragmentation, multi-line coalesced reads, and
    interleaved asynchronous Pub/Sub `{"event": ...}` frames without losing data.
    """

    def __init__(
        self,
        host: str = AGENT_BUS_HOST,
        port: int = AGENT_BUS_PORT,
        timeout: float = 3.0,
        agent_id: str = DEFAULT_AGENT_ID,
    ) -> None:
        self.host = host
        self.port = port
        self.timeout = timeout
        self.agent_id = agent_id
        self._sock: Optional[socket.socket] = None
        self._recv_buf = bytearray()
        self.pending_events: List[Dict[str, Any]] = []

    def connect(self) -> "AgentBusClient":
        if self._sock is None:
            sock = socket.create_connection((self.host, self.port), timeout=self.timeout)
            sock.settimeout(self.timeout)
            self._sock = sock
        return self

    def close(self) -> None:
        if self._sock is not None:
            try:
                self._sock.close()
            finally:
                self._sock = None
                self._recv_buf.clear()

    def __enter__(self) -> "AgentBusClient":
        return self.connect()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.close()

    def _read_json_line(self) -> Dict[str, Any]:
        if self._sock is None:
            raise ConnectionError("AgentBusClient is not connected")

        while True:
            nl_idx = self._recv_buf.find(b"\n")
            if nl_idx != -1:
                raw_line = bytes(self._recv_buf[:nl_idx])
                del self._recv_buf[: nl_idx + 1]
                text = raw_line.decode("utf-8").strip()
                if not text:
                    continue
                return json.loads(text)

            chunk = self._sock.recv(4096)
            if not chunk:
                if self._recv_buf.strip():
                    trailing = bytes(self._recv_buf).decode("utf-8").strip()
                    self._recv_buf.clear()
                    return json.loads(trailing)
                raise ConnectionError("Agent Bus closed the connection before sending a response")
            self._recv_buf.extend(chunk)

    def send_request(self, req: Dict[str, Any]) -> Dict[str, Any]:
        """Send one `AgentRequest` NDJSON frame and return the matching `AgentResponse`."""
        self.connect()
        assert self._sock is not None

        wire = (json.dumps(req, separators=(",", ":")) + "\n").encode("utf-8")
        self._sock.sendall(wire)

        expected_id = req.get("request_id")
        while True:
            msg = self._read_json_line()
            # Separate asynchronous Pub/Sub notifications from direct RPC replies.
            if "event" in msg and "request_id" not in msg:
                self.pending_events.append(msg["event"])
                continue
            resp_id = msg.get("request_id")
            if expected_id is None or resp_id == expected_id or resp_id == "parse_error":
                return msg
            # Unmatched response id (rare); return rather than spinning forever.
            return msg

    def ping(self) -> Dict[str, Any]:
        return self.send_request(build_agent_request("Ping", agent_id=self.agent_id))

    def get_telemetry(self) -> Dict[str, Any]:
        return self.send_request(build_agent_request("GetTelemetry", agent_id=self.agent_id))

    def snapshot_entities(self) -> Dict[str, Any]:
        return self.send_request(build_agent_request("SnapshotEntities", agent_id=self.agent_id))

    def set_time_of_day(self, hour: float) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request("SetTimeOfDay", {"hour": float(hour)}, agent_id=self.agent_id)
        )

    def publish_topic(self, topic: str, payload: Any) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request(
                "PublishTopic",
                {"topic": topic, "payload": payload},
                agent_id=self.agent_id,
            )
        )

    def subscribe_topic(self, topic: str) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request("SubscribeTopic", {"topic": topic}, agent_id=self.agent_id)
        )

    def blackboard_set(self, key: str, value: Any) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request(
                "BlackboardSet",
                {"key": key, "value": value},
                agent_id=self.agent_id,
            )
        )

    def blackboard_get(self, key: str) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request("BlackboardGet", {"key": key}, agent_id=self.agent_id)
        )

    def spawn_entity(self, blueprint: Dict[str, Any]) -> Dict[str, Any]:
        return self.send_request(
            build_agent_request("SpawnEntity", blueprint, agent_id=self.agent_id)
        )


def send_agent_bus_request(
    req: Dict[str, Any],
    host: str = AGENT_BUS_HOST,
    port: int = AGENT_BUS_PORT,
    timeout: float = 3.0,
) -> Dict[str, Any]:
    """One-shot helper: send one NDJSON `AgentRequest` to `agent_bus` and return its reply."""
    with AgentBusClient(host=host, port=port, timeout=timeout) as client:
        return client.send_request(req)


def resolve_repo_root(unreal_mod: Any = None) -> Path:
    """Resolve Veldris repository root from `__file__`, UE5 project dir, or CWD."""
    if "__file__" in globals():
        candidate = Path(__file__).resolve().parents[2]
        if (candidate / "game_data" / "regions").is_dir():
            return candidate

    u = unreal if unreal_mod is None else unreal_mod
    if u is not None and hasattr(u, "Paths") and hasattr(u.Paths, "project_dir"):
        proj_parent = Path(str(u.Paths.project_dir())).resolve().parent
        if (proj_parent / "game_data" / "regions").is_dir():
            return proj_parent

    cwd = Path.cwd().resolve()
    for base in (cwd, *cwd.parents):
        if (base / "game_data" / "regions").is_dir():
            return base

    return Path(__file__).resolve().parents[2] if "__file__" in globals() else cwd


def list_available_regions(unreal_mod: Any = None) -> List[str]:
    regions_dir = resolve_repo_root(unreal_mod) / "game_data" / "regions"
    if not regions_dir.is_dir():
        return []
    return sorted(p.name for p in regions_dir.glob("*.json"))


def validate_region_manifest(manifest: Dict[str, Any], source_label: str = "<manifest>") -> None:
    """Validate that a region JSON matches `world_schema::WorldManifest`."""
    required_top = ("world_name", "region_name", "start_hour", "zones", "entities", "books")
    missing = [k for k in required_top if k not in manifest]
    if missing:
        raise ValueError(f"{source_label} missing required WorldManifest keys: {missing}")

    if not isinstance(manifest["entities"], list):
        raise ValueError(f"{source_label} 'entities' must be a list")

    for idx, ent in enumerate(manifest["entities"]):
        for field in ("name", "visual", "position", "scale"):
            if field not in ent:
                raise ValueError(f"{source_label} entity[{idx}] missing '{field}'")
        if len(ent["position"]) != 3 or len(ent["scale"]) != 3:
            raise ValueError(f"{source_label} entity[{idx}] ('{ent['name']}') has invalid vec3")


def load_region_manifest(
    region_filename: str = "valenford_outskirts.json",
    unreal_mod: Any = None,
) -> Dict[str, Any]:
    """Load and validate a declarative region JSON from `game_data/regions/`."""
    manifest_path = resolve_repo_root(unreal_mod) / "game_data" / "regions" / region_filename
    if not manifest_path.is_file():
        available = list_available_regions(unreal_mod)
        raise FileNotFoundError(
            f"Region manifest not found: {manifest_path}. Available: {available}"
        )
    with open(manifest_path, "r", encoding="utf-8") as handle:
        manifest = json.load(handle)
    validate_region_manifest(manifest, source_label=region_filename)
    return manifest


def _get_actor_backend(unreal_mod: Any) -> Tuple[Any, str]:
    """Acquire UE 5.5 `EditorActorSubsystem`, falling back cleanly to `EditorLevelLibrary`."""
    if hasattr(unreal_mod, "get_editor_subsystem") and hasattr(unreal_mod, "EditorActorSubsystem"):
        sub = unreal_mod.get_editor_subsystem(unreal_mod.EditorActorSubsystem)
        if sub is not None:
            return sub, "EditorActorSubsystem"

    if hasattr(unreal_mod, "EditorLevelLibrary"):
        _log_warn(
            "[ForgeAgentBridge] EditorActorSubsystem unavailable; falling back to deprecated EditorLevelLibrary.",
            unreal_mod=unreal_mod,
        )
        return unreal_mod.EditorLevelLibrary, "EditorLevelLibrary"

    raise RuntimeError(
        "Neither unreal.EditorActorSubsystem nor unreal.EditorLevelLibrary is available. "
        "Enable the 'EditorScriptingUtilities' and 'PythonScriptPlugin' plugins in UE 5.5."
    )


def _load_mesh_asset(unreal_mod: Any, asset_path: str) -> Any:
    if hasattr(unreal_mod, "EditorAssetLibrary") and hasattr(
        unreal_mod.EditorAssetLibrary, "load_asset"
    ):
        mesh = unreal_mod.EditorAssetLibrary.load_asset(asset_path)
        if mesh is not None:
            return mesh
    if hasattr(unreal_mod, "load_asset"):
        return unreal_mod.load_asset(asset_path)
    return None


def _get_actor_tags(actor: Any) -> List[str]:
    if hasattr(actor, "get_editor_property"):
        try:
            return [str(t) for t in actor.get_editor_property("tags")]
        except Exception:
            pass
    raw = getattr(actor, "tags", None)
    return [str(t) for t in raw] if raw is not None else []


def _set_actor_tags(actor: Any, tags: List[str]) -> None:
    if hasattr(actor, "set_editor_property"):
        try:
            actor.set_editor_property("tags", tags)
            return
        except Exception:
            pass
    if hasattr(actor, "tags") and isinstance(actor.tags, list):
        actor.tags[:] = tags


def _clear_tagged_actors(actor_backend: Any, required_tag: str) -> int:
    if not hasattr(actor_backend, "get_all_level_actors") or not hasattr(
        actor_backend, "destroy_actor"
    ):
        return 0
    removed = 0
    for actor in list(actor_backend.get_all_level_actors()):
        if required_tag in _get_actor_tags(actor):
            if actor_backend.destroy_actor(actor):
                removed += 1
    return removed


def _spawn_visual_actor(
    unreal_mod: Any,
    actor_backend: Any,
    *,
    name: str,
    visual: str,
    position_m: Iterable[float],
    scale_m: Iterable[float],
    yaw_rad: float,
    mesh_path: str,
    folder_path: str,
    tags: List[str],
    mesh_cache: Dict[str, Any],
) -> bool:
    ux, uy, uz = rust_pos_to_ue5_cm(position_m)
    sx, sy, sz = rust_scale_to_ue5(scale_m)

    loc = unreal_mod.Vector(ux, uy, uz)
    yaw_deg = math.degrees(float(yaw_rad))
    rot = unreal_mod.Rotator(roll=0.0, pitch=0.0, yaw=yaw_deg)

    actor = actor_backend.spawn_actor_from_class(unreal_mod.StaticMeshActor, loc, rot)
    if actor is None:
        return False

    if hasattr(actor, "set_actor_label"):
        actor.set_actor_label(name)

    if hasattr(actor, "set_folder_path"):
        try:
            actor.set_folder_path(folder_path)
        except Exception:
            pass

    if mesh_path not in mesh_cache:
        mesh_cache[mesh_path] = _load_mesh_asset(unreal_mod, mesh_path)
    mesh = mesh_cache[mesh_path]

    smc = getattr(actor, "static_mesh_component", None)
    if smc is None and hasattr(actor, "get_editor_property"):
        try:
            smc = actor.get_editor_property("static_mesh_component")
        except Exception:
            smc = None

    if mesh is not None and smc is not None and hasattr(smc, "set_static_mesh"):
        smc.set_static_mesh(mesh)

    actor.set_actor_scale3d(unreal_mod.Vector(sx, sy, sz))

    existing_tags = _get_actor_tags(actor)
    for tag in tags:
        if tag not in existing_tags:
            existing_tags.append(tag)
    _set_actor_tags(actor, existing_tags)
    return True


def _notify_agent_bus_sync(
    *,
    region_filename: str,
    region_name: str,
    start_hour: float,
    actors_spawned: int,
    skipped: int,
    zones_count: int,
    books_count: int,
    host: str = AGENT_BUS_HOST,
    port: int = AGENT_BUS_PORT,
    unreal_mod: Any = None,
) -> bool:
    try:
        with AgentBusClient(host=host, port=port, timeout=2.0) as client:
            bb_resp = client.blackboard_set(
                "ue5.active_region",
                {
                    "region": region_filename,
                    "region_name": region_name,
                    "start_hour": start_hour,
                    "zones_count": zones_count,
                    "actors_spawned": actors_spawned,
                },
            )
            pub_resp = client.publish_topic(
                "ue5.scene_synced",
                {
                    "region": region_filename,
                    "region_name": region_name,
                    "actors_spawned": actors_spawned,
                    "skipped": skipped,
                    "zones_count": zones_count,
                    "books_count": books_count,
                },
            )
            if not (bb_resp.get("ok") and pub_resp.get("ok")):
                _log_warn(
                    f"[ForgeAgentBridge] Agent Bus returned non-ok reply: bb={bb_resp}, pub={pub_resp}",
                    unreal_mod=unreal_mod,
                )
                return False
        return True
    except Exception as exc:
        _log_warn(
            f"[ForgeAgentBridge] Agent Bus not reachable at tcp://{host}:{port} ({exc})",
            unreal_mod=unreal_mod,
        )
        return False


def sync_region_into_ue5(
    region_filename: str = "valenford_outskirts.json",
    mesh_map: Optional[Dict[str, str]] = None,
    *,
    clear_existing: bool = True,
    notify_bus: bool = True,
    host: str = AGENT_BUS_HOST,
    port: int = AGENT_BUS_PORT,
    unreal_mod: Any = None,
) -> int:
    """Spawn all declarative entities from `region_filename` into the open UE 5.5 Level."""
    u = unreal if unreal_mod is None else unreal_mod
    manifest = load_region_manifest(region_filename, unreal_mod=u)
    active_mesh_map = dict(DEFAULT_MESH_MAP)
    if mesh_map:
        active_mesh_map.update(mesh_map)

    region_name = str(manifest.get("region_name", region_filename))
    start_hour = float(manifest.get("start_hour", 10.0))
    zones = manifest.get("zones", [])
    entities = manifest.get("entities", [])
    books = manifest.get("books", [])

    if u is None:
        by_visual: Dict[str, int] = {}
        mapped = 0
        for ent in entities:
            vis = str(ent.get("visual", "BuildingStoneHouse"))
            by_visual[vis] = by_visual.get(vis, 0) + 1
            if vis in active_mesh_map:
                mapped += 1
        _log_info(
            f"[ForgeAgentBridge] Offline dry-run for '{region_name}' ({region_filename}): "
            f"{mapped}/{len(entities)} entities mapped, {len(zones)} zones, "
            f"{len(books)} books, start_hour={start_hour}"
        )
        for vis, count in sorted(by_visual.items()):
            target = active_mesh_map.get(vis, "<UNMAPPED>")
            _log_info(f"  - {vis}: {count} -> {target}")
        return mapped

    actor_backend, backend_name = _get_actor_backend(u)
    region_tag = f"VeldrisRegion:{region_filename}"
    region_folder = Path(region_filename).stem

    tx_ctx = (
        u.ScopedEditorTransaction(f"Veldris: Sync {region_name}")
        if hasattr(u, "ScopedEditorTransaction")
        else contextlib.nullcontext()
    )

    spawned = 0
    skipped = 0
    removed = 0
    mesh_cache: Dict[str, Any] = {}

    with tx_ctx:
        if clear_existing:
            removed = _clear_tagged_actors(actor_backend, region_tag)

        for ent in entities:
            visual = str(ent.get("visual", "BuildingStoneHouse"))
            mesh_path = active_mesh_map.get(visual)
            if not mesh_path:
                skipped += 1
                continue

            ok = _spawn_visual_actor(
                u,
                actor_backend,
                name=str(ent["name"]),
                visual=visual,
                position_m=ent["position"],
                scale_m=ent["scale"],
                yaw_rad=float(ent.get("yaw", 0.0)),
                mesh_path=mesh_path,
                folder_path=f"Veldris/{region_folder}/{visual}",
                tags=["VeldrisBridge", region_tag, f"VeldrisVisual:{visual}"],
                mesh_cache=mesh_cache,
            )
            if ok:
                spawned += 1
            else:
                skipped += 1

    if notify_bus:
        _notify_agent_bus_sync(
            region_filename=region_filename,
            region_name=region_name,
            start_hour=start_hour,
            actors_spawned=spawned,
            skipped=skipped,
            zones_count=len(zones),
            books_count=len(books),
            host=host,
            port=port,
            unreal_mod=u,
        )

    _log_info(
        f"[ForgeAgentBridge] Synced {spawned} actors (cleared {removed}, skipped {skipped}) "
        f"from {region_filename} into UE5 via {backend_name}.",
        unreal_mod=u,
    )
    return spawned


def sync_live_world_into_ue5(
    mesh_map: Optional[Dict[str, str]] = None,
    *,
    clear_existing: bool = True,
    host: str = AGENT_BUS_HOST,
    port: int = AGENT_BUS_PORT,
    unreal_mod: Any = None,
) -> int:
    """Pull live `SnapshotEntities` directly from Rust `agent_bus` and sync into UE 5.5."""
    u = unreal if unreal_mod is None else unreal_mod
    active_mesh_map = dict(DEFAULT_MESH_MAP)
    if mesh_map:
        active_mesh_map.update(mesh_map)

    with AgentBusClient(host=host, port=port, timeout=3.0) as client:
        snap_resp = client.snapshot_entities()
        if not snap_resp.get("ok"):
            raise RuntimeError(f"SnapshotEntities failed: {snap_resp.get('error')}")
        snapshots = snap_resp.get("result") or []

    if u is None:
        _log_info(
            f"[ForgeAgentBridge] Offline dry-run (live bus): received {len(snapshots)} entities from tcp://{host}:{port}"
        )
        return len(snapshots)

    actor_backend, backend_name = _get_actor_backend(u)
    live_tag = "VeldrisLiveSnapshot"
    tx_ctx = (
        u.ScopedEditorTransaction("Veldris: Sync Live Agent Bus Entities")
        if hasattr(u, "ScopedEditorTransaction")
        else contextlib.nullcontext()
    )

    spawned = 0
    mesh_cache: Dict[str, Any] = {}
    with tx_ctx:
        if clear_existing:
            _clear_tagged_actors(actor_backend, live_tag)

        for snap in snapshots:
            vis_obj = snap.get("visual")
            if not isinstance(vis_obj, dict):
                continue
            visual = str(vis_obj.get("kind", "BuildingStoneHouse"))
            mesh_path = active_mesh_map.get(visual)
            if not mesh_path:
                continue

            ok = _spawn_visual_actor(
                u,
                actor_backend,
                name=str(snap.get("name", "Entity")),
                visual=visual,
                position_m=snap["position"],
                scale_m=vis_obj.get("scale", [1.0, 1.0, 1.0]),
                yaw_rad=float(snap.get("yaw", 0.0)),
                mesh_path=mesh_path,
                folder_path=f"Veldris/Live/{visual}",
                tags=["VeldrisBridge", live_tag, f"VeldrisVisual:{visual}"],
                mesh_cache=mesh_cache,
            )
            if ok:
                spawned += 1

    _log_info(
        f"[ForgeAgentBridge] Synced {spawned} live entities from tcp://{host}:{port} into UE5 via {backend_name}.",
        unreal_mod=u,
    )
    return spawned


def _run_self_test() -> None:
    """Offline self-test verifying schema, coordinates, TCP NDJSON framing, and UE5 APIs."""
    # 1. Verify coordinate & scale conversion matches `UForgeMmoSubsystem::RustMetersToUnrealCm`
    assert rust_pos_to_ue5_cm([-12.0, 3.0, -10.0]) == (-1200.0, -1000.0, 300.0)
    assert rust_scale_to_ue5([10.0, 6.0, 8.0]) == (10.0, 8.0, 6.0)

    # 2. Verify request envelopes match `agent_bus::AgentRequest` & serde adjacent tagging
    ping_req = build_agent_request("Ping", request_id="t-1")
    assert ping_req["command"] == {"op": "Ping"}
    assert "args" not in ping_req["command"]

    pub_req = build_agent_request(
        "PublishTopic",
        {"topic": "ue5.scene_synced", "payload": {"actors_spawned": 26}},
        request_id="t-2",
    )
    assert pub_req["command"]["op"] == "PublishTopic"
    assert pub_req["command"]["args"]["topic"] == "ue5.scene_synced"

    # 3. Verify all declarative region manifests parse & every visual kind is mapped
    regions = list_available_regions()
    assert "valenford_outskirts.json" in regions, f"Expected valenford_outskirts.json in {regions}"
    assert "durnwick_ironhollow.json" in regions, f"Expected durnwick_ironhollow.json in {regions}"
    for reg in regions:
        manifest = load_region_manifest(reg)
        for ent in manifest["entities"]:
            assert ent["visual"] in DEFAULT_MESH_MAP, f"Unmapped visual kind: {ent['visual']}"

    # 4. Verify TCP NDJSON framing with fragmented + coalesced packets + interleaved Pub/Sub event
    server_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server_sock.bind(("127.0.0.1", 0))
    server_sock.listen(1)
    test_port = server_sock.getsockname()[1]

    def _mock_bus() -> None:
        conn, _ = server_sock.accept()
        with conn:
            raw = b""
            while b"\n" not in raw:
                chunk = conn.recv(4096)
                if not chunk:
                    return
                raw += chunk
            req = json.loads(raw.decode("utf-8").strip())
            # Send an interleaved async event + fragmented RPC response in two chunks
            ev_line = json.dumps({"event": {"topic": "world.layout", "from_agent": "A", "sequence": 1, "payload": {}}})
            resp_line = json.dumps(
                {"request_id": req["request_id"], "ok": True, "result": {"status": "ready"}, "error": None}
            )
            combined = (ev_line + "\n" + resp_line + "\n").encode("utf-8")
            mid = len(combined) // 2
            conn.sendall(combined[:mid])
            conn.sendall(combined[mid:])
        server_sock.close()

    t = threading.Thread(target=_mock_bus, daemon=True)
    t.start()
    with AgentBusClient(host="127.0.0.1", port=test_port, timeout=2.0) as client:
        reply = client.ping()
        assert reply["ok"] is True
        assert reply["result"]["status"] == "ready"
        assert len(client.pending_events) == 1
        assert client.pending_events[0]["topic"] == "world.layout"
    t.join(timeout=2.0)

    # 5. Verify UE 5.5 EditorActorSubsystem mock execution + idempotent re-sync
    class _FakeVec:
        def __init__(self, x: float, y: float, z: float) -> None:
            self.x, self.y, self.z = x, y, z

    class _FakeRot:
        def __init__(self, roll: float = 0.0, pitch: float = 0.0, yaw: float = 0.0) -> None:
            self.roll, self.pitch, self.yaw = roll, pitch, yaw

    class _FakeSMC:
        def __init__(self) -> None:
            self.mesh = None

        def set_static_mesh(self, mesh: Any) -> None:
            self.mesh = mesh

    class _FakeActor:
        def __init__(self, loc: _FakeVec, rot: _FakeRot) -> None:
            self.loc = loc
            self.rot = rot
            self.label = ""
            self.folder = ""
            self.scale = None
            self.tags: List[str] = []
            self.static_mesh_component = _FakeSMC()

        def set_actor_label(self, name: str) -> None:
            self.label = name

        def set_folder_path(self, folder: str) -> None:
            self.folder = folder

        def set_actor_scale3d(self, scale: _FakeVec) -> None:
            self.scale = scale

        def get_editor_property(self, prop: str) -> Any:
            return getattr(self, prop)

        def set_editor_property(self, prop: str, val: Any) -> None:
            setattr(self, prop, val)

    class _FakeActorSubsystem:
        def __init__(self) -> None:
            self.actors: List[_FakeActor] = []

        def spawn_actor_from_class(self, cls: Any, loc: _FakeVec, rot: _FakeRot) -> _FakeActor:
            actor = _FakeActor(loc, rot)
            self.actors.append(actor)
            return actor

        def get_all_level_actors(self) -> List[_FakeActor]:
            return list(self.actors)

        def destroy_actor(self, actor: _FakeActor) -> bool:
            if actor in self.actors:
                self.actors.remove(actor)
                return True
            return False

    fake_sub = _FakeActorSubsystem()

    class _FakeUnreal:
        Vector = _FakeVec
        Rotator = _FakeRot
        StaticMeshActor = object
        EditorActorSubsystem = _FakeActorSubsystem

        class EditorAssetLibrary:
            @staticmethod
            def load_asset(path: str) -> str:
                return f"Mesh<{path}>"

        @staticmethod
        def get_editor_subsystem(cls: Any) -> _FakeActorSubsystem:
            return fake_sub

        @staticmethod
        def log(msg: str) -> None:
            pass

        @staticmethod
        def log_warning(msg: str) -> None:
            pass

    count1 = sync_region_into_ue5(
        "valenford_outskirts.json", notify_bus=False, unreal_mod=_FakeUnreal
    )
    count2 = sync_region_into_ue5(
        "valenford_outskirts.json", notify_bus=False, unreal_mod=_FakeUnreal
    )
    assert count1 == count2 == len(fake_sub.actors) > 20

    print(
        f"[ForgeAgentBridge] Self-test PASSED ({len(regions)} regions verified, "
        f"{count1} actors idempotently synced, TCP NDJSON framing verified)."
    )


def _main() -> None:
    # Inside UE5 Editor ("Tools -> Execute Python Script"), avoid parsing UE5 CLI args.
    if unreal is not None:
        sync_region_into_ue5("valenford_outskirts.json")
        return

    parser = argparse.ArgumentParser(
        description="Veldris UE 5.5 <-> Rust agent_bus Editor Bridge (offline dry-run & CLI)."
    )
    parser.add_argument(
        "--region",
        default="valenford_outskirts.json",
        help="Region manifest filename in game_data/regions/ (default: valenford_outskirts.json)",
    )
    parser.add_argument(
        "--live",
        action="store_true",
        help="Query live entities from agent_bus via SnapshotEntities instead of reading a region file.",
    )
    parser.add_argument(
        "--ping-bus",
        action="store_true",
        help="Send a Ping RPC to tcp://127.0.0.1:7777 and print the JSON response.",
    )
    parser.add_argument(
        "--host",
        default=AGENT_BUS_HOST,
        help=f"Rust agent_bus host (default: {AGENT_BUS_HOST})",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=AGENT_BUS_PORT,
        help=f"Rust agent_bus port (default: {AGENT_BUS_PORT})",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in offline unit tests for protocol framing, schemas, and UE5 subsystem API.",
    )
    args = parser.parse_args()

    if args.self_test:
        _run_self_test()
        return

    if args.ping_bus:
        with AgentBusClient(host=args.host, port=args.port) as client:
            print(json.dumps(client.ping(), indent=2))
        return

    if args.live:
        sync_live_world_into_ue5(host=args.host, port=args.port)
        return

    sync_region_into_ue5(args.region, notify_bus=False, host=args.host, port=args.port)


if __name__ == "__main__":
    _main()
