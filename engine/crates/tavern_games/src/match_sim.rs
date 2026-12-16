//! Authoritative deterministic 1v1 turn-based match engine for Chronicles of Veldris.
//!
//! Enforces starting 30 Hero HP, opening hands, mana ramp (+1 per turn up to 10),
//! per-turn card draw (with fatigue), 7-slot unit boards, spell casting, combat
//! keywords (`Taunt`, `Haste`, `Lifesteal`, `Ward`, `Stealth`, `Siege`), and clean
//! victory resolution when either hero falls to `<= 0` HP.

use crate::cards::{CardDef, CardKeyword, CardKind, Deck, DeckError, ElementalSchool};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use thiserror::Error;

/// Starting Hero Health Points for both players in a 1v1 match.
pub const STARTING_HERO_HP: i32 = 30;

/// Maximum Hero Health Points (healing cannot exceed this cap).
pub const MAX_HERO_HP: i32 = 30;

/// Maximum mana crystal pool attainable during a match.
pub const MAX_MANA: u8 = 10;

/// Maximum number of units a player may control on the board simultaneously.
pub const MAX_BOARD_UNITS: usize = 7;

/// Maximum number of cards held in hand before additional draws are burned.
pub const MAX_HAND_SIZE: usize = 10;

/// Opening hand size dealt to the first player before Turn 1's draw.
pub const OPENING_HAND_FIRST_PLAYER: usize = 3;

/// Opening hand size dealt to the second player before their first turn's draw.
pub const OPENING_HAND_SECOND_PLAYER: usize = 4;

/// Bonus hero damage dealt when a `Siege` unit attacks the enemy hero directly.
pub const SIEGE_HERO_BONUS_DAMAGE: i32 = 2;

/// Seat index inside a 1v1 match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerSeat {
    One,
    Two,
}

impl PlayerSeat {
    /// Returns the opposing seat.
    pub fn opponent(self) -> Self {
        match self {
            Self::One => Self::Two,
            Self::Two => Self::One,
        }
    }
}

/// Active unit instance currently deployed on a player's board.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardUnit {
    pub instance_id: u64,
    pub card_id: String,
    pub name: String,
    pub school: ElementalSchool,
    pub attack: i32,
    pub health: i32,
    pub max_health: i32,
    pub taunt: bool,
    pub haste: bool,
    pub lifesteal: bool,
    pub ward: bool,
    pub stealth: bool,
    pub siege: bool,
    pub summoning_sick: bool,
    pub attacked_this_turn: bool,
}

impl BoardUnit {
    fn from_card(instance_id: u64, card: &CardDef, attack: i32, health: i32) -> Self {
        let haste = card.has_keyword(CardKeyword::Haste);
        Self {
            instance_id,
            card_id: card.id.clone(),
            name: card.name.clone(),
            school: card.school,
            attack,
            health,
            max_health: health,
            taunt: card.has_keyword(CardKeyword::Taunt),
            haste,
            lifesteal: card.has_keyword(CardKeyword::Lifesteal),
            ward: card.has_keyword(CardKeyword::Ward),
            stealth: card.has_keyword(CardKeyword::Stealth),
            siege: card.has_keyword(CardKeyword::Siege),
            summoning_sick: !haste,
            attacked_this_turn: false,
        }
    }

    /// Returns `true` if this unit actively enforces `Taunt` (stealth suppresses Taunt).
    pub fn is_active_taunt(&self) -> bool {
        self.taunt && !self.stealth
    }

    /// Returns `true` if this unit is eligible to declare an attack right now.
    pub fn can_attack(&self) -> bool {
        !self.summoning_sick && !self.attacked_this_turn && self.attack > 0
    }
}

/// Per-player authoritative state within a `CardMatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchPlayerState {
    pub player_id: String,
    pub hero_hp: i32,
    pub max_mana: u8,
    pub current_mana: u8,
    pub fatigue_counter: u32,
    pub hand: Vec<CardDef>,
    pub deck: VecDeque<CardDef>,
    pub board: Vec<BoardUnit>,
    pub graveyard: Vec<String>,
}

