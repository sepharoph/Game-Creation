//! Bi-Weekly Weekend Castle Sieges & Monthly Conquerable Guild Hall Sieges.
//!
//! - Major Castles follow a bi-weekly (`BIWEEKLY_SIEGE_INTERVAL_DAYS = 14`) weekend
//!   siege cadence: attackers register, breach the outer gate, channel the Throne Seal,
//!   and claim ownership via `transfer_castle_ownership` (which strictly enforces the
//!   1-castle-per-guild rule).
//! - Conquerable Guild Halls follow a monthly (`MONTHLY_HALL_SIEGE_INTERVAL_DAYS = 30`)
//!   siege timer giving rising guilds tax-free sovereign headquarters.

use crate::alliance::GuildAllianceRegistry;
use crate::castle::{CastleState, THRONE_SEAL_DURATION_SEC};
use crate::SiegeError;
use serde::{Deserialize, Serialize};

/// Interval in days between scheduled weekend Castle Sieges (Lineage 2 bi-weekly cadence).
pub const BIWEEKLY_SIEGE_INTERVAL_DAYS: u64 = 14;

/// Interval in days between scheduled Conquerable Guild Hall sieges (monthly cadence).
pub const MONTHLY_HALL_SIEGE_INTERVAL_DAYS: u64 = 30;

/// Default siege start hour (18:00 server time).
pub const DEFAULT_SIEGE_START_HOUR: u8 = 18;

/// Default siege window length in hours (18:00..20:00).
pub const DEFAULT_SIEGE_DURATION_HOURS: u8 = 2;

/// Default structural hit points for a Conquerable Guild Hall gate.
pub const DEFAULT_HALL_GATE_HP: u32 = 40_000;

/// Seconds required to seal a Conquerable Guild Hall's sovereign altar.
pub const HALL_ALTAR_SEAL_DURATION_SEC: f32 = 60.0;

/// Day of the week derived from epoch day index (Day 0 = Monday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl Weekday {
    /// Convert a zero-based server day index (Day 0 = Monday) into a `Weekday`.
    pub fn from_epoch_day(day: u64) -> Self {
        match day % 7 {
            0 => Self::Monday,
            1 => Self::Tuesday,
            2 => Self::Wednesday,
            3 => Self::Thursday,
            4 => Self::Friday,
            5 => Self::Saturday,
            _ => Self::Sunday,
        }
    }

    /// Returns true for Saturday or Sunday.
    pub fn is_weekend(self) -> bool {
        matches!(self, Self::Saturday | Self::Sunday)
    }
}

/// Deterministic server clock coordinate used for siege scheduling and windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ServerTime {
    /// Days elapsed since realm launch epoch (Day 0 = Monday).
    pub day: u64,
    /// Hour of the day (`0..=23`).
    pub hour: u8,
    /// Minute of the hour (`0..=59`).
    pub minute: u8,
}

impl ServerTime {
    pub fn new(day: u64, hour: u8, minute: u8) -> Self {
        Self {
            day,
            hour: hour.min(23),
            minute: minute.min(59),
        }
    }

    pub fn weekday(self) -> Weekday {
        Weekday::from_epoch_day(self.day)
    }

    pub fn is_weekend(self) -> bool {
        self.weekday().is_weekend()
    }
}

fn is_periodic_window_open(
    now: ServerTime,
    scheduled_day: u64,
    interval_days: u64,
    window_start_hour: u8,
    window_duration_hours: u8,
) -> bool {
    if window_duration_hours == 0 || now.day < scheduled_day {
        return false;
    }
    if !(now.day - scheduled_day).is_multiple_of(interval_days) {
        return false;
    }
    let end_hour = (window_start_hour as u16) + (window_duration_hours as u16);
    now.hour >= window_start_hour && (now.hour as u16) < end_hour
}

/// Check whether `now` falls within a scheduled bi-weekly weekend Castle Siege window.
pub fn is_biweekly_weekend_window_open(
    now: ServerTime,
    scheduled_day: u64,
    window_start_hour: u8,
    window_duration_hours: u8,
) -> bool {
    now.is_weekend()
        && is_periodic_window_open(
            now,
            scheduled_day,
            BIWEEKLY_SIEGE_INTERVAL_DAYS,
            window_start_hour,
            window_duration_hours,
        )
}

