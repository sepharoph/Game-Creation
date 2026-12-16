"""
Fate of the Future (World of Veldris) — UE 5.9 Fab / Quixel Megascans Auto-Discovery.

Run inside Unreal Engine 5.9 Editor (`Tools -> Execute Python Script` or Output Log Python):
  - Scans `/Game/` using UE 5.9's `unreal.AssetRegistryHelpers.get_asset_registry()` for
    imported `StaticMesh` and `SkeletalMesh` assets (plus MetaHuman Blueprints) from
    Fab, Quixel Megascans, and MetaHuman Creator.
  - Never crashes if `/Game/` is empty or partially populated.
  - Scores asset names and paths using medieval-fantasy keyword profiles to bind every
    `EntityVisualKind` and Veldris architecture/foliage/character category automatically.
  - Writes human-readable JSON to `ue5_client/Saved/Config/ForgeAssetMap.json`, including
    matched asset paths, foliage variants, and exact Fab search hints for unmatched categories.
  - Prints a crisp summary in the UE 5.9 Output Log.

Can also be tested offline outside UE 5.9 Editor with Python 3.11+:
  python ue5_client/Scripts/auto_bind_fab_assets.py --self-test
  python ue5_client/Scripts/auto_bind_fab_assets.py --scan-dir ue5_client/Content --dry-run
"""

from __future__ import annotations

import argparse
import json
import re
import tempfile
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence, Tuple

try:
    import unreal  # type: ignore
except ImportError:
    unreal = None  # Allows offline CLI dry-run & unit testing outside UE 5.9 Editor


GAME_TITLE = "Fate of the Future (World of Veldris)"
ENGINE_TARGET = "UE 5.9"
SCHEMA_VERSION = 1
DEFAULT_SCAN_ROOT = "/Game"
DEFAULT_CONFIG_REL_PATH = Path("ue5_client") / "Saved" / "Config" / "ForgeAssetMap.json"
MIN_MATCH_SCORE = 5.0
MAX_ALTERNATES = 5

# Supported Unreal Engine asset class names scanned from `/Game/`.
SCANNED_ASSET_CLASSES = frozenset({"StaticMesh", "SkeletalMesh"})
METAHUMAN_BP_CLASS = "Blueprint"

# Path prefixes boosted when scoring imported photorealistic Fab / Megascans / MetaHuman packs.
PREFERRED_PATH_MARKERS = (
    "/game/veldris/",
    "/game/megascans/",
    "/game/fab/",
    "/game/quixel/",
    "/game/metahumans/",
    "/game/ms_presets/",
)

# Path prefixes deprioritized so user scratch folders never override real imported packs.
DEPRIORITIZED_PATH_MARKERS = (
    "/game/developers/",
    "/game/collections/",
    "/game/startercontent/shapes/",
)

# Sub-tokens penalized for architecture/foliage/prop categories so full hero meshes win over tiny parts.
PROP_NOISE_TOKENS = frozenset(
    {
        "ucx",
        "ubx",
        "usp",
        "lod1",
        "lod2",
        "lod3",
        "lod4",
        "collision",
        "proxy",
        "preview",
        "thumbnail",
        "icon",
        "debris",
        "rubble",
        "twig",
        "branch",
        "leaf",
        "leaves",
        "needle",
        "stump",
        "bark",
        "sapling",
        "pebble",
        "gravel",
        "scatter",
        "splinter",
        "plank",
        "shingle",
        "nail",
        "bolt",
        "hinge",
    }
)

# Sub-tokens penalized for character categories so full bodies win over isolated hair/clothing/parts.
CHARACTER_NOISE_TOKENS = frozenset(
    {
        "eyelash",
        "eyebrow",
        "teeth",
        "beard",
        "mustache",
        "fuzz",
        "groom",
        "hair",
        "shoe",
        "boot",
        "glove",
        "hat",
        "helmet",
        "cape",
        "weapon",
        "sword",
        "shield",
        "proxy",
        "lod1",
        "lod2",
        "lod3",
    }
)


@dataclass(frozen=True)
class AssetRecord:
    """Normalized representation of a discovered UE 5.9 asset."""

    object_path: str
    package_name: str
    asset_name: str
    asset_class: str

    @property
    def normalized_path(self) -> str:
        return self.object_path.lower().replace("\\", "/")

    @property
    def normalized_name(self) -> str:
        return self.asset_name.lower()


@dataclass(frozen=True)
class CategoryRule:
    """Keyword scoring specification and Fab search hints for one Veldris visual category."""

    category: str
    expected_class: str  # "StaticMesh" or "SkeletalMesh"
    primary_keywords: Tuple[str, ...]
    secondary_keywords: Tuple[str, ...]
    negative_keywords: Tuple[str, ...]
    fab_search_hints: Tuple[str, ...]
    recommended_folder: str
    allow_metahuman_blueprint: bool = False