impl MatchPlayerState {
    fn new(player_id: impl Into<String>, ordered_cards: Vec<CardDef>) -> Self {
        Self {
            player_id: player_id.into(),
            hero_hp: STARTING_HERO_HP,
            max_mana: 0,
            current_mana: 0,
            fatigue_counter: 0,
            hand: Vec::new(),
            deck: VecDeque::from(ordered_cards),
            board: Vec::new(),
            graveyard: Vec::new(),
        }
    }

    fn heal_hero(&mut self, amount: i32) -> i32 {
        if amount <= 0 || self.hero_hp <= 0 {
            return 0;
        }
        let before = self.hero_hp;
        self.hero_hp = (self.hero_hp + amount).min(MAX_HERO_HP);
        (self.hero_hp - before).max(0)
    }
}

/// Target selected when declaring a unit attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttackTarget {
    EnemyHero,
    EnemyUnit(u64),
}

/// Target selected when casting a spell from hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpellTarget {
    EnemyHero,
    FriendlyHero,
    EnemyUnit(u64),
    FriendlyUnit(u64),
}

/// Outcome returned when resolving `play_card`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayOutcome {
    pub card_id: String,
    pub summoned_unit_id: Option<u64>,
}

/// Combat breakdown returned after resolving a unit attack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatSummary {
    pub attacker_id: u64,
    pub damage_dealt_to_target: i32,
    pub retaliation_damage: i32,
    pub siege_hero_damage: i32,
    pub attacker_hero_healed: i32,
    pub defender_hero_healed: i32,
    pub destroyed_unit_ids: Vec<u64>,
}

/// Reason a 1v1 match ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchEndReason {
    HeroDefeated,
    Fatigue,
    Conceded,
}

/// Lifecycle state of a `CardMatch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MatchStatus {
    InProgress,
    Finished {
        winner_id: String,
        loser_id: String,
        reason: MatchEndReason,
    },
}

/// Errors produced by illegal actions or invalid setup in `CardMatch`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MatchError {
    #[error(transparent)]
    InvalidDeck(#[from] DeckError),
    #[error("players in a match must have distinct non-empty IDs")]
    InvalidPlayers,
    #[error("match '{0}' is already finished")]
    MatchAlreadyFinished(String),
    #[error("player '{0}' is not a participant in this match")]
    UnknownPlayer(String),
    #[error("it is currently '{active_player_id}'s turn, not '{attempted_player_id}'s")]
    NotPlayersTurn {
        active_player_id: String,
        attempted_player_id: String,
    },
    #[error("hand index {index} is out of bounds (hand size: {hand_size})")]
    InvalidHandIndex { index: usize, hand_size: usize },
    #[error("insufficient mana: need {required}, have {available}")]
    InsufficientMana { required: u8, available: u8 },
    #[error("card '{card_id}' is a {actual_kind}, cannot be used with this action")]
    WrongCardKind {
        card_id: String,
        actual_kind: &'static str,
    },
    #[error("board is full (maximum {max} units)")]
    BoardFull { max: usize },
    #[error("unit instance {0} not found on expected board")]
    UnitNotFound(u64),
    #[error("unit instance {0} has summoning sickness (requires Haste to attack immediately)")]
    SummoningSickness(u64),
    #[error("unit instance {0} has already attacked this turn")]
    AlreadyAttacked(u64),
    #[error("unit instance {0} has 0 attack and cannot attack")]
    ZeroAttackUnit(u64),
    #[error("cannot bypass an active Taunt unit")]
    BlockedByTaunt,
    #[error("target unit {0} is hidden by Stealth")]
    TargetHasStealth(u64),
    #[error("invalid spell target for '{card_id}': {reason}")]
    InvalidSpellTarget { card_id: String, reason: String },
}

/// Authoritative deterministic 1v1 Chronicles of Veldris match state machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardMatch {
    pub match_id: String,
    pub player_one: MatchPlayerState,
    pub player_two: MatchPlayerState,
    pub current_turn_seat: PlayerSeat,
    pub turn_number: u32,
    pub status: MatchStatus,
    pub next_instance_id: u64,
}