/// Check whether `now` falls within a scheduled monthly Conquerable Guild Hall siege window.
pub fn is_monthly_hall_window_open(
    now: ServerTime,
    scheduled_day: u64,
    window_start_hour: u8,
    window_duration_hours: u8,
) -> bool {
    is_periodic_window_open(
        now,
        scheduled_day,
        MONTHLY_HALL_SIEGE_INTERVAL_DAYS,
        window_start_hour,
        window_duration_hours,
    )
}

/// Advance a Castle Siege day to the next bi-weekly weekend slot (+14 days).
pub fn advance_biweekly_siege_day(current_siege_day: u64) -> u64 {
    current_siege_day.saturating_add(BIWEEKLY_SIEGE_INTERVAL_DAYS)
}

/// Advance a Conquerable Guild Hall siege day to the next monthly slot (+30 days).
pub fn advance_monthly_hall_siege_day(current_siege_day: u64) -> u64 {
    current_siege_day.saturating_add(MONTHLY_HALL_SIEGE_INTERVAL_DAYS)
}

/// Atomically transfer ownership of `castle` to `new_owner_guild_id`, enforcing the
/// hard 1-castle-per-guild rule (`SiegeError::GuildAlreadyHoldsCastle`).
///
/// Validates before mutating either guild or castle so failed transfers never leave
/// partial ownership corruption. Returns the previous owning guild ID, if any.
pub fn transfer_castle_ownership(
    castle: &mut CastleState,
    new_owner_guild_id: &str,
    guilds: &mut GuildAllianceRegistry,
) -> Result<Option<String>, SiegeError> {
    castle.ensure_active()?;

    // Hard 1-castle-per-guild validation BEFORE mutating previous owner or castle.
    guilds
        .get_guild(new_owner_guild_id)?
        .ensure_can_claim_castle(&castle.castle_id)?;

    let previous_owner = castle.owner_guild_id.clone();
    if let Some(prev_id) = &previous_owner {
        guilds.release_castle_from_guild(prev_id, &castle.castle_id)?;
    }

    guilds.assign_castle_to_guild(new_owner_guild_id, &castle.castle_id)?;
    castle.owner_guild_id = Some(new_owner_guild_id.to_string());
    castle.throne_seal_progress_sec = 0.0;

    Ok(previous_owner)
}

/// Lifecycle state of a scheduled Castle or Conquerable Guild Hall siege.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiegeStatus {
    Scheduled,
    Active,
}

/// Outcome returned when an attacker guild seals a castle's throne and captures it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CastleCaptureOutcome {
    pub castle_id: String,
    pub new_owner_guild_id: String,
    pub previous_owner_guild_id: Option<String>,
    pub next_siege_day: u64,
}

/// Bi-weekly weekend siege coordinator for a single major castle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CastleSiegeSchedule {
    pub castle_id: String,
    /// Scheduled weekend day index (Day 5 = Saturday, Day 6 = Sunday, +14 each cycle).
    pub next_siege_day: u64,
    pub window_start_hour: u8,
    pub window_duration_hours: u8,
    pub status: SiegeStatus,
    pub attacker_guild_ids: Vec<String>,
    pub defender_guild_ids: Vec<String>,
    /// Guild currently channeling the Throne Seal after gate breach.
    pub sealing_guild_id: Option<String>,
}

impl CastleSiegeSchedule {
    /// Create a bi-weekly weekend siege schedule for `castle_id`.
    pub fn new(
        castle_id: impl Into<String>,
        first_weekend_siege_day: u64,
        window_start_hour: u8,
        window_duration_hours: u8,
    ) -> Result<Self, SiegeError> {
        if !Weekday::from_epoch_day(first_weekend_siege_day).is_weekend() {
            return Err(SiegeError::SiegeDayMustBeWeekend {
                day: first_weekend_siege_day,
            });
        }
        if window_duration_hours == 0
            || (window_start_hour as u16) + (window_duration_hours as u16) > 24
        {
            return Err(SiegeError::InvalidSiegeWindow {
                start_hour: window_start_hour,
                duration_hours: window_duration_hours,
            });
        }
        Ok(Self {
            castle_id: castle_id.into(),
            next_siege_day: first_weekend_siege_day,
            window_start_hour,
            window_duration_hours,
            status: SiegeStatus::Scheduled,
            attacker_guild_ids: Vec::new(),
            defender_guild_ids: Vec::new(),
            sealing_guild_id: None,
        })
    }