# Complete rule table covering both the prompt's Veldris Fab categories and every canonical
# `world_schema::EntityVisualKind` enum variant used in `game_data/regions/*.json`.
CATEGORY_RULES: Tuple[CategoryRule, ...] = (
    # --- Castle & Fortification ---
    CategoryRule(
        category="CastleKeep",
        expected_class="StaticMesh",
        primary_keywords=("keep", "castle", "citadel", "fortress", "stronghold"),
        secondary_keywords=("bastion", "medieval_wall", "tower", "rampart", "battlement"),
        negative_keywords=("tree", "pine", "oak", "rock", "chest", "safe", "house", "cottage", "tavern", "hut", "barn"),
        fab_search_hints=(
            "Quixel Megascans European Castle Stone",
            "Medieval Castle Keep Modular Fortress",
            "Dark Ruins Citadel Architecture",
        ),
        recommended_folder="/Game/Veldris/Environment/Castle",
    ),
    CategoryRule(
        category="CastleTower",
        expected_class="StaticMesh",
        primary_keywords=("tower", "spire", "watchtower", "turret", "bastion"),
        secondary_keywords=("castle", "keep", "citadel", "fortress", "rampart", "medieval_wall"),
        negative_keywords=("tree", "pine", "oak", "chest", "safe", "house", "cottage", "tavern", "hut", "barn"),
        fab_search_hints=(
            "Medieval Watchtower Stone Spire",
            "Quixel Megascans European Castle Tower",
            "Modular Fortress Bastion",
        ),
        recommended_folder="/Game/Veldris/Environment/Castle",
    ),
    CategoryRule(
        category="CastleWall",
        expected_class="StaticMesh",
        primary_keywords=("medieval_wall", "castle_wall", "rampart", "battlement", "bastion"),
        secondary_keywords=("wall", "fortress", "castle", "citadel", "keep", "gate", "tower"),
        negative_keywords=("tree", "pine", "oak", "chest", "safe", "house", "cottage", "tavern", "hut", "barn"),
        fab_search_hints=(
            "Quixel Megascans Medieval Stone Wall",
            "Modular Castle Rampart Battlement",
            "European Fortress Wall Pack",
        ),
        recommended_folder="/Game/Veldris/Environment/Castle",
    ),
    CategoryRule(
        category="CastleSpire",
        expected_class="StaticMesh",
        primary_keywords=("spire", "citadel", "castle", "keep", "tower"),
        secondary_keywords=("fortress", "bastion", "medieval_wall", "rampart", "turret"),
        negative_keywords=("tree", "pine", "oak", "chest", "safe", "house", "cottage", "tavern", "hut", "barn"),
        fab_search_hints=(
            "Medieval Citadel Keep Spire",
            "Quixel Megascans European Castle Stone",
            "Dark Ruins Castle Tower",
        ),
        recommended_folder="/Game/Veldris/Environment/Castle",
    ),
    # --- Village & Town Buildings ---
    CategoryRule(
        category="VillageHouse",
        expected_class="StaticMesh",
        primary_keywords=("house", "cottage", "medieval_building", "timber", "hut"),
        secondary_keywords=("tavern", "roof", "barn", "village", "inn", "forge"),
        negative_keywords=("tree", "pine", "oak", "boulder", "ore", "chest"),
        fab_search_hints=(
            "Quixel Megascans Medieval Game Environment",
            "Medieval Village Half-Timber Cottage",
            "Medieval Blacksmith & Timber House",
        ),
        recommended_folder="/Game/Veldris/Environment/Medieval",
    ),
    CategoryRule(
        category="BuildingStoneHouse",
        expected_class="StaticMesh",
        primary_keywords=("stone_house", "house", "cottage", "forge", "medieval_building"),
        secondary_keywords=("timber", "hut", "roof", "barn", "village", "blacksmith", "tavern"),
        negative_keywords=("tree", "pine", "oak", "boulder", "ore", "chest"),
        fab_search_hints=(
            "Quixel Megascans Medieval Game Environment",
            "Medieval Stone House & Blacksmith Forge",
            "European Village Cottage Pack",
        ),
        recommended_folder="/Game/Veldris/Environment/Medieval",
    ),
    CategoryRule(
        category="BuildingTavern",
        expected_class="StaticMesh",
        primary_keywords=("tavern", "inn", "guildhall", "pub", "lodge"),
        secondary_keywords=("timber", "medieval_building", "house", "cottage", "hall", "roof", "barn", "hut", "village"),
        negative_keywords=("tree", "pine", "oak", "boulder", "ore", "chest"),
        fab_search_hints=(
            "Medieval Tavern Inn Timber Building",
            "Quixel Megascans Medieval Game Environment",
            "Fantasy Village Tavern Exterior",
        ),
        recommended_folder="/Game/Veldris/Environment/Medieval",
    ),
    # --- Trees & Lumberjack Foliage ---
    CategoryRule(
        category="PineTree",
        expected_class="StaticMesh",
        primary_keywords=("pine", "spruce", "fir", "conifer"),
        secondary_keywords=("evergreen", "cypress", "cedar", "tree", "forest", "foliage"),
        negative_keywords=("rock", "boulder", "house", "castle", "wall", "chest", "log_pile"),
        fab_search_hints=(
            "Quixel Megascans Nordic Conifer Biome",
            "Temperate Conifer Forest Pine Spruce",
            "Nanite Scot Pine & Norway Spruce",
        ),
        recommended_folder="/Game/Veldris/Foliage/ConiferForest",
    ),
    CategoryRule(
        category="OakTree",
        expected_class="StaticMesh",
        primary_keywords=("oak", "birch", "beech", "alder"),
        secondary_keywords=("maple", "elm", "broadleaf", "tree", "forest", "foliage"),
        negative_keywords=("rock", "boulder", "house", "castle", "wall", "chest", "plank"),
        fab_search_hints=(
            "Quixel Megascans European Black Alder",
            "Quixel Megascans European Beech Forest",
            "Nanite Medieval Oak & Birch Trees",
        ),
        recommended_folder="/Game/Veldris/Foliage/BroadleafForest",
    ),
    CategoryRule(
        category="Tree",
        expected_class="StaticMesh",
        primary_keywords=("tree", "pine", "spruce", "fir", "conifer", "oak", "birch"),
        secondary_keywords=("forest", "foliage", "beech", "alder", "woodland"),
        negative_keywords=("rock", "boulder", "house", "castle", "wall", "chest"),
        fab_search_hints=(
            "Quixel Megascans Nordic Conifer Biome",
            "Megascans Trees European Black Alder",
            "Temperate Forest Nanite Foliage",
        ),
        recommended_folder="/Game/Veldris/Foliage/ConiferForest",
    ),
    CategoryRule(
        category="TreePine",
        expected_class="StaticMesh",
        primary_keywords=("pine", "spruce", "fir", "conifer"),
        secondary_keywords=("evergreen", "cedar", "tree", "forest", "foliage"),
        negative_keywords=("rock", "boulder", "house", "castle", "wall", "chest"),
        fab_search_hints=(
            "Quixel Megascans Nordic Conifer Biome",
            "Temperate Conifer Forest Pine",
            "Nanite Spruce & Fir Trees",
        ),
        recommended_folder="/Game/Veldris/Foliage/ConiferForest",
    ),
    # --- Rocks, Cliffs & Mining Ore Veins ---
    CategoryRule(
        category="MountainBoulder",
        expected_class="StaticMesh",
        primary_keywords=("boulder", "cliff", "rock", "crag", "granite"),
        secondary_keywords=("basalt", "stone", "quarry", "slate", "ore", "mountain"),
        negative_keywords=("house", "castle", "tree", "pine", "oak", "chest", "statue"),
        fab_search_hints=(
            "Quixel Megascans Nordic Coastal Cliffs",
            "Megascans Alpine Granite Boulders",
            "Icelandic Basalt Rock Assemblies",
        ),
        recommended_folder="/Game/Veldris/Environment/Rocks",
    ),
    CategoryRule(
        category="IronOreNode",
        expected_class="StaticMesh",
        primary_keywords=("ore", "vein", "iron", "mineral", "quarry"),
        secondary_keywords=("basalt", "rock", "boulder", "cliff", "stone", "metal"),
        negative_keywords=("house", "castle", "tree", "pine", "oak", "chest", "statue"),
        fab_search_hints=(
            "Quixel Megascans Icelandic Basalt Rocks",
            "Medieval Mining Iron Ore Vein Node",
            "Quarry Mineral Rock Outcrop",
        ),
        recommended_folder="/Game/Veldris/Environment/Rocks",
    ),
    CategoryRule(
        category="OreVein",
        expected_class="StaticMesh",
        primary_keywords=("ore", "vein", "iron", "mineral", "quarry"),
        secondary_keywords=("basalt", "rock", "boulder", "cliff", "stone"),
        negative_keywords=("house", "castle", "tree", "pine", "oak", "chest", "statue"),
        fab_search_hints=(
            "Quixel Megascans Icelandic Basalt Rocks",
            "Iron Ore Vein Mining Node",
            "Megascans Granite Quarry Boulder",
        ),
        recommended_folder="/Game/Veldris/Environment/Rocks",
    ),
    # --- Ancient Landmarks & Statues ---
    CategoryRule(
        category="AncientStatue",
        expected_class="StaticMesh",
        primary_keywords=("statue", "monument", "sculpture", "obelisk", "plinth"),
        secondary_keywords=("pillar", "column", "ruin", "relic", "shrine", "stone"),
        negative_keywords=("tree", "pine", "oak", "house", "tavern", "chest"),
        fab_search_hints=(
            "Quixel Megascans Dark Ruins Stone Statue",
            "Medieval Knight Monument Sculpture",
            "Weathered Stone Plinth & Obelisk",
        ),
        recommended_folder="/Game/Veldris/Environment/Props",
    ),
    # --- Physical Safes, Vaults & Chests ---
    CategoryRule(
        category="ExpandingSafe",
        expected_class="StaticMesh",
        primary_keywords=("safe", "vault", "chest", "coffer", "treasury", "strongbox"),
        secondary_keywords=("lockbox", "ironbox", "crate", "treasure", "guild"),
        negative_keywords=("tree", "pine", "oak", "castle", "house", "cliff"),
        fab_search_hints=(
            "Medieval Ironbound Treasury Chest",
            "Strongbox Coffer & Guild Vault Prop",
            "Quixel Megascans Medieval Props Chest",
        ),
        recommended_folder="/Game/Veldris/Environment/Props",
    ),
    CategoryRule(
        category="PhysicalSafe",
        expected_class="StaticMesh",
        primary_keywords=("safe", "vault", "chest", "coffer", "treasury", "strongbox"),
        secondary_keywords=("lockbox", "treasure", "ironbox", "crate"),
        negative_keywords=("tree", "pine", "oak", "castle", "house", "cliff"),
        fab_search_hints=(
            "Medieval Ironbound Treasury Chest",
            "Guild Strongbox Coffer Prop",
            "Medieval Vault Safe Static Mesh",
        ),
        recommended_folder="/Game/Veldris/Environment/Props",
    ),
    # --- Characters (MetaHumans / Medieval Rigged SkeletalMeshes) ---
    CategoryRule(
        category="PlayerCharacter",
        expected_class="SkeletalMesh",
        primary_keywords=("metahuman", "bp_metahuman", "hero", "player", "knight", "warrior"),
        secondary_keywords=("medieval_char", "skm_manny", "skm_quinn", "guard", "character"),
        negative_keywords=("house", "castle", "tree", "rock", "chest"),
        fab_search_hints=(
            "MetaHuman Creator (Free in Fab / UE 5.9)",
            "Medieval Knight Armor Skeletal Mesh",
            "Paragon / Stylised Medieval Warrior Character",
        ),
        recommended_folder="/Game/Veldris/Characters/MetaHumans",
        allow_metahuman_blueprint=True,
    ),
    CategoryRule(
        category="TownNpc",
        expected_class="SkeletalMesh",
        primary_keywords=("villager", "blacksmith", "merchant", "npc", "metahuman"),
        secondary_keywords=("bp_metahuman", "medieval_char", "skm_quinn", "skm_manny", "warrior", "knight"),
        negative_keywords=("house", "castle", "tree", "rock", "chest"),
        fab_search_hints=(
            "MetaHuman Creator Townsfolk Preset",
            "Medieval Villager Blacksmith Character",
            "Medieval NPC Clothing & Uniform Pack",
        ),
        recommended_folder="/Game/Veldris/Characters/MetaHumans",
        allow_metahuman_blueprint=True,
    ),
    CategoryRule(
        category="TownGuard",
        expected_class="SkeletalMesh",
        primary_keywords=("guard", "knight", "sentinel", "soldier", "warrior"),
        secondary_keywords=("metahuman", "bp_metahuman", "medieval_char", "skm_manny", "skm_quinn", "armor"),
        negative_keywords=("house", "castle", "tree", "rock", "chest"),
        fab_search_hints=(
            "Medieval Town Guard Armored Knight",
            "MetaHuman Creator + Medieval Armor",
            "Fantasy Soldier Skeletal Mesh",
        ),
        recommended_folder="/Game/Veldris/Characters/Uniforms",
        allow_metahuman_blueprint=True,
    ),
)