impl CardMatch {
    /// Creates a new 1v1 match using deterministic SplitMix64 deck shuffling seeded by `seed`.
    pub fn new(
        match_id: impl Into<String>,
        player_one_id: impl Into<String>,
        player_one_deck: Deck,
        player_two_id: impl Into<String>,
        player_two_deck: Deck,
        seed: u64,
    ) -> Result<Self, MatchError> {
        player_one_deck.validate()?;
        player_two_deck.validate()?;

        let mut p1_cards = player_one_deck.cards;
        let mut p2_cards = player_two_deck.cards;
        deterministic_shuffle(&mut p1_cards, seed ^ 0x517c_c1b7_2722_0a95);
        deterministic_shuffle(&mut p2_cards, seed.wrapping_add(1) ^ 0x9e37_79b9_7f4a_7c15);

        Self::init_with_card_orders(
            match_id,
            player_one_id,
            p1_cards,
            player_two_id,
            p2_cards,
        )
    }

    /// Creates a new 1v1 match preserving exact deck card order (top card is index 0).
    /// Ideal for deterministic combat simulations and unit tests.
    pub fn new_ordered(
        match_id: impl Into<String>,
        player_one_id: impl Into<String>,
        player_one_deck: Deck,
        player_two_id: impl Into<String>,
        player_two_deck: Deck,
    ) -> Result<Self, MatchError> {
        player_one_deck.validate()?;
        player_two_deck.validate()?;

        Self::init_with_card_orders(
            match_id,
            player_one_id,
            player_one_deck.cards,
            player_two_id,
            player_two_deck.cards,
        )
    }

    fn init_with_card_orders(
        match_id: impl Into<String>,
        player_one_id: impl Into<String>,
        p1_cards: Vec<CardDef>,
        player_two_id: impl Into<String>,
        p2_cards: Vec<CardDef>,
    ) -> Result<Self, MatchError> {
        let p1_id = player_one_id.into();
        let p2_id = player_two_id.into();
        if p1_id.trim().is_empty() || p2_id.trim().is_empty() || p1_id == p2_id {
            return Err(MatchError::InvalidPlayers);
        }

        let mut game = Self {
            match_id: match_id.into(),
            player_one: MatchPlayerState::new(p1_id, p1_cards),
            player_two: MatchPlayerState::new(p2_id, p2_cards),
            current_turn_seat: PlayerSeat::One,
            turn_number: 0,
            status: MatchStatus::InProgress,
            next_instance_id: 1,
        };

        for _ in 0..OPENING_HAND_FIRST_PLAYER {
            game.draw_card_for_seat(PlayerSeat::One);
        }
        for _ in 0..OPENING_HAND_SECOND_PLAYER {
            game.draw_card_for_seat(PlayerSeat::Two);
        }

        game.begin_turn_for_seat(PlayerSeat::One);
        Ok(game)
    }

    /// Returns the seat currently taking their turn.
    pub fn active_seat(&self) -> PlayerSeat {
        self.current_turn_seat
    }

    /// Returns immutable state for the active player.
    pub fn active_player(&self) -> &MatchPlayerState {
        self.player(self.current_turn_seat)
    }

    /// Returns immutable state for the defending/inactive player.
    pub fn opponent_player(&self) -> &MatchPlayerState {
        self.player(self.current_turn_seat.opponent())
    }

    /// Returns immutable state for a seat.
    pub fn player(&self, seat: PlayerSeat) -> &MatchPlayerState {
        match seat {
            PlayerSeat::One => &self.player_one,
            PlayerSeat::Two => &self.player_two,
        }
    }

    /// Looks up player state by `player_id`.
    pub fn player_by_id(&self, player_id: &str) -> Option<&MatchPlayerState> {
        if self.player_one.player_id == player_id {
            Some(&self.player_one)
        } else if self.player_two.player_id == player_id {
            Some(&self.player_two)
        } else {
            None
        }
    }

    /// Returns `true` if the match has concluded.
    pub fn is_finished(&self) -> bool {
        matches!(self.status, MatchStatus::Finished { .. })
    }

    /// Returns the winning `player_id` once the match is finished.
    pub fn winner_id(&self) -> Option<&str> {
        match &self.status {
            MatchStatus::Finished { winner_id, .. } => Some(winner_id.as_str()),
            MatchStatus::InProgress => None,
        }
    }

    /// Current global turn counter (`1` = Player One's first turn, `2` = Player Two's first turn, etc.).
    pub fn turn_number(&self) -> u32 {
        self.turn_number
    }