    /// Returns true if `now` falls within this castle's bi-weekly weekend siege window.
    pub fn is_window_open(&self, now: ServerTime) -> bool {
        is_biweekly_weekend_window_open(
            now,
            self.next_siege_day,
            self.window_start_hour,
            self.window_duration_hours,
        )
    }

    /// Register an attacking guild for the upcoming siege on `castle`.
    pub fn register_attacker(
        &mut self,
        guild_id: &str,
        castle: &CastleState,
        guilds: &GuildAllianceRegistry,
    ) -> Result<(), SiegeError> {
        castle.ensure_active()?;
        let _ = guilds.get_guild(guild_id)?;

        if self.attacker_guild_ids.iter().any(|g| g == guild_id)
            || self.defender_guild_ids.iter().any(|g| g == guild_id)
        {
            return Err(SiegeError::GuildAlreadyRegisteredForSiege {
                guild_id: guild_id.to_string(),
                target_id: castle.castle_id.clone(),
            });
        }

        if let Some(owner_id) = &castle.owner_guild_id {
            if owner_id == guild_id {
                return Err(SiegeError::DefenderCannotAttackOwnHolding {
                    guild_id: guild_id.to_string(),
                    target_id: castle.castle_id.clone(),
                });
            }
            if guilds.are_allied(guild_id, owner_id) {
                let alliance_id = guilds
                    .get_guild(owner_id)?
                    .alliance_id
                    .clone()
                    .unwrap_or_default();
                return Err(SiegeError::AllyCannotAttackAllyHolding {
                    attacker_guild_id: guild_id.to_string(),
                    defender_guild_id: owner_id.clone(),
                    alliance_id,
                    target_id: castle.castle_id.clone(),
                });
            }
        }

        self.attacker_guild_ids.push(guild_id.to_string());
        Ok(())
    }

    /// Register a defending guild (castle owner or allied/mercenary supporter).
    pub fn register_defender(
        &mut self,
        guild_id: &str,
        castle: &CastleState,
        guilds: &GuildAllianceRegistry,
    ) -> Result<(), SiegeError> {
        castle.ensure_active()?;
        let _ = guilds.get_guild(guild_id)?;

        if self.attacker_guild_ids.iter().any(|g| g == guild_id)
            || self.defender_guild_ids.iter().any(|g| g == guild_id)
        {
            return Err(SiegeError::GuildAlreadyRegisteredForSiege {
                guild_id: guild_id.to_string(),
                target_id: castle.castle_id.clone(),
            });
        }

        self.defender_guild_ids.push(guild_id.to_string());
        Ok(())
    }

    /// Return the combined defender roster (current castle owner + registered defenders).
    pub fn effective_defenders(&self, castle: &CastleState) -> Vec<String> {
        let mut roster = Vec::new();
        if let Some(owner) = &castle.owner_guild_id {
            roster.push(owner.clone());
        }
        for guild_id in &self.defender_guild_ids {
            if !roster.contains(guild_id) {
                roster.push(guild_id.clone());
            }
        }
        roster
    }

    /// Begin the live Castle Siege if `now` is inside the scheduled bi-weekly weekend window.
    pub fn start_siege(
        &mut self,
        castle: &mut CastleState,
        now: ServerTime,
    ) -> Result<(), SiegeError> {
        castle.ensure_active()?;
        if self.status == SiegeStatus::Active {
            return Err(SiegeError::SiegeAlreadyInProgress {
                target_id: castle.castle_id.clone(),
            });
        }
        if !self.is_window_open(now) {
            return Err(SiegeError::SiegeWindowClosed {
                day: now.day,
                hour: now.hour,
            });
        }
        if let Some(owner_id) = &castle.owner_guild_id {
            if !self.defender_guild_ids.iter().any(|g| g == owner_id) {
                self.defender_guild_ids.push(owner_id.clone());
            }
        }
        castle.reset_siege_defenses();
        self.sealing_guild_id = None;
        self.status = SiegeStatus::Active;
        Ok(())
    }

