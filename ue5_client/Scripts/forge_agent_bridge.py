"""
Forge Engine — Unreal Engine 5 AI-Agent-Native Editor Bridge (`agent_bus` <-> UE5).

Run inside Unreal Engine 5 Editor (Tools -> Execute Python Script):
  - Connects live to our open-source Rust `agent_bus` at tcp://127.0.0.1:7777
  - Reads declarative region JSONs (`game_data/regions/valenford_outskirts.json` or `durnwick_ironhollow.json`)
  - Spawns labeled Unreal Engine 5 actors (mapped to Quixel Megascans / Fab medieval meshes once imported)
    using exact meter-to-centimeter (1m = 100cm) conversion
  - Publishes `ue5.scene_synced` on the Agent-to-Agent Pub/Sub bus so peer AI agents know the UE5 level is live!
"""

import json
import os
import socket
from pathlib import Path

try:
    import unreal
except ImportError:
    unreal = None  # Allows offline syntax/unit testing outside UE5 Editor


AGENT_BUS_HOST = "127.0.0.1"
AGENT_BUS_PORT = 7777
UE_SCALE_CM = 100.0  # Rust engine uses meters; Unreal Engine 5 uses centimeters

# Map declarative EntityVisualKind -> UE5 / Quixel Megascans StaticMesh asset paths.
# Replace these paths with your imported Fab / Megascans medieval castle, tavern & forest meshes!
DEFAULT_MESH_MAP = {
    "CastleSpire": "/Engine/BasicShapes/Cylinder.Cylinder",
    "BuildingTavern": "/Engine/BasicShapes/Cube.Cube",
    "BuildingStoneHouse": "/Engine/BasicShapes/Cube.Cube",
    "TreePine": "/Engine/BasicShapes/Cone.Cone",
    "AncientStatue": "/Engine/BasicShapes/Cylinder.Cylinder",
    "OreVein": "/Engine/BasicShapes/Sphere.Sphere",
    "PhysicalSafe": "/Engine/BasicShapes/Cube.Cube",
}


def send_agent_bus_request(req: dict) -> dict:
    """Send one newline-delimited JSON request to our Rust `agent_bus`."""
    with socket.create_connection((AGENT_BUS_HOST, AGENT_BUS_PORT), timeout=2.0) as sock:
        payload = (json.dumps(req) + "\n").encode("utf-8")
        sock.sendall(payload)
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = sock.recv(4096)
            if not chunk:
                break
            buf += chunk
        return json.loads(buf.decode("utf-8").strip())


def load_region_manifest(region_filename: str = "valenford_outskirts.json") -> dict:
    repo_root = Path(__file__).resolve().parents[2]
    manifest_path = repo_root / "game_data" / "regions" / region_filename
    with open(manifest_path, "r", encoding="utf-8") as f:
        return json.load(f)


def sync_region_into_ue5(region_filename: str = "valenford_outskirts.json", mesh_map: dict = None):
    """Spawn all declarative entities from `region_filename` into the currently open UE5 Level."""
    manifest = load_region_manifest(region_filename)
    mesh_map = mesh_map or DEFAULT_MESH_MAP
    entities = manifest.get("entities", [])

    if unreal is None:
        print(f"[ForgeAgentBridge] Offline dry-run: {len(entities)} entities ready in {region_filename}")
        return len(entities)

    editor_sub = unreal.get_editor_subsystem(unreal.EditorActorSubsystem)
    spawned = 0

    for ent in entities:
        visual = ent.get("visual", "BuildingStoneHouse")
        if visual not in mesh_map:
            continue
        pos = ent["position"]
        scale = ent["scale"]
        # Convert Rust right-handed Y-up (X, Y, Z) meters -> UE5 left-handed Z-up (X, Z, Y) cm
        loc = unreal.Vector(pos[0] * UE_SCALE_CM, pos[2] * UE_SCALE_CM, pos[1] * UE_SCALE_CM)
        rot = unreal.Rotator(0.0, 0.0, 0.0)
        actor = editor_sub.spawn_actor_from_class(unreal.StaticMeshActor, loc, rot)
        if actor:
            actor.set_actor_label(ent["name"])
            mesh = unreal.EditorAssetLibrary.load_asset(mesh_map[visual])
            if mesh and actor.static_mesh_component:
                actor.static_mesh_component.set_static_mesh(mesh)
            actor.set_actor_scale3d(unreal.Vector(scale[0], scale[2], scale[1]))
            spawned += 1

    # Notify peer AI Agents over our Rust `agent_bus` that UE5 level sync completed!
    try:
        send_agent_bus_request({
            "request_id": "ue5-sync-1",
            "agent_id": "UE5EditorBridge",
            "command": {
                "op": "PublishTopic",
                "args": {
                    "topic": "ue5.scene_synced",
                    "payload": {"region": region_filename, "actors_spawned": spawned},
                },
            },
        })
    except Exception as exc:
        unreal.log_warning(f"[ForgeAgentBridge] Agent Bus not running on :7777 ({exc})")

    unreal.log(f"[ForgeAgentBridge] Synced {spawned} actors from {region_filename} into UE5!")
    return spawned


if __name__ == "__main__":
    sync_region_into_ue5("valenford_outskirts.json")