    /// Plays a `Unit` card from the active player's hand onto their board (max 7 slots).
    pub fn play_unit(&mut self, player_id: &str, hand_index: usize) -> Result<u64, MatchError> {
        let seat = self.ensure_active_player_turn(player_id)?;
        let active = self.player(seat);
        let card = active
            .hand
            .get(hand_index)
            .ok_or(MatchError::InvalidHandIndex {
                index: hand_index,
                hand_size: active.hand.len(),
            })?;

        let (attack, health) = match card.kind {
            CardKind::Unit { attack, health } => (attack, health),
            CardKind::Spell { .. } => {
                return Err(MatchError::WrongCardKind {
                    card_id: card.id.clone(),
                    actual_kind: "Spell",
                });
            }
        };

        if active.current_mana < card.mana_cost {
            return Err(MatchError::InsufficientMana {
                required: card.mana_cost,
                available: active.current_mana,
            });
        }
        if active.board.len() >= MAX_BOARD_UNITS {
            return Err(MatchError::BoardFull {
                max: MAX_BOARD_UNITS,
            });
        }

        let instance_id = self.next_instance_id;
        self.next_instance_id += 1;

        let active_mut = self.player_mut(seat);
        let removed_card = active_mut.hand.remove(hand_index);
        active_mut.current_mana -= removed_card.mana_cost;
        active_mut.board.push(BoardUnit::from_card(
            instance_id,
            &removed_card,
            attack,
            health,
        ));

        Ok(instance_id)
    }

    /// Casts a `Spell` card from the active player's hand onto `target`.
    pub fn cast_spell(
        &mut self,
        player_id: &str,
        hand_index: usize,
        target: SpellTarget,
    ) -> Result<(), MatchError> {
        let seat = self.ensure_active_player_turn(player_id)?;
        let opp_seat = seat.opponent();

        let card = {
            let active = self.player(seat);
            let card = active
                .hand
                .get(hand_index)
                .ok_or(MatchError::InvalidHandIndex {
                    index: hand_index,
                    hand_size: active.hand.len(),
                })?;

            if active.current_mana < card.mana_cost {
                return Err(MatchError::InsufficientMana {
                    required: card.mana_cost,
                    available: active.current_mana,
                });
            }
            card.clone()
        };

        let (damage, heal) = match card.kind {
            CardKind::Spell { damage, heal } => (damage, heal),
            CardKind::Unit { .. } => {
                return Err(MatchError::WrongCardKind {
                    card_id: card.id,
                    actual_kind: "Unit",
                });
            }
        };

        // Validate target completely before mutating mana or hand.
        if damage > 0 {
            match target {
                SpellTarget::EnemyHero => {}
                SpellTarget::EnemyUnit(unit_id) => {
                    let opp = self.player(opp_seat);
                    let unit = opp
                        .board
                        .iter()
                        .find(|u| u.instance_id == unit_id)
                        .ok_or(MatchError::UnitNotFound(unit_id))?;
                    if unit.stealth {
                        return Err(MatchError::TargetHasStealth(unit_id));
                    }
                }
                SpellTarget::FriendlyHero | SpellTarget::FriendlyUnit(_) => {
                    return Err(MatchError::InvalidSpellTarget {
                        card_id: card.id,
                        reason: "damage spells must target an enemy hero or non-stealthed enemy unit"
                            .to_string(),
                    });
                }
            }
        } else {
            // Pure heal spell.
            match target {
                SpellTarget::FriendlyHero => {}
                SpellTarget::FriendlyUnit(unit_id) => {
                    let active = self.player(seat);
                    if !active.board.iter().any(|u| u.instance_id == unit_id) {
                        return Err(MatchError::UnitNotFound(unit_id));
                    }
                }
                SpellTarget::EnemyHero | SpellTarget::EnemyUnit(_) => {
                    return Err(MatchError::InvalidSpellTarget {
                        card_id: card.id,
                        reason: "healing spells must target your own hero or friendly unit"
                            .to_string(),
                    });
                }
            }
        }

        // All validation passed — consume mana and move card to graveyard.
        {
            let active_mut = self.player_mut(seat);
            let spent = active_mut.hand.remove(hand_index);
            active_mut.current_mana -= spent.mana_cost;
            active_mut.graveyard.push(spent.id);
        }

        if damage > 0 {
            match target {
                SpellTarget::EnemyHero => {
                    self.player_mut(opp_seat).hero_hp -= damage;
                }
                SpellTarget::EnemyUnit(unit_id) => {
                    let opp_mut = self.player_mut(opp_seat);
                    if let Some(pos) = opp_mut.board.iter().position(|u| u.instance_id == unit_id) {
                        let unit = &mut opp_mut.board[pos];
                        if unit.ward {
                            unit.ward = false;
                        } else {
                            unit.health -= damage;
                            if unit.health <= 0 {
                                let dead = opp_mut.board.remove(pos);
                                opp_mut.graveyard.push(dead.card_id);
                            }
                        }
                    }
                }
                SpellTarget::FriendlyHero | SpellTarget::FriendlyUnit(_) => {}
            }

            if heal > 0 {
                self.player_mut(seat).heal_hero(heal);
            }
        } else if heal > 0 {
            match target {
                SpellTarget::FriendlyHero => {
                    self.player_mut(seat).heal_hero(heal);
                }
                SpellTarget::FriendlyUnit(unit_id) => {
                    let active_mut = self.player_mut(seat);
                    if let Some(unit) = active_mut
                        .board
                        .iter_mut()
                        .find(|u| u.instance_id == unit_id)
                    {
                        unit.health = (unit.health + heal).min(unit.max_health);
                    }
                }
                SpellTarget::EnemyHero | SpellTarget::EnemyUnit(_) => {}
            }
        }

        self.check_hero_defeat(seat, MatchEndReason::HeroDefeated);
        Ok(())
    }