    /// Apply siege weapon/player damage to the castle's outer gate from a registered attacker.
    pub fn damage_castle_gate(
        &self,
        castle: &mut CastleState,
        attacker_guild_id: &str,
        damage: u32,
    ) -> Result<u32, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: castle.castle_id.clone(),
            });
        }
        if !self.attacker_guild_ids.iter().any(|g| g == attacker_guild_id) {
            return Err(SiegeError::GuildNotRegisteredAttacker {
                guild_id: attacker_guild_id.to_string(),
                target_id: castle.castle_id.clone(),
            });
        }
        castle.damage_gate(damage)
    }

    /// Channel the Throne Seal on behalf of `attacker_guild_id`.
    /// Requires the outer gate to be destroyed (`gate_hp == 0`); switching the channeling
    /// guild resets progress to `0.0` before advancing.
    pub fn channel_throne_seal(
        &mut self,
        castle: &mut CastleState,
        attacker_guild_id: &str,
        delta_sec: f32,
    ) -> Result<bool, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: castle.castle_id.clone(),
            });
        }
        if !self.attacker_guild_ids.iter().any(|g| g == attacker_guild_id) {
            return Err(SiegeError::GuildNotRegisteredAttacker {
                guild_id: attacker_guild_id.to_string(),
                target_id: castle.castle_id.clone(),
            });
        }
        if !castle.is_gate_destroyed() {
            return Err(SiegeError::GateStillIntact {
                castle_id: castle.castle_id.clone(),
                remaining_gate_hp: castle.gate_hp,
            });
        }

        if self.sealing_guild_id.as_deref() != Some(attacker_guild_id) {
            castle.throne_seal_progress_sec = 0.0;
            self.sealing_guild_id = Some(attacker_guild_id.to_string());
        }

        castle.advance_throne_seal(delta_sec)
    }

    /// Finalize castle capture after gate breach and complete Throne Seal, enforcing
    /// the 1-castle-per-guild limit and scheduling the next bi-weekly weekend siege (+14 days).
    pub fn complete_castle_siege_capture(
        &mut self,
        castle: &mut CastleState,
        guilds: &mut GuildAllianceRegistry,
    ) -> Result<CastleCaptureOutcome, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: castle.castle_id.clone(),
            });
        }
        castle.ensure_active()?;
        if !castle.is_gate_destroyed() {
            return Err(SiegeError::GateStillIntact {
                castle_id: castle.castle_id.clone(),
                remaining_gate_hp: castle.gate_hp,
            });
        }
        if !castle.is_throne_sealed() {
            return Err(SiegeError::ThroneSealIncomplete {
                castle_id: castle.castle_id.clone(),
                progress_sec: castle.throne_seal_progress_sec,
                required_sec: THRONE_SEAL_DURATION_SEC,
            });
        }
        let winner_guild_id = self
            .sealing_guild_id
            .clone()
            .ok_or_else(|| SiegeError::NoSealingGuild {
                target_id: castle.castle_id.clone(),
            })?;

        let previous_owner_guild_id =
            transfer_castle_ownership(castle, &winner_guild_id, guilds)?;

        self.reset_after_siege(castle);

        Ok(CastleCaptureOutcome {
            castle_id: castle.castle_id.clone(),
            new_owner_guild_id: winner_guild_id,
            previous_owner_guild_id,
            next_siege_day: self.next_siege_day,
        })
    }

    /// Conclude an active siege when the weekend window expires without a successful seal,
    /// preserving the defender's ownership and scheduling the next siege in 14 days.
    pub fn conclude_siege_defended(&mut self, castle: &mut CastleState) -> Result<u64, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: castle.castle_id.clone(),
            });
        }
        self.reset_after_siege(castle);
        Ok(self.next_siege_day)
    }

    fn reset_after_siege(&mut self, castle: &mut CastleState) {
        self.next_siege_day = advance_biweekly_siege_day(self.next_siege_day);
        self.status = SiegeStatus::Scheduled;
        self.attacker_guild_ids.clear();
        self.defender_guild_ids.clear();
        self.sealing_guild_id = None;
        castle.reset_siege_defenses();
    }
}

/// Outcome returned when a guild conquers a monthly Conquerable Guild Hall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HallCaptureOutcome {
    pub hall_id: String,
    pub new_owner_guild_id: String,
    pub previous_owner_guild_id: Option<String>,
    pub next_siege_day: u64,
}

/// Monthly (`MONTHLY_HALL_SIEGE_INTERVAL_DAYS = 30`) siege coordinator for a
/// Conquerable Guild Hall stronghold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConquerableHallSiege {
    pub hall_id: String,
    pub name: String,
    pub region_name: String,
    pub owner_guild_id: Option<String>,
    pub next_siege_day: u64,
    pub window_start_hour: u8,
    pub window_duration_hours: u8,
    pub status: SiegeStatus,
    pub gate_hp: u32,
    pub altar_seal_progress_sec: f32,
    pub attacker_guild_ids: Vec<String>,
    pub defender_guild_ids: Vec<String>,
    pub sealing_guild_id: Option<String>,
}

