//! Player-led Guilds, Alliances & Hard 1-Castle-Per-Guild Ownership Invariant.
//!
//! Veldris has no hardcoded NPC factions: guilds and alliances serve as the
//! political, diplomatic, and military blocs of the world. Each individual guild
//! can hold at most ONE major castle, while an Alliance of multiple guilds can
//! hold multiple castles (up to one per member guild).

use crate::SiegeError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Player-led guild competing for territory, Guild Halls, and Castles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guild {
    pub guild_id: String,
    pub name: String,
    pub leader_id: String,
    pub alliance_id: Option<String>,
    /// Hard-capped at most ONE castle per guild.
    pub owned_castle_id: Option<String>,
}

impl Guild {
    /// Create a new unaligned guild with no castle ownership.
    pub fn new(
        guild_id: impl Into<String>,
        name: impl Into<String>,
        leader_id: impl Into<String>,
    ) -> Self {
        Self {
            guild_id: guild_id.into(),
            name: name.into(),
            leader_id: leader_id.into(),
            alliance_id: None,
            owned_castle_id: None,
        }
    }

    /// Returns true if this guild currently holds a castle.
    pub fn holds_castle(&self) -> bool {
        self.owned_castle_id.is_some()
    }

    /// Enforce the hard invariant: a single guild may hold AT MOST 1 castle.
    pub fn ensure_can_claim_castle(&self, attempted_castle_id: &str) -> Result<(), SiegeError> {
        if let Some(existing) = &self.owned_castle_id {
            return Err(SiegeError::GuildAlreadyHoldsCastle {
                guild_id: self.guild_id.clone(),
                existing_castle_id: existing.clone(),
                attempted_castle_id: attempted_castle_id.to_string(),
            });
        }
        Ok(())
    }
}

/// Multi-guild diplomatic & military bloc capable of holding multiple castles
/// (one castle per member guild).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alliance {
    pub alliance_id: String,
    pub name: String,
    pub member_guild_ids: Vec<String>,
}

impl Alliance {
    /// Construct a new empty alliance.
    pub fn new(alliance_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            alliance_id: alliance_id.into(),
            name: name.into(),
            member_guild_ids: Vec::new(),
        }
    }

    /// Returns true if `guild_id` is a member of this alliance.
    pub fn contains_guild(&self, guild_id: &str) -> bool {
        self.member_guild_ids.iter().any(|id| id == guild_id)
    }
}

/// Authoritative registry tracking guilds, alliances, and castle-per-guild limits.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuildAllianceRegistry {
    pub guilds: BTreeMap<String, Guild>,
    pub alliances: BTreeMap<String, Alliance>,
}