    /// Unified helper that either summons a `Unit` (with `spell_target = None`) or
    /// casts a `Spell` (requiring `spell_target = Some(...)`).
    pub fn play_card(
        &mut self,
        player_id: &str,
        hand_index: usize,
        spell_target: Option<SpellTarget>,
    ) -> Result<PlayOutcome, MatchError> {
        let seat = self.ensure_active_player_turn(player_id)?;
        let card = self
            .player(seat)
            .hand
            .get(hand_index)
            .ok_or(MatchError::InvalidHandIndex {
                index: hand_index,
                hand_size: self.player(seat).hand.len(),
            })?
            .clone();

        match card.kind {
            CardKind::Unit { .. } => {
                let summoned_id = self.play_unit(player_id, hand_index)?;
                Ok(PlayOutcome {
                    card_id: card.id,
                    summoned_unit_id: Some(summoned_id),
                })
            }
            CardKind::Spell { .. } => {
                let target = spell_target.ok_or_else(|| MatchError::InvalidSpellTarget {
                    card_id: card.id.clone(),
                    reason: "spell requires an explicit SpellTarget".to_string(),
                })?;
                self.cast_spell(player_id, hand_index, target)?;
                Ok(PlayOutcome {
                    card_id: card.id,
                    summoned_unit_id: None,
                })
            }
        }
    }