impl ConquerableHallSiege {
    /// Construct a Conquerable Guild Hall siege controller with a 30-day monthly timer.
    pub fn new(
        hall_id: impl Into<String>,
        name: impl Into<String>,
        region_name: impl Into<String>,
        first_siege_day: u64,
        window_start_hour: u8,
        window_duration_hours: u8,
    ) -> Result<Self, SiegeError> {
        if window_duration_hours == 0
            || (window_start_hour as u16) + (window_duration_hours as u16) > 24
        {
            return Err(SiegeError::InvalidSiegeWindow {
                start_hour: window_start_hour,
                duration_hours: window_duration_hours,
            });
        }
        Ok(Self {
            hall_id: hall_id.into(),
            name: name.into(),
            region_name: region_name.into(),
            owner_guild_id: None,
            next_siege_day: first_siege_day,
            window_start_hour,
            window_duration_hours,
            status: SiegeStatus::Scheduled,
            gate_hp: DEFAULT_HALL_GATE_HP,
            altar_seal_progress_sec: 0.0,
            attacker_guild_ids: Vec::new(),
            defender_guild_ids: Vec::new(),
            sealing_guild_id: None,
        })
    }

    /// Returns true if `now` falls within the monthly Guild Hall siege window.
    pub fn is_window_open(&self, now: ServerTime) -> bool {
        is_monthly_hall_window_open(
            now,
            self.next_siege_day,
            self.window_start_hour,
            self.window_duration_hours,
        )
    }

    /// Register an attacker guild for the monthly Conquerable Guild Hall siege.
    pub fn register_attacker(
        &mut self,
        guild_id: &str,
        guilds: &GuildAllianceRegistry,
    ) -> Result<(), SiegeError> {
        let _ = guilds.get_guild(guild_id)?;
        if self.attacker_guild_ids.iter().any(|g| g == guild_id)
            || self.defender_guild_ids.iter().any(|g| g == guild_id)
        {
            return Err(SiegeError::GuildAlreadyRegisteredForSiege {
                guild_id: guild_id.to_string(),
                target_id: self.hall_id.clone(),
            });
        }
        if let Some(owner_id) = &self.owner_guild_id {
            if owner_id == guild_id {
                return Err(SiegeError::DefenderCannotAttackOwnHolding {
                    guild_id: guild_id.to_string(),
                    target_id: self.hall_id.clone(),
                });
            }
            if guilds.are_allied(guild_id, owner_id) {
                let alliance_id = guilds
                    .get_guild(owner_id)?
                    .alliance_id
                    .clone()
                    .unwrap_or_default();
                return Err(SiegeError::AllyCannotAttackAllyHolding {
                    attacker_guild_id: guild_id.to_string(),
                    defender_guild_id: owner_id.clone(),
                    alliance_id,
                    target_id: self.hall_id.clone(),
                });
            }
        }
        self.attacker_guild_ids.push(guild_id.to_string());
        Ok(())
    }

    /// Register a defender guild for the monthly Conquerable Guild Hall siege.
    pub fn register_defender(
        &mut self,
        guild_id: &str,
        guilds: &GuildAllianceRegistry,
    ) -> Result<(), SiegeError> {
        let _ = guilds.get_guild(guild_id)?;
        if self.attacker_guild_ids.iter().any(|g| g == guild_id)
            || self.defender_guild_ids.iter().any(|g| g == guild_id)
        {
            return Err(SiegeError::GuildAlreadyRegisteredForSiege {
                guild_id: guild_id.to_string(),
                target_id: self.hall_id.clone(),
            });
        }
        self.defender_guild_ids.push(guild_id.to_string());
        Ok(())
    }

    /// Start the monthly Guild Hall siege during its scheduled 30-day window.
    pub fn start_siege(&mut self, now: ServerTime) -> Result<(), SiegeError> {
        if self.status == SiegeStatus::Active {
            return Err(SiegeError::SiegeAlreadyInProgress {
                target_id: self.hall_id.clone(),
            });
        }
        if !self.is_window_open(now) {
            return Err(SiegeError::SiegeWindowClosed {
                day: now.day,
                hour: now.hour,
            });
        }
        if let Some(owner_id) = &self.owner_guild_id {
            if !self.defender_guild_ids.iter().any(|g| g == owner_id) {
                self.defender_guild_ids.push(owner_id.clone());
            }
        }
        self.gate_hp = DEFAULT_HALL_GATE_HP;
        self.altar_seal_progress_sec = 0.0;
        self.sealing_guild_id = None;
        self.status = SiegeStatus::Active;
        Ok(())
    }