impl GuildAllianceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a new guild into the realm political registry.
    pub fn register_guild(&mut self, guild: Guild) -> Result<(), SiegeError> {
        if self.guilds.contains_key(&guild.guild_id) {
            return Err(SiegeError::DuplicateGuildId(guild.guild_id));
        }
        self.guilds.insert(guild.guild_id.clone(), guild);
        Ok(())
    }

    /// Look up a guild by ID.
    pub fn get_guild(&self, guild_id: &str) -> Result<&Guild, SiegeError> {
        self.guilds
            .get(guild_id)
            .ok_or_else(|| SiegeError::GuildNotFound(guild_id.to_string()))
    }

    /// Mutably look up a guild by ID.
    pub fn get_guild_mut(&mut self, guild_id: &str) -> Result<&mut Guild, SiegeError> {
        self.guilds
            .get_mut(guild_id)
            .ok_or_else(|| SiegeError::GuildNotFound(guild_id.to_string()))
    }

    /// Look up an alliance by ID.
    pub fn get_alliance(&self, alliance_id: &str) -> Result<&Alliance, SiegeError> {
        self.alliances
            .get(alliance_id)
            .ok_or_else(|| SiegeError::AllianceNotFound(alliance_id.to_string()))
    }

    /// Create a new alliance founded by `founder_guild_id`.
    pub fn create_alliance(
        &mut self,
        alliance_id: impl Into<String>,
        name: impl Into<String>,
        founder_guild_id: &str,
    ) -> Result<(), SiegeError> {
        let alliance_id = alliance_id.into();
        if self.alliances.contains_key(&alliance_id) {
            return Err(SiegeError::DuplicateAllianceId(alliance_id));
        }

        let founder = self.get_guild(founder_guild_id)?;
        if let Some(existing_alliance_id) = &founder.alliance_id {
            return Err(SiegeError::GuildAlreadyInAlliance {
                guild_id: founder_guild_id.to_string(),
                existing_alliance_id: existing_alliance_id.clone(),
            });
        }

        let mut alliance = Alliance::new(alliance_id.clone(), name);
        alliance.member_guild_ids.push(founder_guild_id.to_string());
        self.alliances.insert(alliance_id.clone(), alliance);

        if let Some(guild) = self.guilds.get_mut(founder_guild_id) {
            guild.alliance_id = Some(alliance_id);
        }
        Ok(())
    }

    /// Add an existing unaligned guild to an existing alliance.
    pub fn add_guild_to_alliance(
        &mut self,
        alliance_id: &str,
        guild_id: &str,
    ) -> Result<(), SiegeError> {
        if !self.alliances.contains_key(alliance_id) {
            return Err(SiegeError::AllianceNotFound(alliance_id.to_string()));
        }
        let guild = self.get_guild(guild_id)?;
        if let Some(existing_alliance_id) = &guild.alliance_id {
            return Err(SiegeError::GuildAlreadyInAlliance {
                guild_id: guild_id.to_string(),
                existing_alliance_id: existing_alliance_id.clone(),
            });
        }

        if let Some(alliance) = self.alliances.get_mut(alliance_id) {
            if !alliance.contains_guild(guild_id) {
                alliance.member_guild_ids.push(guild_id.to_string());
            }
        }
        if let Some(guild) = self.guilds.get_mut(guild_id) {
            guild.alliance_id = Some(alliance_id.to_string());
        }
        Ok(())
    }

    /// Remove a guild from its alliance.
    pub fn remove_guild_from_alliance(
        &mut self,
        alliance_id: &str,
        guild_id: &str,
    ) -> Result<(), SiegeError> {
        let alliance = self
            .alliances
            .get_mut(alliance_id)
            .ok_or_else(|| SiegeError::AllianceNotFound(alliance_id.to_string()))?;
        if !alliance.contains_guild(guild_id) {
            return Err(SiegeError::GuildNotInAlliance {
                guild_id: guild_id.to_string(),
                alliance_id: alliance_id.to_string(),
            });
        }
        alliance.member_guild_ids.retain(|id| id != guild_id);

        if let Some(guild) = self.guilds.get_mut(guild_id) {
            guild.alliance_id = None;
        }
        Ok(())
    }

    /// Returns true if two guilds are the same guild or belong to the same alliance.
    pub fn are_allied(&self, guild_a: &str, guild_b: &str) -> bool {
        if guild_a == guild_b {
            return true;
        }
        let Some(a) = self.guilds.get(guild_a) else {
            return false;
        };
        let Some(b) = self.guilds.get(guild_b) else {
            return false;
        };
        matches!((&a.alliance_id, &b.alliance_id), (Some(aa), Some(bb)) if aa == bb)
    }

    /// Assign ownership of `castle_id` to `guild_id`, enforcing the strict
    /// 1-castle-per-guild invariant (`SiegeError::GuildAlreadyHoldsCastle`).
    pub fn assign_castle_to_guild(
        &mut self,
        guild_id: &str,
        castle_id: &str,
    ) -> Result<(), SiegeError> {
        let guild = self.get_guild(guild_id)?;
        guild.ensure_can_claim_castle(castle_id)?;

        if let Some(guild_mut) = self.guilds.get_mut(guild_id) {
            guild_mut.owned_castle_id = Some(castle_id.to_string());
        }
        Ok(())
    }

    /// Clear `castle_id` ownership from `guild_id` if it currently holds that castle.
    pub fn release_castle_from_guild(
        &mut self,
        guild_id: &str,
        castle_id: &str,
    ) -> Result<(), SiegeError> {
        let guild = self.get_guild_mut(guild_id)?;
        if guild.owned_castle_id.as_deref() == Some(castle_id) {
            guild.owned_castle_id = None;
        }
        Ok(())
    }

    /// Return all castle IDs held by member guilds of `alliance_id`.
    /// Each member guild holds at most 1 castle, so an alliance of N guilds can hold up to N castles.
    pub fn alliance_castles(&self, alliance_id: &str) -> Result<Vec<String>, SiegeError> {
        let alliance = self.get_alliance(alliance_id)?;
        let mut castles = Vec::new();
        for guild_id in &alliance.member_guild_ids {
            if let Some(guild) = self.guilds.get(guild_id) {
                if let Some(castle_id) = &guild.owned_castle_id {
                    castles.push(castle_id.clone());
                }
            }
        }
        Ok(castles)
    }

    /// Return the total number of castles controlled by member guilds of `alliance_id`.
    pub fn alliance_castle_count(&self, alliance_id: &str) -> Result<usize, SiegeError> {
        Ok(self.alliance_castles(alliance_id)?.len())
    }
}