    /// Declares an attack from a ready friendly board unit against an enemy hero or unit.
    pub fn attack(
        &mut self,
        player_id: &str,
        attacker_instance_id: u64,
        target: AttackTarget,
    ) -> Result<CombatSummary, MatchError> {
        let seat = self.ensure_active_player_turn(player_id)?;
        let opp_seat = seat.opponent();

        let (atk_idx, atk_power, atk_lifesteal, atk_siege) = {
            let active = self.player(seat);
            let idx = active
                .board
                .iter()
                .position(|u| u.instance_id == attacker_instance_id)
                .ok_or(MatchError::UnitNotFound(attacker_instance_id))?;
            let unit = &active.board[idx];
            if unit.summoning_sick {
                return Err(MatchError::SummoningSickness(attacker_instance_id));
            }
            if unit.attacked_this_turn {
                return Err(MatchError::AlreadyAttacked(attacker_instance_id));
            }
            if unit.attack <= 0 {
                return Err(MatchError::ZeroAttackUnit(attacker_instance_id));
            }
            (idx, unit.attack, unit.lifesteal, unit.siege)
        };

        let opp = self.player(opp_seat);
        let has_active_taunt = opp.board.iter().any(|u| u.is_active_taunt());

        let def_idx_opt = match target {
            AttackTarget::EnemyHero => {
                if has_active_taunt {
                    return Err(MatchError::BlockedByTaunt);
                }
                None
            }
            AttackTarget::EnemyUnit(def_id) => {
                let def_idx = opp
                    .board
                    .iter()
                    .position(|u| u.instance_id == def_id)
                    .ok_or(MatchError::UnitNotFound(def_id))?;
                let def = &opp.board[def_idx];
                if def.stealth {
                    return Err(MatchError::TargetHasStealth(def_id));
                }
                if has_active_taunt && !def.is_active_taunt() {
                    return Err(MatchError::BlockedByTaunt);
                }
                Some(def_idx)
            }
        };

        // Mark attacker spent and strip stealth once combat commits.
        {
            let atk_unit = &mut self.player_mut(seat).board[atk_idx];
            atk_unit.attacked_this_turn = true;
            atk_unit.stealth = false;
        }

        let summary = match def_idx_opt {
            None => {
                let total_damage = if atk_siege {
                    atk_power + SIEGE_HERO_BONUS_DAMAGE
                } else {
                    atk_power
                };
                self.player_mut(opp_seat).hero_hp -= total_damage;
                let healed = if atk_lifesteal {
                    self.player_mut(seat).heal_hero(total_damage)
                } else {
                    0
                };
                CombatSummary {
                    attacker_id: attacker_instance_id,
                    damage_dealt_to_target: total_damage,
                    retaliation_damage: 0,
                    siege_hero_damage: if atk_siege { SIEGE_HERO_BONUS_DAMAGE } else { 0 },
                    attacker_hero_healed: healed,
                    defender_hero_healed: 0,
                    destroyed_unit_ids: Vec::new(),
                }
            }
            Some(def_idx) => {
                let (def_id, def_power, def_lifesteal, dmg_to_def, excess_siege) = {
                    let def_unit = &mut self.player_mut(opp_seat).board[def_idx];
                    let def_id = def_unit.instance_id;
                    let def_power = def_unit.attack;
                    let def_lifesteal = def_unit.lifesteal;
                    if def_unit.ward {
                        def_unit.ward = false;
                        (def_id, def_power, def_lifesteal, 0, 0)
                    } else {
                        let hp_before = def_unit.health;
                        def_unit.health -= atk_power;
                        let excess = if atk_siege && atk_power > hp_before {
                            atk_power - hp_before
                        } else {
                            0
                        };
                        (def_id, def_power, def_lifesteal, atk_power, excess)
                    }
                };

                let dmg_to_atk = if def_power > 0 {
                    let atk_unit = &mut self.player_mut(seat).board[atk_idx];
                    if atk_unit.ward {
                        atk_unit.ward = false;
                        0
                    } else {
                        atk_unit.health -= def_power;
                        def_power
                    }
                } else {
                    0
                };

                let attacker_hero_healed = if atk_lifesteal && dmg_to_def > 0 {
                    self.player_mut(seat).heal_hero(dmg_to_def)
                } else {
                    0
                };
                let defender_hero_healed = if def_lifesteal && dmg_to_atk > 0 {
                    self.player_mut(opp_seat).heal_hero(dmg_to_atk)
                } else {
                    0
                };

                if excess_siege > 0 {
                    self.player_mut(opp_seat).hero_hp -= excess_siege;
                }

                let mut destroyed_unit_ids = Vec::new();
                if self.player(opp_seat).board[def_idx].health <= 0 {
                    let dead = self.player_mut(opp_seat).board.remove(def_idx);
                    destroyed_unit_ids.push(dead.instance_id);
                    self.player_mut(opp_seat).graveyard.push(dead.card_id);
                    let _ = def_id;
                }
                if self.player(seat).board[atk_idx].health <= 0 {
                    let dead = self.player_mut(seat).board.remove(atk_idx);
                    destroyed_unit_ids.push(dead.instance_id);
                    self.player_mut(seat).graveyard.push(dead.card_id);
                }

                CombatSummary {
                    attacker_id: attacker_instance_id,
                    damage_dealt_to_target: dmg_to_def,
                    retaliation_damage: dmg_to_atk,
                    siege_hero_damage: excess_siege,
                    attacker_hero_healed,
                    defender_hero_healed,
                    destroyed_unit_ids,
                }
            }
        };

        self.check_hero_defeat(seat, MatchEndReason::HeroDefeated);
        Ok(summary)
    }