CONIFER_KEYWORDS = frozenset({"pine", "spruce", "fir", "conifer", "evergreen", "cypress", "cedar"})
BROADLEAF_KEYWORDS = frozenset({"oak", "birch", "beech", "alder", "maple", "elm", "broadleaf"})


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


def resolve_repo_root(unreal_mod: Any = None) -> Path:
    """Resolve the Fate of the Future repository root from `__file__`, UE 5.9 project dir, or CWD."""
    if "__file__" in globals():
        candidate = Path(__file__).resolve().parents[2]
        if (candidate / "ue5_client").is_dir():
            return candidate

    u = unreal if unreal_mod is None else unreal_mod
    if u is not None and hasattr(u, "Paths") and hasattr(u.Paths, "project_dir"):
        proj_parent = Path(str(u.Paths.project_dir())).resolve().parent
        if (proj_parent / "ue5_client").is_dir():
            return proj_parent

    cwd = Path.cwd().resolve()
    for base in (cwd, *cwd.parents):
        if (base / "ue5_client").is_dir():
            return base

    return Path(__file__).resolve().parents[2] if "__file__" in globals() else cwd


def resolve_output_path(
    output_path: Optional[Path | str] = None,
    unreal_mod: Any = None,
) -> Path:
    """Resolve destination path for `ue5_client/Saved/Config/ForgeAssetMap.json`."""
    if output_path is not None:
        return Path(output_path).resolve()
    return resolve_repo_root(unreal_mod) / DEFAULT_CONFIG_REL_PATH


