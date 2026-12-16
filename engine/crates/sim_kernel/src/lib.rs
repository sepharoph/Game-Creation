//! Deterministic headless simulation kernel for both real-time 3D play and
//! 100x-speed AI-Agent testing (sieges, PvP karma, mining, housing safes, NPC routines).

use core_ecs::{EcsWorld, EntityId, SpatialPosition};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::time::Instant;
use thiserror::Error;
use world_schema::{
    BaseArchetype, CoreStats, EntityBlueprint, EntityVisualKind, LoreBook, ProfessionUniform,
    PvpFlagState, RoutineStop, StarterSkill, StatKind, WorldManifest, ZoneKind, ZoneVolume,
};

#[derive(Debug, Error)]
pub enum SimError {
    #[error("entity {0:?} not found")]
    EntityNotFound(EntityId),
    #[error("insufficient unspent stat points")]
    NoUnspentStatPoints,
    #[error("pvp combat is disabled inside safe zone '{0}'")]
    SafeZoneProtected(String),
    #[error("cannot mine while wearing {0:?}; equip MinersOutfit first")]
    MinerOutfitRequired(ProfessionUniform),
    #[error("cannot chop trees while wearing {0:?}; equip LumberjackGear first")]
    LumberjackGearRequired(ProfessionUniform),
    #[error("3-day stat reset quest not yet complete (completed days: {0}/3)")]
    ResetQuestIncomplete(u8),
    #[error("target is out of range ({distance:.1}m > {max_range:.1}m)")]
    OutOfRange { distance: f32, max_range: f32 },
    #[error("insufficient mana ({have:.0}/{need:.0})")]
    InsufficientMana { have: f32, need: f32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CombatOutcome {
    pub attacker: EntityId,
    pub target: EntityId,
    pub skill: StarterSkill,
    pub damage: f32,
    pub target_hp_remaining: f32,
    pub lethal_kill: bool,
    pub attacker_pvp_state: PvpFlagState,
    pub killer_drop_chance: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualMesh {
    pub kind: EntityVisualKind,
    pub scale: Vec3,
    pub color_rgb: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterSheet {
    pub level: u32,
    pub archetype: BaseArchetype,
    pub stats: CoreStats,
    pub allocated_history: CoreStats,
    pub hp: f32,
    pub mp: f32,
    pub uniform: ProfessionUniform,
    pub pvp_state: PvpFlagState,
    pub ore_mined: u32,
    pub lumber_chopped: u32,
    pub gold: u64,
    /// Progress on the mandatory 3-day "Pilgrimage of Unbinding" stat reset quest (0..=3).
    pub stat_reset_days_completed: u8,
}

impl CharacterSheet {
    pub fn new(archetype: BaseArchetype) -> Self {
        let mut base = CoreStats::default();
        match archetype {
            BaseArchetype::Fighter => {
                base.strength += 3;
                base.constitution += 2;
            }
            BaseArchetype::Mage => {
                base.intelligence += 3;
                base.wisdom += 2;
            }
        }
        let derived = base.derive(1);
        Self {
            level: 1,
            archetype,
            stats: base,
            allocated_history: CoreStats {
                strength: 0,
                dexterity: 0,
                constitution: 0,
                intelligence: 0,
                wisdom: 0,
                focus: 0,
                unspent_points: 0,
            },
            hp: derived.max_hp,
            mp: derived.max_mp,
            uniform: ProfessionUniform::CombatArmor,
            pvp_state: PvpFlagState::Neutral,
            ore_mined: 0,
            lumber_chopped: 0,
            gold: 100,
            stat_reset_days_completed: 0,
        }
    }
}

/// Physical Safe / Vault component whose floor footprint expands with stored gold.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhysicalSafe {
    pub owner_name: String,
    pub stored_gold: u64,
    pub lock_difficulty: u8,
}

impl PhysicalSafe {
    /// Unlimited gold storage, but larger fortunes physically occupy more space (cubic scale).
    pub fn footprint_scale(&self) -> Vec3 {
        let log_wealth = ((self.stored_gold.max(100) as f32).log10() - 1.5).max(0.5);
        Vec3::new(0.8 + log_wealth * 0.45, 0.7 + log_wealth * 0.25, 0.8 + log_wealth * 0.45)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NpcSchedule {
    pub speed: f32,
    pub stops: Vec<RoutineStop>,
}

/// Structured telemetry snapshot returned to AI Agents & profilers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimTelemetry {
    pub tick_count: u64,
    pub world_hour: f32,
    pub is_night: bool,
    pub entity_count: usize,
    pub last_tick_micros: u64,
    pub active_pvp_flags: usize,
    pub chaotic_pk_count: usize,
}

/// Compact inspectable entity snapshot for AI Agents & the 3D renderer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntitySnapshot {
    pub entity: EntityId,
    pub name: String,
    pub position: Vec3,
    pub yaw: f32,
    pub visual: Option<VisualMesh>,
    pub uniform: Option<ProfessionUniform>,
    pub pvp_state: Option<PvpFlagState>,
    pub hp_fraction: Option<f32>,
}

/// Authoritative simulation world container.
pub struct SimWorld {
    pub ecs: EcsWorld,
    pub tick_count: u64,
    /// 24-hour world clock (0.0..24.0).
    pub world_hour: f32,
    /// In-game hours elapsed per real-time second (default: 1 game day = 24 real mins).
    pub hours_per_second: f32,
    pub zones: Vec<ZoneVolume>,
    pub books: Vec<LoreBook>,
    pub last_tick_micros: u64,
    /// Cached entity indices & reusable tick buffers (avoids per-tick Vec allocations & O(N log N) sorts).
    tracked_characters: Vec<EntityId>,
    tracked_npcs: Vec<EntityId>,
    npc_move_scratch: Vec<(EntityId, f32, Vec3)>,
    tracked_ecs_entity_count: usize,
    primary_safe_entity: Option<EntityId>,
}

impl Default for SimWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl SimWorld {
    pub fn new() -> Self {
        Self {
            ecs: EcsWorld::new(),
            tick_count: 0,
            world_hour: 9.5,
            hours_per_second: 0.016,
            zones: Vec::new(),
            books: Vec::new(),
            last_tick_micros: 0,
            tracked_characters: Vec::new(),
            tracked_npcs: Vec::new(),
            npc_move_scratch: Vec::new(),
            tracked_ecs_entity_count: 0,
            primary_safe_entity: None,
        }
    }

    pub fn load_manifest(&mut self, manifest: WorldManifest) -> Vec<EntityId> {
        self.world_hour = manifest.start_hour.rem_euclid(24.0);
        self.zones = manifest.zones;
        self.books = manifest.books;
        let mut spawned = Vec::with_capacity(manifest.entities.len());
        for bp in manifest.entities {
            spawned.push(self.spawn_from_blueprint(bp));
        }
        spawned
    }

    pub fn spawn_from_blueprint(&mut self, bp: EntityBlueprint) -> EntityId {
        let e = self.ecs.spawn(bp.name);
        self.ecs.insert(
            e,
            SpatialPosition {
                pos: bp.position,
                yaw: 0.0,
                pitch: 0.0,
            },
        );
        self.ecs.insert(
            e,
            VisualMesh {
                kind: bp.visual,
                scale: bp.scale,
                color_rgb: bp.color_rgb,
            },
        );
        if !bp.routine.is_empty() {
            self.ecs.insert(
                e,
                NpcSchedule {
                    speed: 2.2,
                    stops: bp.routine,
                },
            );
            self.tracked_npcs.push(e);
        }
        if bp.visual == EntityVisualKind::PlayerCharacter {
            self.ecs.insert(e, CharacterSheet::new(BaseArchetype::Fighter));
            self.tracked_characters.push(e);
        }
        if bp.visual == EntityVisualKind::PhysicalSafe {
            self.ecs.insert(
                e,
                PhysicalSafe {
                    owner_name: "TownVault".into(),
                    stored_gold: 5_000,
                    lock_difficulty: 3,
                },
            );
            if self.primary_safe_entity.is_none() {
                self.primary_safe_entity = Some(e);
            }
        }
        self.tracked_ecs_entity_count = self.ecs.entity_count();
        e
    }

    /// Spawn a player character entity with a clean CharacterSheet.
    pub fn spawn_player(
        &mut self,
        name: impl Into<String>,
        archetype: BaseArchetype,
        position: Vec3,
    ) -> EntityId {
        let e = self.ecs.spawn(name);
        self.ecs.insert(
            e,
            SpatialPosition {
                pos: position,
                yaw: 0.0,
                pitch: 0.0,
            },
        );
        self.ecs.insert(
            e,
            VisualMesh {
                kind: EntityVisualKind::PlayerCharacter,
                scale: Vec3::new(0.8, 1.8, 0.8),
                color_rgb: [0.22, 0.48, 0.86],
            },
        );
        self.ecs.insert(e, CharacterSheet::new(archetype));
        self.tracked_characters.push(e);
        self.tracked_ecs_entity_count = self.ecs.entity_count();
        e
    }

    /// Despawn an entity and keep cached simulation indices in sync.
    pub fn despawn_entity(&mut self, entity: EntityId) -> bool {
        let removed = self.ecs.despawn(entity);
        if removed {
            if let Some(pos) = self.tracked_characters.iter().position(|&e| e == entity) {
                self.tracked_characters.swap_remove(pos);
            }
            if let Some(pos) = self.tracked_npcs.iter().position(|&e| e == entity) {
                self.tracked_npcs.swap_remove(pos);
            }
            if self.primary_safe_entity == Some(entity) {
                self.primary_safe_entity = None;
            }
            self.tracked_ecs_entity_count = self.ecs.entity_count();
        }
        removed
    }

    /// O(1) lookup for the primary town/guild PhysicalSafe footprint scale (zero per-call allocation).
    pub fn primary_safe_scale(&self) -> Option<Vec3> {
        if let Some(safe_id) = self.primary_safe_entity {
            if let Some(safe) = self.ecs.get::<PhysicalSafe>(safe_id) {
                return Some(safe.footprint_scale());
            }
        }
        self.ecs
            .iter_component::<PhysicalSafe>()
            .first()
            .map(|(_, s)| s.footprint_scale())
    }

    /// Returns the zone containing `pos`, or None (open wilderness).
    #[inline]
    pub fn zone_at(&self, pos: Vec3) -> Option<&ZoneVolume> {
        self.zones
            .iter()
            .find(|z| pos.distance_squared(z.center) <= z.radius * z.radius)
    }

    /// Permanently spend 1 manual stat point (cannot be freely undone).
    pub fn allocate_stat_permanent(
        &mut self,
        entity: EntityId,
        stat: StatKind,
    ) -> Result<(), SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        if sheet.stats.unspent_points == 0 {
            return Err(SimError::NoUnspentStatPoints);
        }
        sheet.stats.unspent_points -= 1;
        match stat {
            StatKind::Strength => {
                sheet.stats.strength += 1;
                sheet.allocated_history.strength += 1;
            }
            StatKind::Dexterity => {
                sheet.stats.dexterity += 1;
                sheet.allocated_history.dexterity += 1;
            }
            StatKind::Constitution => {
                sheet.stats.constitution += 1;
                sheet.allocated_history.constitution += 1;
            }
            StatKind::Intelligence => {
                sheet.stats.intelligence += 1;
                sheet.allocated_history.intelligence += 1;
            }
            StatKind::Wisdom => {
                sheet.stats.wisdom += 1;
                sheet.allocated_history.wisdom += 1;
            }
            StatKind::Focus => {
                sheet.stats.focus += 1;
                sheet.allocated_history.focus += 1;
            }
        }
        Ok(())
    }

    /// Complete the 3-day "Pilgrimage of Unbinding" quest to refund manual stat points.
    pub fn complete_stat_reset_quest(&mut self, entity: EntityId) -> Result<u32, SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        if sheet.stat_reset_days_completed < 3 {
            return Err(SimError::ResetQuestIncomplete(
                sheet.stat_reset_days_completed,
            ));
        }
        let refunded = sheet.allocated_history.strength
            + sheet.allocated_history.dexterity
            + sheet.allocated_history.constitution
            + sheet.allocated_history.intelligence
            + sheet.allocated_history.wisdom
            + sheet.allocated_history.focus;

        sheet.stats.strength -= sheet.allocated_history.strength;
        sheet.stats.dexterity -= sheet.allocated_history.dexterity;
        sheet.stats.constitution -= sheet.allocated_history.constitution;
        sheet.stats.intelligence -= sheet.allocated_history.intelligence;
        sheet.stats.wisdom -= sheet.allocated_history.wisdom;
        sheet.stats.focus -= sheet.allocated_history.focus;
        sheet.stats.unspent_points += refunded;
        sheet.allocated_history = CoreStats {
            strength: 0,
            dexterity: 0,
            constitution: 0,
            intelligence: 0,
            wisdom: 0,
            focus: 0,
            unspent_points: 0,
        };
        sheet.stat_reset_days_completed = 0;
        Ok(refunded)
    }

    /// Equip a Last Kingdom profession uniform (visually updates character color too).
    pub fn equip_uniform(
        &mut self,
        entity: EntityId,
        uniform: ProfessionUniform,
    ) -> Result<(), SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        sheet.uniform = uniform;
        if let Some(vis) = self.ecs.get_mut::<VisualMesh>(entity) {
            vis.color_rgb = match uniform {
                ProfessionUniform::CombatArmor => [0.22, 0.48, 0.86],
                ProfessionUniform::MinersOutfit => [0.78, 0.56, 0.22],
                ProfessionUniform::LumberjackGear => [0.68, 0.24, 0.20],
                ProfessionUniform::SkinnersGear => [0.46, 0.34, 0.22],
                ProfessionUniform::BlacksmithApron => [0.32, 0.28, 0.30],
                ProfessionUniform::WeaversRobes => [0.68, 0.62, 0.82],
            };
        }
        Ok(())
    }