    /// Ends the active player's turn and begins the opponent's next turn.
    pub fn end_turn(&mut self, player_id: &str) -> Result<(), MatchError> {
        let seat = self.ensure_active_player_turn(player_id)?;
        let next_seat = seat.opponent();
        self.begin_turn_for_seat(next_seat);
        Ok(())
    }

    /// Forfeits the match on behalf of `player_id`, declaring the opponent winner.
    pub fn concede(&mut self, player_id: &str) -> Result<(), MatchError> {
        if self.is_finished() {
            return Err(MatchError::MatchAlreadyFinished(self.match_id.clone()));
        }
        let losing_seat = if self.player_one.player_id == player_id {
            PlayerSeat::One
        } else if self.player_two.player_id == player_id {
            PlayerSeat::Two
        } else {
            return Err(MatchError::UnknownPlayer(player_id.to_string()));
        };

        let winning_seat = losing_seat.opponent();
        self.status = MatchStatus::Finished {
            winner_id: self.player(winning_seat).player_id.clone(),
            loser_id: self.player(losing_seat).player_id.clone(),
            reason: MatchEndReason::Conceded,
        };
        Ok(())
    }

    fn begin_turn_for_seat(&mut self, seat: PlayerSeat) {
        self.current_turn_seat = seat;
        self.turn_number += 1;

        {
            let active = self.player_mut(seat);
            active.max_mana = (active.max_mana + 1).min(MAX_MANA);
            active.current_mana = active.max_mana;
            for unit in &mut active.board {
                unit.summoning_sick = false;
                unit.attacked_this_turn = false;
            }
        }

        self.draw_card_for_seat(seat);
        self.check_hero_defeat(seat.opponent(), MatchEndReason::Fatigue);
    }

    fn draw_card_for_seat(&mut self, seat: PlayerSeat) {
        let player = self.player_mut(seat);
        if let Some(card) = player.deck.pop_front() {
            if player.hand.len() < MAX_HAND_SIZE {
                player.hand.push(card);
            } else {
                player.graveyard.push(card.id);
            }
        } else {
            player.fatigue_counter += 1;
            player.hero_hp -= player.fatigue_counter as i32;
        }
    }

    fn check_hero_defeat(&mut self, winner_candidate: PlayerSeat, reason: MatchEndReason) {
        if self.is_finished() {
            return;
        }
        let loser_candidate = winner_candidate.opponent();
        if self.player(loser_candidate).hero_hp <= 0 {
            self.status = MatchStatus::Finished {
                winner_id: self.player(winner_candidate).player_id.clone(),
                loser_id: self.player(loser_candidate).player_id.clone(),
                reason,
            };
        } else if self.player(winner_candidate).hero_hp <= 0 {
            self.status = MatchStatus::Finished {
                winner_id: self.player(loser_candidate).player_id.clone(),
                loser_id: self.player(winner_candidate).player_id.clone(),
                reason,
            };
        }
    }

    fn ensure_active_player_turn(&self, player_id: &str) -> Result<PlayerSeat, MatchError> {
        if self.is_finished() {
            return Err(MatchError::MatchAlreadyFinished(self.match_id.clone()));
        }
        if self.player_one.player_id != player_id && self.player_two.player_id != player_id {
            return Err(MatchError::UnknownPlayer(player_id.to_string()));
        }
        let active_seat = self.current_turn_seat;
        let active_id = &self.player(active_seat).player_id;
        if active_id != player_id {
            return Err(MatchError::NotPlayersTurn {
                active_player_id: active_id.clone(),
                attempted_player_id: player_id.to_string(),
            });
        }
        Ok(active_seat)
    }

    fn player_mut(&mut self, seat: PlayerSeat) -> &mut MatchPlayerState {
        match seat {
            PlayerSeat::One => &mut self.player_one,
            PlayerSeat::Two => &mut self.player_two,
        }
    }
}

/// Deterministic SplitMix64 Fisher-Yates shuffle (zero external dependencies).
fn deterministic_shuffle<T>(items: &mut [T], seed: u64) {
    if items.len() <= 1 {
        return;
    }
    let mut state = seed;
    for i in (1..items.len()).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        let j = (z as usize) % (i + 1);
        items.swap(i, j);
    }
}