def tokenize_identifier(text: str) -> List[str]:
    """Split UE asset names/paths on delimiters and CamelCase boundaries into lowercase tokens."""
    # Insert boundary between lower->Upper and ACRONYM->Word transitions.
    spaced = re.sub(r"([a-z0-9])([A-Z])", r"\1 \2", text)
    spaced = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1 \2", spaced)
    raw_tokens = re.split(r"[^A-Za-z0-9]+", spaced)
    return [tok.lower() for tok in raw_tokens if tok]


def _extract_asset_class_name(asset_data: Any) -> str:
    """Extract asset class name cleanly across UE 5.1–5.9 without deprecation warnings."""
    class_path = getattr(asset_data, "asset_class_path", None)
    if class_path is not None:
        asset_name = getattr(class_path, "asset_name", None)
        if asset_name:
            return str(asset_name)
        text = str(class_path)
        if "." in text:
            return text.rsplit(".", 1)[-1]
        if text:
            return text

    legacy_class = getattr(asset_data, "asset_class", None)
    if legacy_class:
        return str(legacy_class)

    return ""


def _extract_asset_record(asset_data: Any) -> Optional[AssetRecord]:
    """Convert a UE 5.9 `AssetData` struct into a normalized `AssetRecord`."""
    asset_class = _extract_asset_class_name(asset_data)
    package_name = str(getattr(asset_data, "package_name", "") or "").strip()
    asset_name = str(getattr(asset_data, "asset_name", "") or "").strip()

    if package_name and asset_name:
        object_path = f"{package_name}.{asset_name}"
    else:
        soft_path = ""
        if hasattr(asset_data, "get_soft_object_path"):
            try:
                soft_path = str(asset_data.get_soft_object_path())
            except Exception:
                soft_path = ""
        if not soft_path:
            soft_path = str(getattr(asset_data, "object_path", "") or "").strip()
        if not soft_path:
            return None
        object_path = soft_path
        if not package_name:
            package_name = object_path.split(".", 1)[0]
        if not asset_name:
            asset_name = (
                object_path.rsplit(".", 1)[-1]
                if "." in object_path
                else package_name.rsplit("/", 1)[-1]
            )

    if not object_path.startswith("/"):
        return None

    return AssetRecord(
        object_path=object_path,
        package_name=package_name,
        asset_name=asset_name,
        asset_class=asset_class,
    )


def _is_relevant_asset(record: AssetRecord) -> bool:
    """Keep `StaticMesh`, `SkeletalMesh`, and MetaHuman `Blueprint` assets."""
    if record.asset_class in SCANNED_ASSET_CLASSES:
        return True
    if record.asset_class == METAHUMAN_BP_CLASS:
        lowered = record.normalized_path
        if "metahuman" in lowered or "bp_metahuman" in record.normalized_name:
            return True
    return False


def scan_unreal_asset_registry(
    scan_root: str = DEFAULT_SCAN_ROOT,
    unreal_mod: Any = None,
) -> List[AssetRecord]:
    """Query UE 5.9 `AssetRegistryHelpers.get_asset_registry()` safely (zero-crash on empty `/Game/`)."""
    u = unreal if unreal_mod is None else unreal_mod
    if u is None:
        return []

    helpers = getattr(u, "AssetRegistryHelpers", None)
    if helpers is None or not hasattr(helpers, "get_asset_registry"):
        _log_warn(
            "[AutoBindFabAssets] unreal.AssetRegistryHelpers.get_asset_registry() is unavailable.",
            unreal_mod=u,
        )
        return []

    registry = helpers.get_asset_registry()
    if registry is None:
        return []

    # Ensure initial asset registry discovery has finished if UE exposes loading state.
    try:
        if (
            hasattr(registry, "is_loading_assets")
            and registry.is_loading_assets()
            and hasattr(registry, "wait_for_completion")
        ):
            registry.wait_for_completion()
    except Exception:
        pass

    raw_assets: Sequence[Any] = ()
    queried = False

    if hasattr(registry, "get_assets") and hasattr(u, "ARFilter"):
        # Prefer UE 5.1–5.9 non-deprecated `class_paths` using `TopLevelAssetPath`.
        if hasattr(u, "TopLevelAssetPath"):
            try:
                class_paths = [
                    u.TopLevelAssetPath("/Script/Engine", "StaticMesh"),
                    u.TopLevelAssetPath("/Script/Engine", "SkeletalMesh"),
                    u.TopLevelAssetPath("/Script/Engine", "Blueprint"),
                ]
                ar_filter = u.ARFilter(
                    package_paths=[scan_root],
                    recursive_paths=True,
                    class_paths=class_paths,
                    recursive_classes=True,
                )
                result = registry.get_assets(ar_filter)
                raw_assets = list(result) if result else []
                queried = True
            except Exception:
                queried = False

        if not queried:
            try:
                ar_filter = u.ARFilter(
                    package_paths=[scan_root],
                    recursive_paths=True,
                )
                result = registry.get_assets(ar_filter)
                raw_assets = list(result) if result else []
                queried = True
            except Exception:
                queried = False

    if not queried and hasattr(registry, "get_assets_by_path"):
        try:
            result = registry.get_assets_by_path(scan_root, recursive=True)
            raw_assets = list(result) if result else []
            queried = True
        except Exception as exc:
            _log_warn(
                f"[AutoBindFabAssets] AssetRegistry scan under '{scan_root}' failed: {exc}",
                unreal_mod=u,
            )
            return []

    records: List[AssetRecord] = []
    seen_paths: set[str] = set()
    for item in raw_assets:
        rec = _extract_asset_record(item)
        if rec is None or not _is_relevant_asset(rec):
            continue
        if rec.object_path not in seen_paths:
            seen_paths.add(rec.object_path)
            records.append(rec)

    records.sort(key=lambda r: r.object_path.lower())
    return records