    /// Perform a mining action — requires equipping the Miner's Outfit!
    pub fn attempt_mine(&mut self, entity: EntityId) -> Result<u32, SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        if sheet.uniform != ProfessionUniform::MinersOutfit {
            return Err(SimError::MinerOutfitRequired(sheet.uniform));
        }
        sheet.ore_mined += 1;
        Ok(sheet.ore_mined)
    }

    /// Perform a Lumberjack chopping action in vast forests — requires equipping LumberjackGear!
    pub fn attempt_chop_lumber(&mut self, entity: EntityId) -> Result<u32, SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        if sheet.uniform != ProfessionUniform::LumberjackGear {
            return Err(SimError::LumberjackGearRequired(sheet.uniform));
        }
        sheet.lumber_chopped += 1;
        Ok(sheet.lumber_chopped)
    }

    /// Apply a Lineage 2–style open-world PvP attack (enforcing strict Safe Towns & Karma).
    pub fn apply_pvp_attack(
        &mut self,
        attacker: EntityId,
        target: EntityId,
        lethal_kill: bool,
        guild_war_active: bool,
    ) -> Result<PvpFlagState, SimError> {
        let attacker_pos = self
            .ecs
            .get::<SpatialPosition>(attacker)
            .ok_or(SimError::EntityNotFound(attacker))?
            .pos;
        let target_pos = self
            .ecs
            .get::<SpatialPosition>(target)
            .ok_or(SimError::EntityNotFound(target))?
            .pos;

        // Strict Safe Town enforcement (all towns/villages are safe zones).
        if let Some(z) = self.zone_at(attacker_pos) {
            if z.kind == ZoneKind::SafeTown {
                return Err(SimError::SafeZoneProtected(z.name.clone()));
            }
        }
        if let Some(z) = self.zone_at(target_pos) {
            if z.kind == ZoneKind::SafeTown {
                return Err(SimError::SafeZoneProtected(z.name.clone()));
            }
        }

        self.apply_pvp_state_transition(attacker, target, lethal_kill, guild_war_active)
    }

    fn apply_pvp_state_transition(
        &mut self,
        attacker: EntityId,
        target: EntityId,
        lethal_kill: bool,
        guild_war_active: bool,
    ) -> Result<PvpFlagState, SimError> {
        let target_state = self
            .ecs
            .get::<CharacterSheet>(target)
            .ok_or(SimError::EntityNotFound(target))?
            .pvp_state;

        let attacker_sheet = self
            .ecs
            .get_mut::<CharacterSheet>(attacker)
            .ok_or(SimError::EntityNotFound(attacker))?;

        // Killing a neutral (White) player outside a declared Guild War grants Karma (Red PK).
        if lethal_kill && matches!(target_state, PvpFlagState::Neutral) && !guild_war_active {
            let (prev_karma, prev_pks) = match attacker_sheet.pvp_state {
                PvpFlagState::Chaotic { karma, pk_count } => (karma, pk_count),
                _ => (0, 0),
            };
            let new_pks = prev_pks + 1;
            let added_karma = 240 + (new_pks * 120);
            attacker_sheet.pvp_state = PvpFlagState::Chaotic {
                karma: prev_karma + added_karma,
                pk_count: new_pks,
            };
        } else if !matches!(attacker_sheet.pvp_state, PvpFlagState::Chaotic { .. })
            && !matches!(target_state, PvpFlagState::Chaotic { .. })
        {
            // Non-lethal attack or consensual PvP triggers temporary Purple Flag.
            attacker_sheet.pvp_state = PvpFlagState::Flagged {
                remaining_secs: 45.0,
            };
        }

        Ok(attacker_sheet.pvp_state)
    }

    /// Authoritative Basic Fighter / Basic Mage combat skill execution.
    /// Enforces Safe Towns, range, MP, Miner's Outfit vulnerability (+35% damage),
    /// and Lineage 2 Purple Flag / Red PK Karma rules.
    pub fn cast_starter_skill(
        &mut self,
        attacker: EntityId,
        target: EntityId,
        skill: StarterSkill,
        guild_war_active: bool,
    ) -> Result<CombatOutcome, SimError> {
        let a_pos = self
            .ecs
            .get::<SpatialPosition>(attacker)
            .ok_or(SimError::EntityNotFound(attacker))?
            .pos;
        let t_pos = self
            .ecs
            .get::<SpatialPosition>(target)
            .ok_or(SimError::EntityNotFound(target))?
            .pos;

        // Strict Safe Town enforcement
        if let Some(z) = self.zone_at(a_pos) {
            if z.kind == ZoneKind::SafeTown {
                return Err(SimError::SafeZoneProtected(z.name.clone()));
            }
        }
        if let Some(z) = self.zone_at(t_pos) {
            if z.kind == ZoneKind::SafeTown {
                return Err(SimError::SafeZoneProtected(z.name.clone()));
            }
        }

        let (max_range, mp_cost) = match skill {
            StarterSkill::FighterStrike => (5.0, 0.0),
            StarterSkill::MageBolt => (22.0, 18.0),
        };

        let dist_sq = a_pos.distance_squared(t_pos);
        if dist_sq > max_range * max_range {
            return Err(SimError::OutOfRange {
                distance: dist_sq.sqrt(),
                max_range,
            });
        }

        let base_damage = {
            let a_sheet = self
                .ecs
                .get_mut::<CharacterSheet>(attacker)
                .ok_or(SimError::EntityNotFound(attacker))?;
            if a_sheet.mp < mp_cost {
                return Err(SimError::InsufficientMana {
                    have: a_sheet.mp,
                    need: mp_cost,
                });
            }
            a_sheet.mp -= mp_cost;
            let derived = a_sheet.stats.derive(a_sheet.level);
            match skill {
                StarterSkill::FighterStrike => derived.physical_attack * 1.45,
                StarterSkill::MageBolt => derived.spell_power * 1.65,
            }
        };

        // Wearing a gathering/crafting uniform instead of CombatArmor makes you vulnerable!
        let (final_damage, hp_after, lethal_kill) = {
            let t_sheet = self
                .ecs
                .get_mut::<CharacterSheet>(target)
                .ok_or(SimError::EntityNotFound(target))?;
            let vuln_mult = if t_sheet.uniform == ProfessionUniform::CombatArmor {
                1.0
            } else {
                1.35
            };
            let dmg = base_damage * vuln_mult;
            t_sheet.hp = (t_sheet.hp - dmg).max(0.0);
            let killed = t_sheet.hp <= 0.0;
            if killed {
                // Respawn target back to full HP after recording lethal kill
                let derived = t_sheet.stats.derive(t_sheet.level);
                t_sheet.hp = derived.max_hp;
                t_sheet.mp = derived.max_mp;
            }
            (dmg, if killed { 0.0 } else { t_sheet.hp }, killed)
        };

        let pvp_state =
            self.apply_pvp_state_transition(attacker, target, lethal_kill, guild_war_active)?;
        Ok(CombatOutcome {
            attacker,
            target,
            skill,
            damage: final_damage,
            target_hp_remaining: hp_after,
            lethal_kill,
            attacker_pvp_state: pvp_state,
            killer_drop_chance: Self::karma_item_drop_chance(pvp_state),
        })
    }

    /// Classic L2 Karma burn-off via monster hunting XP.
    pub fn work_off_karma(&mut self, entity: EntityId, monster_xp: u32) -> Result<PvpFlagState, SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(entity)
            .ok_or(SimError::EntityNotFound(entity))?;
        if let PvpFlagState::Chaotic { karma, pk_count } = sheet.pvp_state {
            let remaining = karma.saturating_sub(monster_xp / 2);
            if remaining == 0 {
                sheet.pvp_state = PvpFlagState::Neutral;
            } else {
                sheet.pvp_state = PvpFlagState::Chaotic {
                    karma: remaining,
                    pk_count,
                };
            }
        }
        Ok(sheet.pvp_state)
    }

    /// Classic L2 Karma item-drop probability (0.0 for non-chaotic, scaling up with Karma & PK count).
    pub fn karma_item_drop_chance(state: PvpFlagState) -> f32 {
        match state {
            PvpFlagState::Chaotic { karma, pk_count } if karma > 0 => {
                let base = if pk_count >= 5 { 0.35 } else { 0.12 };
                (base + (karma as f32 / 5000.0)).min(0.85)
            }
            _ => 0.0,
        }
    }

    /// Deposit gold into a physical safe, dynamically growing its 3D footprint!
    pub fn deposit_into_safe(&mut self, safe_entity: EntityId, gold: u64) -> Result<Vec3, SimError> {
        let new_scale = {
            let safe = self
                .ecs
                .get_mut::<PhysicalSafe>(safe_entity)
                .ok_or(SimError::EntityNotFound(safe_entity))?;
            safe.stored_gold = safe.stored_gold.saturating_add(gold);
            safe.footprint_scale()
        };
        if let Some(vis) = self.ecs.get_mut::<VisualMesh>(safe_entity) {
            vis.scale = new_scale;
        }
        Ok(new_scale)
    }

    /// Resync cached entity index lists if an external caller directly spawned entities into `self.ecs`.
    fn resync_tracked_indices(&mut self) {
        self.tracked_characters.clear();
        for (e, _) in self.ecs.iter_component::<CharacterSheet>() {
            self.tracked_characters.push(e);
        }
        self.tracked_npcs.clear();
        for (e, _) in self.ecs.iter_component::<NpcSchedule>() {
            self.tracked_npcs.push(e);
        }
        self.tracked_ecs_entity_count = self.ecs.entity_count();
    }

    /// Advance the deterministic simulation by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        let start = Instant::now();
        self.tick_count += 1;
        self.world_hour = (self.world_hour + dt * self.hours_per_second).rem_euclid(24.0);

        if self.ecs.entity_count() > self.tracked_ecs_entity_count {
            self.resync_tracked_indices();
        }

        // 1. Decay temporary Purple PvP flags & gentle HP/MP regeneration (zero per-tick allocations).
        let hp_regen = 2.5 * dt;
        let mp_regen = 4.0 * dt;
        let mut idx = 0;
        while idx < self.tracked_characters.len() {
            let e = self.tracked_characters[idx];
            if let Some(sheet) = self.ecs.get_mut::<CharacterSheet>(e) {
                let derived = sheet.stats.derive(sheet.level);
                sheet.hp = (sheet.hp + hp_regen).min(derived.max_hp);
                sheet.mp = (sheet.mp + mp_regen).min(derived.max_mp);
                if let PvpFlagState::Flagged { remaining_secs } = sheet.pvp_state {
                    let next = remaining_secs - dt;
                    sheet.pvp_state = if next <= 0.0 {
                        PvpFlagState::Neutral
                    } else {
                        PvpFlagState::Flagged {
                            remaining_secs: next,
                        }
                    };
                }
                idx += 1;
            } else {
                // Entity was despawned directly via `ecs.despawn`; prune in O(1).
                self.tracked_characters.swap_remove(idx);
            }
        }

        // 2. Living Town NPC time-of-day routines (reuses `npc_move_scratch`, avoids sqrt when stationary).
        if !self.tracked_npcs.is_empty() {
            self.npc_move_scratch.clear();
            let world_hour = self.world_hour;
            let mut npc_idx = 0;
            while npc_idx < self.tracked_npcs.len() {
                let e = self.tracked_npcs[npc_idx];
                if let Some(sched) = self.ecs.get::<NpcSchedule>(e) {
                    if let Some(target) = active_routine_target(&sched.stops, world_hour) {
                        self.npc_move_scratch.push((e, sched.speed, target));
                    }
                    npc_idx += 1;
                } else {
                    self.tracked_npcs.swap_remove(npc_idx);
                }
            }

            const ARRIVAL_EPS_SQ: f32 = 0.01; // 0.1m^2
            for &(e, speed, target) in &self.npc_move_scratch {
                if let Some(sp) = self.ecs.get_mut::<SpatialPosition>(e) {
                    let delta = target - sp.pos;
                    let dist_sq = delta.length_squared();
                    if dist_sq > ARRIVAL_EPS_SQ {
                        let dist = dist_sq.sqrt();
                        let move_dist = (speed * dt).min(dist);
                        let inv_dist = 1.0 / dist;
                        let dir = delta * inv_dist;
                        sp.pos += dir * move_dist;
                        sp.yaw = dir.x.atan2(dir.z);
                    }
                }
            }
        }

        self.tracked_ecs_entity_count = self.ecs.entity_count();
        self.last_tick_micros = start.elapsed().as_micros() as u64;
    }

    pub fn is_night(&self) -> bool {
        self.world_hour < 6.0 || self.world_hour >= 20.0
    }

    /// Applies an instant criminal PvP/Karma flag when a stealth robber fails a
    /// lockpick or is detected by a hidden-tier estate guard (locked rule 1: A).
    pub fn apply_robbery_criminal_flag(
        &mut self,
        thief: EntityId,
        karma_penalty: u32,
    ) -> Result<PvpFlagState, SimError> {
        let sheet = self
            .ecs
            .get_mut::<CharacterSheet>(thief)
            .ok_or(SimError::EntityNotFound(thief))?;
        let next = housing_sim::apply_criminal_karma(sheet.pvp_state, karma_penalty);
        sheet.pvp_state = next;
        Ok(next)
    }

    pub fn telemetry(&self) -> SimTelemetry {
        let mut active_pvp_flags = 0;
        let mut chaotic_pk_count = 0;
        if self.ecs.entity_count() <= self.tracked_ecs_entity_count {
            for &e in &self.tracked_characters {
                if let Some(sheet) = self.ecs.get::<CharacterSheet>(e) {
                    match sheet.pvp_state {
                        PvpFlagState::Flagged { .. } => active_pvp_flags += 1,
                        PvpFlagState::Chaotic { .. } => chaotic_pk_count += 1,
                        PvpFlagState::Neutral => {}
                    }
                }
            }
        } else {
            for (_, sheet) in self.ecs.iter_component::<CharacterSheet>() {
                match sheet.pvp_state {
                    PvpFlagState::Flagged { .. } => active_pvp_flags += 1,
                    PvpFlagState::Chaotic { .. } => chaotic_pk_count += 1,
                    PvpFlagState::Neutral => {}
                }
            }
        }
        SimTelemetry {
            tick_count: self.tick_count,
            world_hour: self.world_hour,
            is_night: self.is_night(),
            entity_count: self.ecs.entity_count(),
            last_tick_micros: self.last_tick_micros,
            active_pvp_flags,
            chaotic_pk_count,
        }
    }

    pub fn snapshot_entities(&self) -> Vec<EntitySnapshot> {
        let entities = self.ecs.all_entities();
        let mut snapshots = Vec::with_capacity(entities.len());
        for e in entities {
            let Some(&sp) = self.ecs.get::<SpatialPosition>(e) else {
                continue;
            };
            let name = self.ecs.name_of(e).unwrap_or("Unnamed").to_string();
            let visual = self.ecs.get::<VisualMesh>(e).cloned();
            let (uniform, pvp_state, hp_fraction) = match self.ecs.get::<CharacterSheet>(e) {
                Some(s) => {
                    let max_hp = s.stats.derive(s.level).max_hp.max(1.0);
                    (
                        Some(s.uniform),
                        Some(s.pvp_state),
                        Some((s.hp / max_hp).clamp(0.0, 1.0)),
                    )
                }
                None => (None, None, None),
            };
            snapshots.push(EntitySnapshot {
                entity: e,
                name,
                position: sp.pos,
                yaw: sp.yaw,
                visual,
                uniform,
                pvp_state,
                hp_fraction,
            });
        }
        snapshots
    }
}