    /// Damage the Conquerable Guild Hall gate during an active siege.
    pub fn damage_hall_gate(
        &mut self,
        attacker_guild_id: &str,
        damage: u32,
    ) -> Result<u32, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: self.hall_id.clone(),
            });
        }
        if !self.attacker_guild_ids.iter().any(|g| g == attacker_guild_id) {
            return Err(SiegeError::GuildNotRegisteredAttacker {
                guild_id: attacker_guild_id.to_string(),
                target_id: self.hall_id.clone(),
            });
        }
        self.gate_hp = self.gate_hp.saturating_sub(damage);
        Ok(self.gate_hp)
    }

    /// Channel the Guild Hall altar seal after breaching the gate.
    pub fn channel_altar_seal(
        &mut self,
        attacker_guild_id: &str,
        delta_sec: f32,
    ) -> Result<bool, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: self.hall_id.clone(),
            });
        }
        if !self.attacker_guild_ids.iter().any(|g| g == attacker_guild_id) {
            return Err(SiegeError::GuildNotRegisteredAttacker {
                guild_id: attacker_guild_id.to_string(),
                target_id: self.hall_id.clone(),
            });
        }
        if self.gate_hp > 0 {
            return Err(SiegeError::GateStillIntact {
                castle_id: self.hall_id.clone(),
                remaining_gate_hp: self.gate_hp,
            });
        }
        if self.sealing_guild_id.as_deref() != Some(attacker_guild_id) {
            self.altar_seal_progress_sec = 0.0;
            self.sealing_guild_id = Some(attacker_guild_id.to_string());
        }
        let step = delta_sec.max(0.0);
        self.altar_seal_progress_sec =
            (self.altar_seal_progress_sec + step).min(HALL_ALTAR_SEAL_DURATION_SEC);
        Ok(self.altar_seal_progress_sec >= HALL_ALTAR_SEAL_DURATION_SEC)
    }

    /// Complete Guild Hall capture and advance the monthly siege timer (+30 days).
    pub fn complete_hall_capture(&mut self) -> Result<HallCaptureOutcome, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: self.hall_id.clone(),
            });
        }
        if self.gate_hp > 0 {
            return Err(SiegeError::GateStillIntact {
                castle_id: self.hall_id.clone(),
                remaining_gate_hp: self.gate_hp,
            });
        }
        if self.altar_seal_progress_sec < HALL_ALTAR_SEAL_DURATION_SEC {
            return Err(SiegeError::ThroneSealIncomplete {
                castle_id: self.hall_id.clone(),
                progress_sec: self.altar_seal_progress_sec,
                required_sec: HALL_ALTAR_SEAL_DURATION_SEC,
            });
        }
        let new_owner_guild_id =
            self.sealing_guild_id
                .clone()
                .ok_or_else(|| SiegeError::NoSealingGuild {
                    target_id: self.hall_id.clone(),
                })?;
        let previous_owner_guild_id = self.owner_guild_id.replace(new_owner_guild_id.clone());

        self.reset_after_siege();

        Ok(HallCaptureOutcome {
            hall_id: self.hall_id.clone(),
            new_owner_guild_id,
            previous_owner_guild_id,
            next_siege_day: self.next_siege_day,
        })
    }

    /// Conclude an active monthly Guild Hall siege without ownership change (+30 days).
    pub fn conclude_hall_defended(&mut self) -> Result<u64, SiegeError> {
        if self.status != SiegeStatus::Active {
            return Err(SiegeError::SiegeNotInProgress {
                target_id: self.hall_id.clone(),
            });
        }
        self.reset_after_siege();
        Ok(self.next_siege_day)
    }

    fn reset_after_siege(&mut self) {
        self.next_siege_day = advance_monthly_hall_siege_day(self.next_siege_day);
        self.status = SiegeStatus::Scheduled;
        self.gate_hp = DEFAULT_HALL_GATE_HP;
        self.altar_seal_progress_sec = 0.0;
        self.attacker_guild_ids.clear();
        self.defender_guild_ids.clear();
        self.sealing_guild_id = None;
    }
}