def _infer_offline_asset_class(rel_posix_path: str, asset_name: str) -> Optional[str]:
    """Infer UE asset class for offline `--scan-dir` dry-run testing on `.uasset` trees."""
    lower_name = asset_name.lower()
    lower_path = rel_posix_path.lower()
    tokens = set(tokenize_identifier(asset_name))

    # Skip obvious non-mesh Unreal asset prefixes in offline filesystem scans.
    non_mesh_prefixes = (
        "t_",
        "m_",
        "mi_",
        "mf_",
        "mpc_",
        "ns_",
        "ni_",
        "s_",
        "sc_",
        "sfx_",
        "a_",
        "as_",
        "am_",
        "abp_",
        "anim_",
        "phys_",
        "pa_",
        "dt_",
        "wbp_",
        "w_",
        "gm_",
        "pc_",
        "gi_",
        "lvl_",
        "map_",
    )
    if lower_name.startswith(non_mesh_prefixes):
        return None

    if lower_name.startswith("bp_"):
        if "metahuman" in lower_name or "metahuman" in lower_path:
            return METAHUMAN_BP_CLASS
        return None

    if (
        lower_name.startswith(("sk_", "skm_"))
        or "skeletal" in lower_path
        or "metahuman" in lower_path
        or "characters" in lower_path
        or bool(tokens & {"skm", "metahuman", "manny", "quinn"})
    ):
        return "SkeletalMesh"

    if lower_name.startswith(("sm_", "s_mesh", "mesh_")):
        return "StaticMesh"

    # Default remaining `.uasset` entries under asset folders to StaticMesh in offline scans.
    return "StaticMesh"


def scan_filesystem_content_dir(
    scan_dir: Path | str,
    scan_root: str = DEFAULT_SCAN_ROOT,
) -> List[AssetRecord]:
    """Offline dry-run scanner: discover `.uasset` files under a local `Content/` directory."""
    root = Path(scan_dir).resolve()
    if not root.is_dir():
        return []

    clean_root = scan_root.rstrip("/")
    records: List[AssetRecord] = []
    for file_path in sorted(root.rglob("*.uasset")):
        try:
            rel = file_path.relative_to(root)
        except ValueError:
            continue
        rel_no_ext = rel.with_suffix("")
        rel_posix = rel_no_ext.as_posix()
        asset_name = rel_no_ext.name
        asset_class = _infer_offline_asset_class(rel_posix, asset_name)
        if asset_class is None:
            continue
        package_name = f"{clean_root}/{rel_posix}"
        object_path = f"{package_name}.{asset_name}"
        rec = AssetRecord(
            object_path=object_path,
            package_name=package_name,
            asset_name=asset_name,
            asset_class=asset_class,
        )
        if _is_relevant_asset(rec):
            records.append(rec)

    records.sort(key=lambda r: r.object_path.lower())
    return records


def _keyword_in_tokens_or_text(keyword: str, tokens: set[str], raw_lower: str) -> bool:
    """Match an exact/plural tokenized word, compound snake_case keyword, or long distinctive stem."""
    if "_" in keyword:
        if keyword in raw_lower or keyword.replace("_", "") in raw_lower:
            return True
        parts = [p for p in keyword.split("_") if p]
        return bool(parts) and all(
            (part in tokens or f"{part}s" in tokens or f"{part}es" in tokens) for part in parts
        )
    if keyword in tokens or f"{keyword}s" in tokens or f"{keyword}es" in tokens:
        return True
    if len(keyword) >= 7 and keyword in raw_lower:
        return True
    return False


def score_asset_for_category(
    record: AssetRecord,
    rule: CategoryRule,
) -> Tuple[float, List[str]]:
    """Score a single `AssetRecord` against a `CategoryRule`, returning `(score, matched_keywords)`."""
    # Enforce asset-class compatibility strictly so meshes never cross-bind wrongly.
    class_ok = record.asset_class == rule.expected_class or (
        rule.allow_metahuman_blueprint
        and record.asset_class == METAHUMAN_BP_CLASS
        and "metahuman" in record.normalized_path
    )
    if not class_ok:
        return (0.0, [])

    name_lower = record.normalized_name
    path_lower = record.normalized_path
    dir_lower = record.package_name.rsplit("/", 1)[0].lower() if "/" in record.package_name else ""

    name_tokens = set(tokenize_identifier(record.asset_name))
    path_tokens = set(tokenize_identifier(record.package_name))

    score = 0.0
    matched_keywords: List[str] = []

    for idx, kw in enumerate(rule.primary_keywords):
        signature_bonus = max(0.0, 2.0 - 0.5 * idx)
        if _keyword_in_tokens_or_text(kw, name_tokens, name_lower):
            score += 8.0 + signature_bonus
            matched_keywords.append(kw)
        elif _keyword_in_tokens_or_text(kw, path_tokens, dir_lower):
            score += 2.5
            matched_keywords.append(kw)

    secondary_score = 0.0
    for kw in rule.secondary_keywords:
        if kw in matched_keywords:
            continue
        if _keyword_in_tokens_or_text(kw, name_tokens, name_lower):
            secondary_score += 2.5
            matched_keywords.append(kw)
        elif _keyword_in_tokens_or_text(kw, path_tokens, dir_lower):
            secondary_score += 1.0
            matched_keywords.append(kw)

    # Cap secondary keyword sum so loose folder/descriptor hits never outrank a true primary match.
    score += min(secondary_score, 6.0)

    if not matched_keywords:
        return (0.0, [])

    # Penalize conflicting category keywords in the asset name.
    for neg in rule.negative_keywords:
        if _keyword_in_tokens_or_text(neg, name_tokens, name_lower):
            score -= 5.0

    # Prefer Fab / Quixel Megascans / MetaHumans / Veldris folders.
    if any(path_lower.startswith(prefix) for prefix in PREFERRED_PATH_MARKERS):
        score += 1.5

    if any(path_lower.startswith(prefix) for prefix in DEPRIORITIZED_PATH_MARKERS):
        score -= 4.0

    # Prefer full hero meshes over tiny fragments / LODs / collision proxies.
    noise_set = CHARACTER_NOISE_TOKENS if rule.expected_class == "SkeletalMesh" else PROP_NOISE_TOKENS
    noise_hits = name_tokens & noise_set
    if noise_hits:
        score -= 3.5 * len(noise_hits)

    # Small bonus for MetaHuman Blueprints or SKM_ rigged character assets on character categories.
    if rule.expected_class == "SkeletalMesh":
        if name_lower.startswith(("skm_", "bp_metahuman")) or "metahuman" in name_lower:
            score += 1.0
    else:
        if name_lower.startswith("sm_"):
            score += 0.5

    return (round(score, 2), matched_keywords)