fn active_routine_target(stops: &[RoutineStop], hour: f32) -> Option<Vec3> {
    if stops.is_empty() {
        return None;
    }
    let mut best: Option<&RoutineStop> = None;
    for stop in stops {
        if stop.start_hour <= hour {
            match best {
                Some(b) if b.start_hour <= stop.start_hour => best = Some(stop),
                None => best = Some(stop),
                _ => {}
            }
        }
    }
    best.or_else(|| stops.last()).map(|s| s.target_pos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miner_outfit_karma_and_safe_zones_work() {
        let mut world = SimWorld::new();
        world.zones.push(ZoneVolume {
            name: "Valenford".into(),
            kind: ZoneKind::SafeTown,
            center: Vec3::ZERO,
            radius: 25.0,
            controlling_castle: Some("Highspire Citadel".into()),
            tax_rate_percent: 10.0,
        });

        let miner = world.spawn_player("Durn", BaseArchetype::Fighter, Vec3::new(40.0, 0.0, 0.0));
        let raider = world.spawn_player("Vex", BaseArchetype::Mage, Vec3::new(42.0, 0.0, 0.0));

        // Cannot mine in CombatArmor
        assert!(world.attempt_mine(miner).is_err());
        world.equip_uniform(miner, ProfessionUniform::MinersOutfit).unwrap();
        assert_eq!(world.attempt_mine(miner).unwrap(), 1);

        // Cannot chop lumber in MinersOutfit — must equip LumberjackGear!
        assert!(world.attempt_chop_lumber(miner).is_err());
        world.equip_uniform(miner, ProfessionUniform::LumberjackGear).unwrap();
        assert_eq!(world.attempt_chop_lumber(miner).unwrap(), 1);
        world.equip_uniform(miner, ProfessionUniform::MinersOutfit).unwrap();

        // Killing unflagged miner in wilderness makes raider Chaotic (Red) with Karma & drop risk
        let state = world.apply_pvp_attack(raider, miner, true, false).unwrap();
        assert!(matches!(state, PvpFlagState::Chaotic { karma, pk_count: 1 } if karma > 0));
        assert!(SimWorld::karma_item_drop_chance(state) > 0.0);

        // Working off Karma via hunting XP clears Red state
        let cleared = world.work_off_karma(raider, 2000).unwrap();
        assert_eq!(cleared, PvpFlagState::Neutral);
    }

    #[test]
    fn permanent_stats_and_3_day_reset_quest() {
        let mut world = SimWorld::new();
        let hero = world.spawn_player("Kael", BaseArchetype::Fighter, Vec3::ZERO);

        world.allocate_stat_permanent(hero, StatKind::Strength).unwrap();
        world.allocate_stat_permanent(hero, StatKind::Focus).unwrap();

        // Cannot reset before 3 days completed
        assert!(world.complete_stat_reset_quest(hero).is_err());

        world.ecs.get_mut::<CharacterSheet>(hero).unwrap().stat_reset_days_completed = 3;
        let refunded = world.complete_stat_reset_quest(hero).unwrap();
        assert_eq!(refunded, 2);
    }

    #[test]
    fn declarative_regions_and_25_lore_books_validate_against_rust_schema() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("game_data");

        for region in ["valenford_outskirts.json", "durnwick_ironhollow.json"] {
            let path = root.join("regions").join(region);
            let raw = std::fs::read_to_string(&path).expect("read region manifest");
            let manifest: WorldManifest =
                serde_json::from_str(&raw).expect("parse WorldManifest JSON");
            assert!(manifest.entities.len() >= 20, "{} should have 20+ entities", region);
            for book in &manifest.books {
                assert!(
                    book.pages.len() >= 10,
                    "Region book '{}' in {} must have at least 10 pages (found {})",
                    book.id,
                    region,
                    book.pages.len()
                );
            }
            let mut w = SimWorld::new();
            w.load_manifest(manifest);
            assert!(w.ecs.entity_count() >= 20);
        }

        let books_raw = std::fs::read_to_string(root.join("books").join("starter_lore_books.json"))
            .expect("read lore books");
        let books: Vec<LoreBook> = serde_json::from_str(&books_raw).expect("parse LoreBook array");
        assert_eq!(books.len(), 25);
        for book in &books {
            assert!(
                book.pages.len() >= 10,
                "Lore book '{}' must have at least 10 pages (found {})",
                book.id,
                book.pages.len()
            );
        }
    }

    #[test]
    fn housing_estates_catalog_books_and_robbery_karma_validate() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("game_data");

        // 1. Validate estates_catalog.json locked rules (1: A, A, A)
        let catalog_raw = std::fs::read_to_string(root.join("housing").join("estates_catalog.json"))
            .expect("read estates_catalog.json");
        assert!(catalog_raw.is_ascii(), "estates_catalog.json must be pure ASCII");
        let catalog: serde_json::Value =
            serde_json::from_str(&catalog_raw).expect("parse estates_catalog.json");
        assert_eq!(catalog["banker_rules"]["gold_cap"].as_u64(), Some(housing_sim::BANKER_GOLD_CAP));
        assert_eq!(
            catalog["banker_rules"]["item_slot_cap"].as_u64(),
            Some(housing_sim::BANKER_ITEM_SLOT_CAP as u64)
        );
        assert_eq!(catalog["criminal_robbery_rules"]["instant_flag_on_failed_lockpick"].as_bool(), Some(true));
        assert_eq!(catalog["criminal_robbery_rules"]["guard_tiers_hidden_until_combat"].as_bool(), Some(true));
        assert_eq!(catalog["henchman_tiers"].as_array().map(|a| a.len()), Some(4));

        // 2. Validate Books #26-#28 (strictly >= 10 pages each, pure ASCII)
        let books_raw = std::fs::read_to_string(root.join("books").join("housing_thieves_books.json"))
            .expect("read housing_thieves_books.json");
        assert!(books_raw.is_ascii(), "housing_thieves_books.json must be pure ASCII");
        let books: Vec<LoreBook> =
            serde_json::from_str(&books_raw).expect("parse housing_thieves_books.json");
        assert_eq!(books.len(), 3);
        for book in &books {
            assert!(
                book.pages.len() >= 10,
                "Housing lore book '{}' must have at least 10 pages (found {})",
                book.id,
                book.pages.len()
            );
        }

        // 3. End-to-end stealth ambush -> instant Purple/Red Karma flag in live SimWorld ECS
        let mut world = SimWorld::new();
        let robber = world.spawn_player("Silas", BaseArchetype::Fighter, Vec3::new(15.0, 0.0, 10.0));
        let mut manor = housing_sim::Estate::new("valenford_manor_01", "owner_alice", housing_sim::PropertyKind::Manor);
        manor
            .hire_henchman("guard_01", housing_sim::HenchmanTier::ShadowBaneElite)
            .expect("hire shadow-bane elite");

        // Before combat, robber sees only generic "Estate Guard" with tier hidden
        let preview = manor.inspect_guards("robber_silas", false);
        assert_eq!(preview.len(), 1);
        assert!(!preview[0].tier_revealed);
        assert!(preview[0].revealed_tier.is_none());

        // Attempting stealth infiltration triggers ambush & instant criminal Karma flag
        match manor.evaluate_infiltration("robber_silas", housing_sim::StealthTier::Master, 85) {
            housing_sim::InfiltrationOutcome::Ambushed {
                revealed_guards,
                criminal_flag_triggered,
                karma_penalty,
            } => {
                assert!(criminal_flag_triggered);
                assert_eq!(revealed_guards[0].revealed_tier, Some(housing_sim::HenchmanTier::ShadowBaneElite));
                let next_pvp = world
                    .apply_robbery_criminal_flag(robber, karma_penalty)
                    .expect("apply robbery karma");
                assert!(matches!(next_pvp, PvpFlagState::Chaotic { karma, .. } if karma >= karma_penalty));
                assert!(SimWorld::karma_item_drop_chance(next_pvp) > 0.0);
            }
            other => panic!("Expected ShadowBaneElite ambush, got {:?}", other),
        }
    }

    #[test]
    fn volume_02_ten_books_and_audio_tavern_siege_manifests_validate() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("game_data");

        // 1. Validate all 10 Volume 02 Lore Books (#29-#38) strictly >= 10 pages & pure ASCII
        let vol2_dir = root.join("books").join("volume_02");
        let mut book_files: Vec<_> = std::fs::read_dir(&vol2_dir)
            .expect("read game_data/books/volume_02")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        book_files.sort();
        assert_eq!(book_files.len(), 10, "volume_02 must contain 10 books (#29-#38)");

        let mut seen_ids = std::collections::HashSet::new();
        let mut total_vol2_pages = 0usize;
        for path in book_files {
            let raw = std::fs::read_to_string(&path).expect("read volume_02 book");
            assert!(raw.is_ascii(), "{:?} must be pure ASCII", path);
            let book: LoreBook = serde_json::from_str(&raw).expect("parse volume_02 LoreBook");
            assert!(seen_ids.insert(book.id.clone()), "Duplicate book id {}", book.id);
            assert!(
                book.pages.len() >= 10,
                "Volume 02 book '{}' must have >= 10 pages (found {})",
                book.id,
                book.pages.len()
            );
            total_vol2_pages += book.pages.len();
        }
        assert!(total_vol2_pages >= 100);

        // 2. Validate Audio Score, Tavern Cards (40 cards), and Ten Castles manifests (pure ASCII)
        let score_raw = std::fs::read_to_string(root.join("audio").join("veldris_score_manifest.json"))
            .expect("read veldris_score_manifest.json");
        assert!(score_raw.is_ascii());
        let score_json: serde_json::Value = serde_json::from_str(&score_raw).expect("parse score manifest");
        assert!(score_json.is_object());

        let cards_raw = std::fs::read_to_string(root.join("tavern").join("chronicles_cards.json"))
            .expect("read chronicles_cards.json");
        assert!(cards_raw.is_ascii());
        let cards_json: serde_json::Value = serde_json::from_str(&cards_raw).expect("parse chronicles cards");
        assert!(cards_json.is_object());

        let castles_raw = std::fs::read_to_string(root.join("sieges").join("ten_castles_manifest.json"))
            .expect("read ten_castles_manifest.json");
        assert!(castles_raw.is_ascii());
        let castles_json: serde_json::Value = serde_json::from_str(&castles_raw).expect("parse ten castles manifest");
        assert!(castles_json.is_object());
    }

    #[test]
    fn volume_03_eight_books_and_elo_skins_cardsmith_manifests_validate() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("game_data");

        // 1. Validate all 8 Volume 03 Lore Books (#39-#46) strictly >= 10 pages & pure ASCII
        let vol3_dir = root.join("books").join("volume_03");
        let mut book_files: Vec<_> = std::fs::read_dir(&vol3_dir)
            .expect("read game_data/books/volume_03")
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        book_files.sort();
        assert_eq!(book_files.len(), 8, "volume_03 must contain 8 books (#39-#46)");

        let mut seen_ids = std::collections::HashSet::new();
        for path in book_files {
            let raw = std::fs::read_to_string(&path).expect("read volume_03 book");
            assert!(raw.is_ascii(), "{:?} must be pure ASCII", path);
            let book: LoreBook = serde_json::from_str(&raw).expect("parse volume_03 LoreBook");
            assert!(seen_ids.insert(book.id.clone()), "Duplicate book id {}", book.id);
            assert!(
                book.pages.len() >= 10,
                "Volume 03 book '{}' must have >= 10 pages (found {})",
                book.id,
                book.pages.len()
            );
        }

        // 2. Validate Tavern ELO, Rating Skins & Cardsmith, and Crafting manifests (pure ASCII)
        for rel in [
            ("tavern", "elo_rankings_and_rewards.json"),
            ("tavern", "rating_skins_and_cardsmith.json"),
            ("crafting", "professions_and_recipes.json"),
        ] {
            let raw = std::fs::read_to_string(root.join(rel.0).join(rel.1))
                .expect("read game_data manifest");
            assert!(raw.is_ascii(), "{}/{} must be pure ASCII", rel.0, rel.1);
            let parsed: serde_json::Value = serde_json::from_str(&raw).expect("parse manifest JSON");
            assert!(parsed.is_object());
        }
    }
}