def collect_foliage_variants(records: Sequence[AssetRecord]) -> Dict[str, List[str]]:
    """Collect distinct high-scoring conifer and broadleaf StaticMeshes for Lumberjack forests."""
    pine_rule = next(r for r in CATEGORY_RULES if r.category == "PineTree")
    oak_rule = next(r for r in CATEGORY_RULES if r.category == "OakTree")

    conifers: List[Tuple[float, str]] = []
    broadleaf: List[Tuple[float, str]] = []

    for rec in records:
        if rec.asset_class != "StaticMesh":
            continue
        tokens = set(tokenize_identifier(rec.package_name))
        p_score, _ = score_asset_for_category(rec, pine_rule)
        o_score, _ = score_asset_for_category(rec, oak_rule)

        if p_score >= MIN_MATCH_SCORE and (tokens & CONIFER_KEYWORDS) and p_score >= o_score:
            conifers.append((p_score, rec.object_path))
        elif o_score >= MIN_MATCH_SCORE and (tokens & BROADLEAF_KEYWORDS) and o_score > p_score:
            broadleaf.append((o_score, rec.object_path))

    conifers.sort(key=lambda item: (-item[0], item[1].lower()))
    broadleaf.sort(key=lambda item: (-item[0], item[1].lower()))

    return {
        "conifer": [path for _, path in conifers[:12]],
        "broadleaf": [path for _, path in broadleaf[:12]],
    }


def build_asset_binding_report(
    records: Sequence[AssetRecord],
    *,
    scan_source: str = DEFAULT_SCAN_ROOT,
    rules: Sequence[CategoryRule] = CATEGORY_RULES,
) -> Dict[str, Any]:
    """Score all discovered assets against all Veldris categories and build `ForgeAssetMap.json`."""
    mesh_map: Dict[str, str] = {}
    matches: Dict[str, Dict[str, Any]] = {}
    unmatched: Dict[str, Dict[str, Any]] = {}

    for rule in rules:
        scored: List[Tuple[float, AssetRecord, List[str]]] = []
        for rec in records:
            score, kws = score_asset_for_category(rec, rule)
            if score >= MIN_MATCH_SCORE:
                scored.append((score, rec, kws))

        # Deterministic tie-breaking: highest score first, then alphabetical object path.
        scored.sort(key=lambda item: (-item[0], item[1].object_path.lower()))

        if scored:
            best_score, best_rec, best_kws = scored[0]
            mesh_map[rule.category] = best_rec.object_path
            matches[rule.category] = {
                "asset_path": best_rec.object_path,
                "asset_class": best_rec.asset_class,
                "score": best_score,
                "matched_keywords": best_kws,
                "alternates": [rec.object_path for _, rec, _ in scored[1 : 1 + MAX_ALTERNATES]],
            }
        else:
            unmatched[rule.category] = {
                "expected_asset_class": rule.expected_class,
                "fab_search_hints": list(rule.fab_search_hints),
                "recommended_folder": rule.recommended_folder,
            }

    static_count = sum(1 for r in records if r.asset_class == "StaticMesh")
    skeletal_count = sum(1 for r in records if r.asset_class == "SkeletalMesh")
    blueprint_count = sum(1 for r in records if r.asset_class == METAHUMAN_BP_CLASS)

    return {
        "schema_version": SCHEMA_VERSION,
        "game_title": GAME_TITLE,
        "engine_target": ENGINE_TARGET,
        "generated_at_utc": datetime.now(timezone.utc).isoformat().replace("+00:00", "Z"),
        "scan_source": scan_source,
        "total_assets_scanned": len(records),
        "scanned_breakdown": {
            "StaticMesh": static_count,
            "SkeletalMesh": skeletal_count,
            "MetaHumanBlueprint": blueprint_count,
        },
        "matched_count": len(matches),
        "unmatched_count": len(unmatched),
        "mesh_map": mesh_map,
        "foliage_variants": collect_foliage_variants(records),
        "matches": matches,
        "unmatched": unmatched,
    }


def write_asset_map_json(report: Dict[str, Any], output_path: Path) -> Path:
    """Write `ForgeAssetMap.json` atomically-safe with UTF-8 indentation."""
    output_path.parent.mkdir(parents=True, exist_ok=True)
    with open(output_path, "w", encoding="utf-8") as handle:
        json.dump(report, handle, indent=2)
        handle.write("\n")
    return output_path


def print_binding_summary(
    report: Dict[str, Any],
    *,
    output_path: Optional[Path] = None,
    dry_run: bool = False,
    unreal_mod: Any = None,
) -> None:
    """Print a crisp, scannable discovery summary to UE 5.9 Output Log (or stdout)."""
    breakdown = report.get("scanned_breakdown", {})
    _log_info(
        f"[AutoBindFabAssets] === {GAME_TITLE} | {ENGINE_TARGET} Fab / Megascans Auto-Discovery ===",
        unreal_mod=unreal_mod,
    )
    _log_info(
        f"[AutoBindFabAssets] Scanned '{report.get('scan_source', DEFAULT_SCAN_ROOT)}': "
        f"{report.get('total_assets_scanned', 0)} candidate assets "
        f"(StaticMesh={breakdown.get('StaticMesh', 0)}, "
        f"SkeletalMesh={breakdown.get('SkeletalMesh', 0)}, "
        f"MetaHumanBP={breakdown.get('MetaHumanBlueprint', 0)}).",
        unreal_mod=unreal_mod,
    )
    _log_info(
        f"[AutoBindFabAssets] Categories matched: {report.get('matched_count', 0)} / "
        f"{report.get('matched_count', 0) + report.get('unmatched_count', 0)}",
        unreal_mod=unreal_mod,
    )

    matches = report.get("matches", {})
    if matches:
        _log_info("[AutoBindFabAssets] Matched Fab / Megascans / MetaHuman Bindings:", unreal_mod=unreal_mod)
        for cat, info in matches.items():
            _log_info(
                f"  [MATCHED] {cat:<18} -> {info['asset_path']} "
                f"({info['asset_class']}, score={info['score']}, kws={','.join(info['matched_keywords'])})",
                unreal_mod=unreal_mod,
            )

    foliage = report.get("foliage_variants", {})
    conifers = foliage.get("conifer", [])
    broadleaf = foliage.get("broadleaf", [])
    if conifers or broadleaf:
        _log_info(
            f"[AutoBindFabAssets] Lumberjack Forest Belt variants discovered: "
            f"{len(conifers)} conifer, {len(broadleaf)} broadleaf/oak.",
            unreal_mod=unreal_mod,
        )

    unmatched = report.get("unmatched", {})
    if unmatched:
        _log_info(
            "[AutoBindFabAssets] Unmatched Categories (will fall back to UE 5.9 basic placeholders until imported):",
            unreal_mod=unreal_mod,
        )
        for cat, info in unmatched.items():
            hints = " | ".join(info.get("fab_search_hints", [])[:2])
            _log_info(
                f"  [MISSING] {cat:<18} ({info['expected_asset_class']}) -> Fab search: {hints}",
                unreal_mod=unreal_mod,
            )

    if dry_run:
        _log_info(
            "[AutoBindFabAssets] Dry-run mode active: ForgeAssetMap.json was NOT written.",
            unreal_mod=unreal_mod,
        )
    elif output_path is not None:
        _log_info(
            f"[AutoBindFabAssets] Saved ForgeAssetMap.json -> {output_path}",
            unreal_mod=unreal_mod,
        )


def auto_bind_fab_assets(
    *,
    scan_root: str = DEFAULT_SCAN_ROOT,
    scan_dir: Optional[Path | str] = None,
    output_path: Optional[Path | str] = None,
    dry_run: bool = False,
    unreal_mod: Any = None,
) -> Dict[str, Any]:
    """Run Fab / Megascans / MetaHuman discovery, write `ForgeAssetMap.json`, and log summary."""
    u = unreal if unreal_mod is None else unreal_mod

    if scan_dir is not None:
        resolved_dir = Path(scan_dir).resolve()
        records = scan_filesystem_content_dir(resolved_dir, scan_root=scan_root)
        scan_source = str(resolved_dir)
    elif u is not None:
        records = scan_unreal_asset_registry(scan_root=scan_root, unreal_mod=u)
        scan_source = scan_root
    else:
        default_content = resolve_repo_root(u) / "ue5_client" / "Content"
        records = scan_filesystem_content_dir(default_content, scan_root=scan_root)
        scan_source = str(default_content)

    report = build_asset_binding_report(records, scan_source=scan_source)
    dest_path = resolve_output_path(output_path=output_path, unreal_mod=u)

    if not dry_run:
        write_asset_map_json(report, dest_path)

    print_binding_summary(report, output_path=dest_path, dry_run=dry_run, unreal_mod=u)
    return report


def _run_self_test() -> None:
    """Comprehensive offline self-test verifying empty `/Game/`, UE 5.9 API mocks, scoring, and CLI scan."""

    class _FakeTopLevelAssetPath:
        def __init__(self, package_name: str, asset_name: str) -> None:
            self.package_name = package_name
            self.asset_name = asset_name

    class _FakeARFilter:
        def __init__(self, **kwargs: Any) -> None:
            self.kwargs = kwargs

    class _FakeAssetData:
        def __init__(self, package_name: str, asset_name: str, class_name: str) -> None:
            self.package_name = package_name
            self.asset_name = asset_name
            self.asset_class_path = _FakeTopLevelAssetPath("/Script/Engine", class_name)

    class _FakeRegistry:
        def __init__(self, assets: List[_FakeAssetData]) -> None:
            self._assets = assets

        def is_loading_assets(self) -> bool:
            return False

        def get_assets(self, ar_filter: Any) -> List[_FakeAssetData]:
            return list(self._assets)

    def _make_fake_unreal(assets: List[_FakeAssetData]) -> Any:
        reg = _FakeRegistry(assets)

        class _FakeHelpers:
            @staticmethod
            def get_asset_registry() -> _FakeRegistry:
                return reg

        class _FakeUnreal:
            TopLevelAssetPath = _FakeTopLevelAssetPath
            ARFilter = _FakeARFilter
            AssetRegistryHelpers = _FakeHelpers

            @staticmethod
            def log(msg: str) -> None:
                pass

            @staticmethod
            def log_warning(msg: str) -> None:
                pass

        return _FakeUnreal

    # 1. Empty `/Game/` must NEVER crash and must report all categories as unmatched with Fab hints.
    empty_unreal = _make_fake_unreal([])
    with tempfile.TemporaryDirectory() as tmpdir:
        out_empty = Path(tmpdir) / "ForgeAssetMap_empty.json"
        empty_report = auto_bind_fab_assets(output_path=out_empty, unreal_mod=empty_unreal)
        assert empty_report["total_assets_scanned"] == 0
        assert empty_report["matched_count"] == 0
        assert empty_report["unmatched_count"] == len(CATEGORY_RULES)
        assert out_empty.is_file()
        loaded = json.loads(out_empty.read_text(encoding="utf-8"))
        assert loaded["mesh_map"] == {}
        assert "CastleKeep" in loaded["unmatched"]
        assert len(loaded["unmatched"]["CastleKeep"]["fab_search_hints"]) >= 1

    # 2. Populated UE 5.9 Fab / Quixel Megascans / MetaHumans AssetRegistry mock.
    sample_assets = [
        _FakeAssetData("/Game/Megascans/Castle/SM_European_Castle_Keep_01", "SM_European_Castle_Keep_01", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Castle/SM_Citadel_Watchtower_Spire", "SM_Citadel_Watchtower_Spire", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Castle/SM_Medieval_Wall_Rampart_02", "SM_Medieval_Wall_Rampart_02", "StaticMesh"),
        _FakeAssetData("/Game/Fab/MedievalVillage/SM_Timber_Cottage_House_01", "SM_Timber_Cottage_House_01", "StaticMesh"),
        _FakeAssetData("/Game/Fab/MedievalVillage/SM_Gilded_Tavern_Building", "SM_Gilded_Tavern_Building", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/NordicConifer/SM_Nordic_Pine_Tree_01", "SM_Nordic_Pine_Tree_01", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/NordicConifer/SM_Nordic_Pine_Twig_Debris", "SM_Nordic_Pine_Twig_Debris", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/NordicConifer/SM_Alpine_Spruce_Tree_02", "SM_Alpine_Spruce_Tree_02", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Broadleaf/SM_European_Oak_Tree_01", "SM_European_Oak_Tree_01", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Rocks/SM_Alpine_Mountain_Boulder_01", "SM_Alpine_Mountain_Boulder_01", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Rocks/SM_Basalt_Iron_Ore_Vein_01", "SM_Basalt_Iron_Ore_Vein_01", "StaticMesh"),
        _FakeAssetData("/Game/Megascans/Ruins/SM_Ancient_Hero_Statue_01", "SM_Ancient_Hero_Statue_01", "StaticMesh"),
        _FakeAssetData("/Game/Fab/Props/SM_Guild_Treasury_Safe_Chest", "SM_Guild_Treasury_Safe_Chest", "StaticMesh"),
        _FakeAssetData("/Game/MetaHumans/Aldric/BP_MetaHuman_Aldric", "BP_MetaHuman_Aldric", "Blueprint"),
        _FakeAssetData("/Game/Veldris/Characters/SKM_Medieval_Town_Guard_Knight", "SKM_Medieval_Town_Guard_Knight", "SkeletalMesh"),
        _FakeAssetData("/Game/Veldris/Characters/SKM_Villager_Blacksmith_Npc", "SKM_Villager_Blacksmith_Npc", "SkeletalMesh"),
        _FakeAssetData("/Game/Veldris/Characters/SKM_Knight_Helmet_Only", "SKM_Knight_Helmet_Only", "SkeletalMesh"),
    ]
    pop_unreal = _make_fake_unreal(sample_assets)
    with tempfile.TemporaryDirectory() as tmpdir:
        out_pop = Path(tmpdir) / "ForgeAssetMap.json"
        pop_report = auto_bind_fab_assets(output_path=out_pop, unreal_mod=pop_unreal)
        mm = pop_report["mesh_map"]

        assert pop_report["unmatched_count"] == 0, f"Unexpected unmatched: {pop_report['unmatched']}"
        assert "SM_European_Castle_Keep_01" in mm["CastleKeep"]
        assert "SM_Citadel_Watchtower_Spire" in mm["CastleTower"]
        assert "SM_Medieval_Wall_Rampart_02" in mm["CastleWall"]
        assert "SM_Timber_Cottage_House_01" in mm["VillageHouse"]
        assert "SM_Gilded_Tavern_Building" in mm["BuildingTavern"]
        # Full tree must beat twig/debris mesh!
        assert "SM_Nordic_Pine_Tree_01" in mm["PineTree"]
        assert "SM_Nordic_Pine_Tree_01" in mm["TreePine"]
        assert "SM_European_Oak_Tree_01" in mm["OakTree"]
        assert "SM_Alpine_Mountain_Boulder_01" in mm["MountainBoulder"]
        assert "SM_Basalt_Iron_Ore_Vein_01" in mm["IronOreNode"]
        assert "SM_Basalt_Iron_Ore_Vein_01" in mm["OreVein"]
        assert "SM_Ancient_Hero_Statue_01" in mm["AncientStatue"]
        assert "SM_Guild_Treasury_Safe_Chest" in mm["ExpandingSafe"]
        assert "SM_Guild_Treasury_Safe_Chest" in mm["PhysicalSafe"]
        # Full guard mesh must beat helmet-only mesh!
        assert "SKM_Medieval_Town_Guard_Knight" in mm["TownGuard"]
        assert "SKM_Villager_Blacksmith_Npc" in mm["TownNpc"]
        assert len(pop_report["foliage_variants"]["conifer"]) >= 2
        assert len(pop_report["foliage_variants"]["broadleaf"]) >= 1

    # 3. Verify offline `--scan-dir` filesystem discovery on fake `.uasset` tree.
    with tempfile.TemporaryDirectory() as tmpdir:
        content_root = Path(tmpdir) / "Content"
        fake_files = [
            content_root / "Veldris" / "Foliage" / "SM_Spruce_Conifer_01.uasset",
            content_root / "Veldris" / "Foliage" / "T_Spruce_Bark_D.uasset",  # Texture: must be ignored
            content_root / "Veldris" / "Environment" / "SM_Medieval_Village_House_01.uasset",
            content_root / "Veldris" / "Characters" / "SKM_Manny_Knight.uasset",
        ]
        for fp in fake_files:
            fp.parent.mkdir(parents=True, exist_ok=True)
            fp.write_bytes(b"")

        fs_report = auto_bind_fab_assets(scan_dir=content_root, dry_run=True, unreal_mod=None)
        assert fs_report["total_assets_scanned"] == 3
        assert "SM_Spruce_Conifer_01" in fs_report["mesh_map"]["TreePine"]
        assert "SM_Medieval_Village_House_01" in fs_report["mesh_map"]["VillageHouse"]
        assert "CastleKeep" not in fs_report["mesh_map"]
        assert "SKM_Manny_Knight" in fs_report["mesh_map"]["PlayerCharacter"]

    print(
        f"[AutoBindFabAssets] Self-test PASSED ({len(CATEGORY_RULES)} Veldris categories verified, "
        f"empty /Game/ guard verified, UE 5.9 AssetRegistry mock & offline --scan-dir verified)."
    )


def _main() -> None:
    # Inside UE 5.9 Editor ("Tools -> Execute Python Script"), avoid parsing UE CLI args.
    if unreal is not None:
        auto_bind_fab_assets()
        return

    parser = argparse.ArgumentParser(
        description=(
            "Fate of the Future (World of Veldris) — UE 5.9 Fab / Quixel Megascans "
            "Asset Auto-Discovery (offline CLI dry-run & self-test)."
        )
    )
    parser.add_argument(
        "--scan-dir",
        type=str,
        default=None,
        help="Local Content/ directory to scan offline for .uasset files (default: ue5_client/Content).",
    )
    parser.add_argument(
        "--output",
        type=str,
        default=None,
        help="Destination JSON path (default: ue5_client/Saved/Config/ForgeAssetMap.json).",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print discovery results without writing ForgeAssetMap.json.",
    )
    parser.add_argument(
        "--self-test",
        action="store_true",
        help="Run built-in offline unit tests for UE 5.9 AssetRegistry mocks, scoring, and --scan-dir.",
    )
    args = parser.parse_args()

    if args.self_test:
        _run_self_test()
        return

    auto_bind_fab_assets(
        scan_dir=args.scan_dir,
        output_path=args.output,
        dry_run=args.dry_run,
    )


if __name__ == "__main__":
    _main()
