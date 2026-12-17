//! Chronicles of Veldris — Tavern Multiplayer Mini-Games, Chess ELO & Rewards.
//!
//! Includes three zero-pay-to-win, Tavern-NPC-learned multiplayer games for
//! **Fate of the Future (World of Veldris)**:
//! 1. **Chronicles of Veldris**: 16-player, 4-round MTG/Hearthstone-style card tournaments.
//! 2. **5v5 Lane Battle**: Dota 2 / LoL-style 3-lane hero clash with Outer/Inner Towers and Ancient Keep.
//! 3. **6v6 Medieval Skirmish**: CS / CoD-style first-to-7 tactical arena with strictly medieval weapons (zero firearms).
//! Plus separate per-game Chess-style ELO (`5000` start), 7 fantasy rank tiers,
//! tiered expanding-window matchmaking, and anti-stall Veldris-calibrated winner gold payouts.

pub mod cards;
pub mod collection;
pub mod elo;
pub mod lane_battle;
pub mod match_sim;
pub mod rewards;
pub mod skins;
pub mod skirmish;
pub mod tournament;

pub use cards::{
    starter_veldris_deck, veldris_card_catalog, CardDef, CardKeyword, CardKind, Deck, DeckError,
    ElementalSchool, TavernGameLearner, TavernLearnerError, TavernLearningRecord,
    MAX_CARD_MANA_COST, MAX_COPIES_PER_CARD, MAX_DECK_SIZE, MIN_DECK_SIZE,
};
pub use collection::{card_rarity_for, CardCollection, CardRarity, CollectionError};
pub use elo::{
    adaptive_k_factor, average_elo, expected_score, named_rank, rank_tier, update_1v1,
    update_team_match, EloDeltaReport, EloError, GameRating, MatchOutcome, MatchedTeams,
    PlayerTavernRatings, QueuedPlayer, RankTier, TavernEloRegistry, TavernGameKind, TeamEloResult,
    TieredMatchmaker, HIGH_TIER_ELO_THRESHOLD, INITIAL_MATCHMAKING_WINDOW, K_FACTOR_HIGH_TIER,
    K_FACTOR_PROVISIONAL, K_FACTOR_STANDARD, MATCHMAKING_STEP_INTERVAL_SECS,
    MATCHMAKING_WINDOW_STEP, MAX_MATCHMAKING_WINDOW, MIN_ELO, PROVISIONAL_GAMES_THRESHOLD,
    STARTING_ELO,
};
pub use lane_battle::{
    veldris_lane_hero_roster, HeroRole, KeepDamageOutcome, LaneBattleError, LaneBattleMatch,
    LaneBattleSettlement, LaneBattleStatus, LaneDefenseState, LaneHeroDef, LaneId,
    LanePlayerState, LaneTeam, TeamCitadelState, TowerDamageOutcome, TowerTier,
    ANCIENT_KEEP_MAX_HP, INNER_TOWER_MAX_HP, LANE_BATTLE_TEAM_SIZE, LANE_BATTLE_TOTAL_PLAYERS,
    OUTER_TOWER_MAX_HP,
};
pub use match_sim::{
    AttackTarget, BoardUnit, CardMatch, CombatSummary, MatchEndReason, MatchError,
    MatchPlayerState, MatchStatus, PlayOutcome, PlayerSeat, SpellTarget, MAX_BOARD_UNITS,
    MAX_HAND_SIZE, MAX_HERO_HP, MAX_MANA, OPENING_HAND_FIRST_PLAYER,
    OPENING_HAND_SECOND_PLAYER, SIEGE_HERO_BONUS_DAMAGE, STARTING_HERO_HP,
};
pub use rewards::{
    compute_winner_payout, economy_window, tier_prestige_multiplier, tier_prestige_multiplier_bps,
    GameEconomyWindow, RewardPayout, ANTI_AFK_MIN_MATCH_SECONDS, CARD_TOURNAMENT_GOLD_PER_MIN,
    CARD_TOURNAMENT_MAX_BONUS_ROUNDS, CARD_TOURNAMENT_MAX_SECONDS, CARD_TOURNAMENT_MIN_SECONDS,
    CARD_TOURNAMENT_ROUND_BONUS, LANE_BATTLE_GOLD_PER_MIN, LANE_BATTLE_MAX_BONUS_ROUNDS,
    LANE_BATTLE_MAX_SECONDS, LANE_BATTLE_MIN_SECONDS, LANE_BATTLE_ROUND_BONUS,
    MAX_PRESTIGE_MULTIPLIER_BPS, MIN_PRESTIGE_MULTIPLIER_BPS, SKIRMISH_GOLD_PER_MIN,
    SKIRMISH_MAX_BONUS_ROUNDS, SKIRMISH_MAX_SECONDS, SKIRMISH_MIN_SECONDS, SKIRMISH_ROUND_BONUS,
};
pub use skins::{
    find_rating_skin, skins_for_game, veldris_rating_skin_catalog, PlayerSkinLocker, RatingSkinDef,
    SkinCategory, SkinError, COSMETICS_ZERO_STAT_BONUS, ELO_MILESTONE_GILDED,
    ELO_MILESTONE_MYTHRIL, ELO_MILESTONE_SILVER, ELO_MILESTONE_SOVEREIGN, SKIN_ELO_MILESTONES,
};
pub use skirmish::{
    MedievalWeapon, MedievalWeaponSpec, ObjectiveCaptureOutcome, RoundWinReason, SkirmishError,
    SkirmishMatch, SkirmishPlayerState, SkirmishRoundSummary, SkirmishSettlement, SkirmishStatus,
    SkirmishStrikeOutcome, SkirmishTeam, ROUND_OBJECTIVE_CAPTURE_GOAL, SKIRMISH_MAX_ROUNDS,
    SKIRMISH_PLAYER_MAX_HP, SKIRMISH_ROUNDS_TO_WIN, SKIRMISH_TEAM_SIZE, SKIRMISH_TOTAL_PLAYERS,
    ZERO_FIREARMS,
};
pub use tournament::{
    BracketMatch, CardTournament, RoundProgress, TournamentError, TournamentPayout,
    TournamentRegistrationOutcome, TournamentStatus, DEFAULT_TOURNAMENT_GOLD_POOL,
    TAVERN_CHAMPION_TITLE, TOURNAMENT_PLAYER_COUNT, TOURNAMENT_TOTAL_ROUNDS,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn custom_card(
        id: &str,
        mana_cost: u8,
        kind: CardKind,
        keywords: Vec<CardKeyword>,
    ) -> CardDef {
        CardDef {
            id: id.to_string(),
            name: format!("Test Card {id}"),
            school: ElementalSchool::Martial,
            mana_cost,
            kind,
            keywords,
            lore_caption: format!("Chronicle entry for {id}."),
        }
    }

    fn uniform_test_deck(card: CardDef) -> Deck {
        // 10 distinct card IDs x 2 copies = 20 cards, placing `card` twice at top (`0`, `1`),
        // and low-cost fillers after so opening draws always see `card`.
        let mut cards = vec![card.clone(), card];
        for i in 1..=9 {
            let filler = custom_card(
                &format!("filler_{i}"),
                1,
                CardKind::Unit {
                    attack: 1,
                    health: 2,
                },
                vec![],
            );
            cards.push(filler.clone());
            cards.push(filler);
        }
        Deck::new("Deterministic Combat Deck", cards).expect("20-card deck should validate")
    }

    fn deck_from_front_cards(front_cards: Vec<CardDef>) -> Deck {
        let mut cards = front_cards;
        let mut idx = 1;
        while cards.len() < MIN_DECK_SIZE {
            let filler = custom_card(
                &format!("pad_{idx}"),
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            );
            cards.push(filler.clone());
            if cards.len() < MIN_DECK_SIZE {
                cards.push(filler);
            }
            idx += 1;
        }
        Deck::new("Custom Ordered Deck", cards).expect("padded deck should validate")
    }

    fn train_players(count: usize) -> (TavernGameLearner, Vec<String>) {
        let mut learner = TavernGameLearner::new();
        let mut players = Vec::with_capacity(count);
        for i in 1..=count {
            let pid = format!("veldris_player_{i:02}");
            let npc = if i % 2 == 0 {
                "valenford_innkeeper_bren"
            } else {
                "durnwick_tavernkeep_marta"
            };
            learner
                .learn_from_tavern_npc(&pid, npc)
                .expect("valid player and tavern NPC should succeed");
            players.push(pid);
        }
        (learner, players)
    }

    #[test]
    fn tavern_npc_learning_gates_and_idempotency() {
        let mut learner = TavernGameLearner::new();
        assert_eq!(learner.learned_player_count(), 0);
        assert!(!learner.has_learned("aria"));

        assert_eq!(
            learner.learn_from_tavern_npc("", "innkeeper_bren"),
            Err(TavernLearnerError::EmptyPlayerId)
        );
        assert_eq!(
            learner.learn_from_tavern_npc("aria", "   "),
            Err(TavernLearnerError::EmptyTavernNpcId)
        );

        assert_eq!(
            learner.learn_from_tavern_npc("aria", "innkeeper_bren"),
            Ok(true)
        );
        assert!(learner.has_learned("aria"));
        assert_eq!(learner.learned_player_count(), 1);

        // Second conversation with another innkeeper is idempotent and preserves first record.
        assert_eq!(
            learner.learn_from_tavern_npc("aria", "alderwatch_host"),
            Ok(false)
        );
        let record = learner.learning_record("aria").unwrap();
        assert_eq!(record.tavern_npc_id, "innkeeper_bren");
    }

    #[test]
    fn deck_validation_enforces_min_size_copy_limit_and_zero_p2w_pool() {
        let starter = starter_veldris_deck();
        assert_eq!(starter.len(), MIN_DECK_SIZE);
        assert!(starter.validate().is_ok());
        assert!(starter.validate_official_pool().is_ok());

        // Under 20 cards rejected.
        let too_small = Deck::new("Short", starter.cards[..19].to_vec());
        assert_eq!(
            too_small,
            Err(DeckError::TooFewCards {
                deck_name: "Short".to_string(),
                actual: 19,
                min: MIN_DECK_SIZE,
            })
        );

        // 3 copies of one card rejected even at size 20.
        let mut three_copies = starter.cards.clone();
        three_copies[19] = three_copies[0].clone();
        let copy_err = Deck::new("TooManyCopies", three_copies).unwrap_err();
        assert_eq!(
            copy_err,
            DeckError::TooManyCopies {
                card_id: starter.cards[0].id.clone(),
                copies: 3,
                max: MAX_COPIES_PER_CARD,
            }
        );

        // Stat-tampered card rejected by zero-P2W official pool validator.
        let mut tampered = starter.clone();
        tampered.cards[0].kind = CardKind::Unit {
            attack: 99,
            health: 99,
        };
        assert!(matches!(
            tampered.validate_official_pool(),
            Err(DeckError::InconsistentCardDefinition { .. })
        ));
        tampered.cards[1].kind = CardKind::Unit {
            attack: 99,
            health: 99,
        };
        assert!(matches!(
            tampered.validate_official_pool(),
            Err(DeckError::InvalidCardDefinition { .. })
        ));

        // Invalid unit health <= 0 rejected.
        let broken_card = custom_card(
            "broken",
            1,
            CardKind::Unit {
                attack: 2,
                health: 0,
            },
            vec![],
        );
        assert!(matches!(
            broken_card.validate(),
            Err(DeckError::InvalidCardDefinition { .. })
        ));
    }

    #[test]
    fn match_initialization_mana_ramp_draw_and_board_slot_cap() {
        let zero_cost_wisp = custom_card(
            "wisp",
            0,
            CardKind::Unit {
                attack: 1,
                health: 1,
            },
            vec![],
        );
        let deck_one = deck_from_front_cards(vec![
            zero_cost_wisp.clone(),
            zero_cost_wisp,
            custom_card(
                "wisp_b",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_b",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_c",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_c",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_d",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_d",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
            custom_card(
                "wisp_e",
                0,
                CardKind::Unit {
                    attack: 1,
                    health: 1,
                },
                vec![],
            ),
        ]);
        let deck_two = starter_veldris_deck();

        let mut game = CardMatch::new_ordered("m1", "p1", deck_one, "p2", deck_two).unwrap();
        assert_eq!(game.player_one.hero_hp, STARTING_HERO_HP);
        assert_eq!(game.player_two.hero_hp, STARTING_HERO_HP);
        assert_eq!(game.player_one.max_mana, 1);
        assert_eq!(game.player_one.current_mana, 1);
        // Opening hand 3 + Turn 1 draw 1 = 4 cards for P1; 4 opening cards for P2.
        assert_eq!(game.player_one.hand.len(), OPENING_HAND_FIRST_PLAYER + 1);
        assert_eq!(game.player_two.hand.len(), OPENING_HAND_SECOND_PLAYER);

        // Summon 4 zero-cost units on Turn 1, then advance turns to verify mana ramp up to 10 & board cap 7.
        for _ in 0..4 {
            game.play_unit("p1", 0).unwrap();
        }
        assert_eq!(game.player_one.board.len(), 4);

        // Cycle turns until P1 reaches turn 12 (max mana capped at 10) and hand refills.
        for _ in 0..11 {
            game.end_turn("p1").unwrap();
            assert!(game.player_two.max_mana <= MAX_MANA);
            game.end_turn("p2").unwrap();
            assert!(game.player_one.max_mana <= MAX_MANA);
        }
        assert_eq!(game.player_one.max_mana, MAX_MANA);
        assert_eq!(game.player_two.max_mana, MAX_MANA);

        // Summon 3 more units to hit exact 7-unit cap.
        for _ in 0..3 {
            game.play_unit("p1", 0).unwrap();
        }
        assert_eq!(game.player_one.board.len(), MAX_BOARD_UNITS);

        // 8th unit rejected without mutating hand or mana.
        let mana_before = game.player_one.current_mana;
        let hand_before = game.player_one.hand.len();
        assert_eq!(
            game.play_unit("p1", 0),
            Err(MatchError::BoardFull {
                max: MAX_BOARD_UNITS
            })
        );
        assert_eq!(game.player_one.current_mana, mana_before);
        assert_eq!(game.player_one.hand.len(), hand_before);
    }

    #[test]
    fn summoning_sickness_and_haste_combat() {
        let slow_knight = custom_card(
            "slow_knight",
            1,
            CardKind::Unit {
                attack: 2,
                health: 3,
            },
            vec![],
        );
        let haste_rider = custom_card(
            "haste_rider",
            1,
            CardKind::Unit {
                attack: 2,
                health: 2,
            },
            vec![CardKeyword::Haste],
        );

        let d1 = uniform_test_deck(slow_knight);
        let d2 = uniform_test_deck(haste_rider);
        let mut game = CardMatch::new_ordered("m_haste", "p1", d1, "p2", d2).unwrap();

        let slow_id = game.play_unit("p1", 0).unwrap();
        assert_eq!(
            game.attack("p1", slow_id, AttackTarget::EnemyHero),
            Err(MatchError::SummoningSickness(slow_id))
        );
        game.end_turn("p1").unwrap();

        // Player Two plays a Haste unit and attacks immediately on its summon turn.
        let haste_id = game.play_unit("p2", 0).unwrap();
        let summary = game
            .attack("p2", haste_id, AttackTarget::EnemyHero)
            .unwrap();
        assert_eq!(summary.damage_dealt_to_target, 2);
        assert_eq!(game.player_one.hero_hp, 28);

        // Cannot attack twice in the same turn.
        assert_eq!(
            game.attack("p2", haste_id, AttackTarget::EnemyHero),
            Err(MatchError::AlreadyAttacked(haste_id))
        );

        // Back to Player One: summoning sickness is cleared.
        game.end_turn("p2").unwrap();
        let p1_hit = game
            .attack("p1", slow_id, AttackTarget::EnemyHero)
            .unwrap();
        assert_eq!(p1_hit.damage_dealt_to_target, 2);
        assert_eq!(game.player_two.hero_hp, 28);
    }

    #[test]
    fn taunt_and_stealth_targeting_rules() {
        let haste_striker = custom_card(
            "striker",
            1,
            CardKind::Unit {
                attack: 2,
                health: 4,
            },
            vec![CardKeyword::Haste],
        );
        let stealth_taunt = custom_card(
            "shadow_guard",
            1,
            CardKind::Unit {
                attack: 2,
                health: 3,
            },
            vec![CardKeyword::Stealth, CardKeyword::Taunt],
        );
        let plain_taunt = custom_card(
            "gate_guard",
            1,
            CardKind::Unit {
                attack: 1,
                health: 4,
            },
            vec![CardKeyword::Taunt],
        );
        let fire_bolt = custom_card(
            "bolt",
            1,
            CardKind::Spell { damage: 2, heal: 0 },
            vec![],
        );

        let d1 = deck_from_front_cards(vec![
            haste_striker.clone(),
            haste_striker,
            fire_bolt.clone(),
            fire_bolt,
        ]);
        let d2 = deck_from_front_cards(vec![stealth_taunt, plain_taunt]);

        let mut game = CardMatch::new_ordered("m_taunt", "p1", d1, "p2", d2).unwrap();
        game.end_turn("p1").unwrap();

        // P2 plays stealthed taunt on Turn 1.
        let shadow_id = game.play_unit("p2", 0).unwrap();
        game.end_turn("p2").unwrap();

        // P1 now has 2 mana: plays Haste striker and tries to hit Hero -> allowed because P2's Taunt is Stealthed!
        let striker_id = game.play_unit("p1", 0).unwrap();
        assert_eq!(
            game.cast_spell("p1", 1, SpellTarget::EnemyUnit(shadow_id)),
            Err(MatchError::TargetHasStealth(shadow_id))
        );
        assert_eq!(
            game.attack("p1", striker_id, AttackTarget::EnemyUnit(shadow_id)),
            Err(MatchError::TargetHasStealth(shadow_id))
        );
        game.attack("p1", striker_id, AttackTarget::EnemyHero)
            .unwrap();
        assert_eq!(game.player_two.hero_hp, 28);
        game.end_turn("p1").unwrap();

        // P2 attacks with shadow_guard -> breaks Stealth, activating its Taunt! Also plays plain_taunt.
        game.attack("p2", shadow_id, AttackTarget::EnemyHero)
            .unwrap();
        let gate_id = game.play_unit("p2", 0).unwrap();
        game.end_turn("p2").unwrap();

        // P1 plays a second Haste striker -> cannot hit EnemyHero while active Taunts stand!
        let striker2_id = game.play_unit("p1", 0).unwrap();
        assert_eq!(
            game.attack("p1", striker2_id, AttackTarget::EnemyHero),
            Err(MatchError::BlockedByTaunt)
        );
        // Must hit one of the active Taunt defenders (e.g. shadow_guard or gate_guard).
        let trade = game
            .attack("p1", striker2_id, AttackTarget::EnemyUnit(gate_id))
            .unwrap();
        assert_eq!(trade.damage_dealt_to_target, 2);
    }

    #[test]
    fn ward_lifesteal_and_siege_combat_mechanics() {
        let siege_leech = custom_card(
            "siege_leech",
            1,
            CardKind::Unit {
                attack: 5,
                health: 5,
            },
            vec![
                CardKeyword::Haste,
                CardKeyword::Lifesteal,
                CardKeyword::Siege,
            ],
        );
        let ward_defender = custom_card(
            "ward_knight",
            1,
            CardKind::Unit {
                attack: 2,
                health: 3,
            },
            vec![CardKeyword::Ward, CardKeyword::Haste],
        );
        let ping_spell = custom_card("ping", 1, CardKind::Spell { damage: 1, heal: 0 }, vec![]);

        let d1 = deck_from_front_cards(vec![
            siege_leech.clone(),
            siege_leech,
            ping_spell.clone(),
        ]);
        let d2 = uniform_test_deck(ward_defender);

        let mut game = CardMatch::new_ordered("m_kw", "p1", d1, "p2", d2).unwrap();
        game.end_turn("p1").unwrap();

        // P2 plays Ward unit and chips P1 hero for 2 HP (P1 hero -> 28 HP).
        let ward_id = game.play_unit("p2", 0).unwrap();
        game.attack("p2", ward_id, AttackTarget::EnemyHero)
            .unwrap();
        assert_eq!(game.player_one.hero_hp, 28);
        game.end_turn("p2").unwrap();

        // P1 plays Siege+Lifesteal+Haste unit (1 mana) and attacks Ward defender:
        // Ward absorbs full 5 damage -> 0 damage dealt, 0 Lifesteal heal, 0 Siege spillover; attacker takes 2 retaliation (28 HP stays 28, unit HP -> 3).
        let atk_id = game.play_unit("p1", 0).unwrap();
        let hit1 = game
            .attack("p1", atk_id, AttackTarget::EnemyUnit(ward_id))
            .unwrap();
        assert_eq!(hit1.damage_dealt_to_target, 0);
        assert_eq!(hit1.siege_hero_damage, 0);
        assert_eq!(hit1.attacker_hero_healed, 0);
        assert_eq!(hit1.retaliation_damage, 2);
        assert_eq!(game.player_one.hero_hp, 28);
        assert!(!game.player_two.board[0].ward);

        // Next P1 turn: damage P1 hero down via spell/attack? No, P1 hero is at 28, play second Siege+Lifesteal unit and kill the unwarded 2/3 defender!
        // Excess Siege damage = 5 - 3 = 2 to Enemy Hero; Lifesteal heals P1 hero by 2 (28 -> 30 cap)!
        game.end_turn("p1").unwrap();
        game.end_turn("p2").unwrap();

        let atk2_id = game.play_unit("p1", 0).unwrap();
        let hit2 = game
            .attack("p1", atk2_id, AttackTarget::EnemyUnit(ward_id))
            .unwrap();
        assert_eq!(hit2.damage_dealt_to_target, 5);
        assert_eq!(hit2.siege_hero_damage, 2);
        assert_eq!(hit2.attacker_hero_healed, 2); // Capped at MAX_HERO_HP (30)
        assert_eq!(game.player_one.hero_hp, 30);
        assert_eq!(game.player_two.hero_hp, 28);
        assert!(hit2.destroyed_unit_ids.contains(&ward_id));

        // First Siege unit attacks EnemyHero directly -> deals 5 + 2 (SIEGE_HERO_BONUS_DAMAGE) = 7 damage!
        let direct = game
            .attack("p1", atk_id, AttackTarget::EnemyHero)
            .unwrap();
        assert_eq!(direct.damage_dealt_to_target, 7);
        assert_eq!(direct.siege_hero_damage, SIEGE_HERO_BONUS_DAMAGE);
        assert_eq!(game.player_two.hero_hp, 21);
    }

    #[test]
    fn spell_casting_damage_heal_and_drain() {
        let bolt = custom_card("bolt", 1, CardKind::Spell { damage: 4, heal: 0 }, vec![]);
        let mend = custom_card("mend", 1, CardKind::Spell { damage: 0, heal: 6 }, vec![]);
        let drain = custom_card("drain", 1, CardKind::Spell { damage: 3, heal: 3 }, vec![]);
        let ward_unit = custom_card(
            "warder",
            1,
            CardKind::Unit {
                attack: 2,
                health: 4,
            },
            vec![CardKeyword::Ward],
        );

        let d1 = deck_from_front_cards(vec![bolt, mend, drain, ward_unit.clone()]);
        let d2 = deck_from_front_cards(vec![bolt_copy(), ward_unit]);

        let mut game = CardMatch::new_ordered("m_spell", "p1", d1, "p2", d2).unwrap();

        // Cast offensive bolt at EnemyHero (1 mana -> P2 at 26 HP).
        game.cast_spell("p1", 0, SpellTarget::EnemyHero).unwrap();
        assert_eq!(game.player_two.hero_hp, 26);
        // Insufficient mana for second spell right now.
        assert_eq!(
            game.cast_spell("p1", 0, SpellTarget::FriendlyHero),
            Err(MatchError::InsufficientMana {
                required: 1,
                available: 0
            })
        );
        game.end_turn("p1").unwrap();

        // P2 casts bolt at P1 hero (P1 -> 26 HP), ends turn.
        game.cast_spell("p2", 0, SpellTarget::EnemyHero).unwrap();
        assert_eq!(game.player_one.hero_hp, 26);
        game.end_turn("p2").unwrap();

        // P1 has 2 mana: wrong target on heal spell is rejected cleanly without spending mana.
        assert!(matches!(
            game.cast_spell("p1", 0, SpellTarget::EnemyHero),
            Err(MatchError::InvalidSpellTarget { .. })
        ));
        assert_eq!(game.player_one.current_mana, 2);

        // Cast Mend on FriendlyHero (26 + 6 capped at 30) and Drain on EnemyHero (P2 26 -> 23, P1 stays 30).
        game.cast_spell("p1", 0, SpellTarget::FriendlyHero).unwrap();
        assert_eq!(game.player_one.hero_hp, 30);
        game.cast_spell("p1", 0, SpellTarget::EnemyHero).unwrap();
        assert_eq!(game.player_two.hero_hp, 23);
        assert_eq!(game.player_one.hero_hp, 30);

        // End P1 turn (0/2 mana left); P2 summons Ward unit (`p2_ward_id`), then P1 summons via `play_card`.
        game.end_turn("p1").unwrap();
        let p2_ward_id = game.play_unit("p2", 0).unwrap();
        assert!(game
            .player_two
            .board
            .iter()
            .any(|u| u.instance_id == p2_ward_id && u.ward));

        game.end_turn("p2").unwrap();
        let p1_unit = game
            .play_card("p1", 0, None)
            .unwrap()
            .summoned_unit_id
            .unwrap();
        assert!(game.player_one.board.iter().any(|u| u.instance_id == p1_unit));
    }

    #[test]
    fn friendly_unit_heal_spell_respects_max_health() {
        let fighter = custom_card(
            "fighter",
            1,
            CardKind::Unit {
                attack: 2,
                health: 5,
            },
            vec![CardKeyword::Haste],
        );
        let defender = custom_card(
            "defender",
            1,
            CardKind::Unit {
                attack: 3,
                health: 4,
            },
            vec![],
        );
        let mend = custom_card("mend", 1, CardKind::Spell { damage: 0, heal: 4 }, vec![]);

        let d1 = deck_from_front_cards(vec![fighter, mend]);
        let d2 = uniform_test_deck(defender);
        let mut game = CardMatch::new_ordered("m_unit_heal", "p1", d1, "p2", d2).unwrap();

        game.end_turn("p1").unwrap();
        let def_id = game.play_unit("p2", 0).unwrap();
        game.end_turn("p2").unwrap();

        // P1 has 2 mana: summon 2/5 Haste fighter, hit 3/4 defender (fighter goes 5 -> 2 HP), then heal +4 capped at 5!
        let f_id = game.play_unit("p1", 0).unwrap();
        game.attack("p1", f_id, AttackTarget::EnemyUnit(def_id))
            .unwrap();
        assert_eq!(game.player_one.board[0].health, 2);

        game.play_card("p1", 0, Some(SpellTarget::FriendlyUnit(f_id)))
            .unwrap();
        assert_eq!(game.player_one.board[0].health, 5);
    }

    fn bolt_copy() -> CardDef {
        custom_card("p2_bolt", 1, CardKind::Spell { damage: 4, heal: 0 }, vec![])
    }

    #[test]
    fn hero_defeat_and_fatigue_end_match_cleanly() {
        let lethal_bolt = custom_card(
            "pyro",
            1,
            CardKind::Spell {
                damage: 30,
                heal: 0,
            },
            vec![],
        );
        let d1 = uniform_test_deck(lethal_bolt);
        let d2 = starter_veldris_deck();

        let mut game = CardMatch::new_ordered("m_lethal", "p1", d1, "p2", d2).unwrap();
        game.cast_spell("p1", 0, SpellTarget::EnemyHero).unwrap();

        assert!(game.is_finished());
        assert_eq!(game.winner_id(), Some("p1"));
        assert_eq!(
            game.status,
            MatchStatus::Finished {
                winner_id: "p1".to_string(),
                loser_id: "p2".to_string(),
                reason: MatchEndReason::HeroDefeated,
            }
        );
        assert_eq!(
            game.end_turn("p1"),
            Err(MatchError::MatchAlreadyFinished("m_lethal".to_string()))
        );

        // Fatigue victory test: empty both 20-card decks by passing turns.
        let mut fatigue_match = CardMatch::new(
            "m_fatigue",
            "p1",
            starter_veldris_deck(),
            "p2",
            starter_veldris_deck(),
            42,
        )
        .unwrap();

        let mut turns = 0;
        while !fatigue_match.is_finished() && turns < 100 {
            let active = fatigue_match.active_player().player_id.clone();
            fatigue_match.end_turn(&active).unwrap();
            turns += 1;
        }
        assert!(fatigue_match.is_finished());
        assert!(matches!(
            fatigue_match.status,
            MatchStatus::Finished {
                reason: MatchEndReason::Fatigue,
                ..
            }
        ));
    }

    #[test]
    fn tournament_rejects_untrained_and_duplicates_and_autostarts_on_16th() {
        let (learner, players) = train_players(16);
        let mut tourney = CardTournament::new(
            "valenford_cup_1",
            "Valenford Hearth Cup",
            DEFAULT_TOURNAMENT_GOLD_POOL,
        );

        // Untrained player rejected before registration.
        assert_eq!(
            tourney.register_player("outsider_untrained", &learner),
            Err(TournamentError::PlayerNotTrainedByTavernNpc(
                "outsider_untrained".to_string()
            ))
        );

        // First 15 trained players keep registration open.
        for (idx, player) in players[..15].iter().enumerate() {
            let outcome = tourney.register_player(player, &learner).unwrap();
            assert_eq!(outcome.registered_count, idx + 1);
            assert!(!outcome.auto_started);
            assert_eq!(outcome.current_round, None);
        }
        assert_eq!(tourney.status, TournamentStatus::RegistrationOpen);
        assert!(tourney.matches.is_empty());

        // Duplicate player rejected.
        assert_eq!(
            tourney.register_player(&players[0], &learner),
            Err(TournamentError::DuplicatePlayer(players[0].clone()))
        );

        // 16th player triggers automatic Round 1 start with 8 matches!
        let sixteenth = tourney.register_player(&players[15], &learner).unwrap();
        assert_eq!(sixteenth.registered_count, TOURNAMENT_PLAYER_COUNT);
        assert!(sixteenth.auto_started);
        assert_eq!(sixteenth.current_round, Some(1));
        assert_eq!(
            tourney.status,
            TournamentStatus::InProgress { current_round: 1 }
        );
        assert_eq!(tourney.matches_for_round(1).len(), 8);

        // 17th trained player rejected once full/started.
        let mut extra_learner = learner;
        extra_learner
            .learn_from_tavern_npc("late_player_17", "innkeeper_bren")
            .unwrap();
        assert_eq!(
            tourney.register_player("late_player_17", &extra_learner),
            Err(TournamentError::RegistrationClosed)
        );
    }

    #[test]
    fn tournament_validates_participants_and_round_integrity() {
        let (learner, players) = train_players(16);
        let mut tourney = CardTournament::new("cup_val", "Validation Cup", 1_000);
        for player in &players {
            tourney.register_player(player, &learner).unwrap();
        }

        let first_match = tourney.matches_for_round(1)[0].clone();

        // Unknown match rejected.
        assert_eq!(
            tourney.report_match_result("no_such_match", &first_match.player_one),
            Err(TournamentError::MatchNotFound("no_such_match".to_string()))
        );

        // Non-participant winner rejected.
        assert_eq!(
            tourney.report_match_result(&first_match.match_id, &players[10]),
            Err(TournamentError::InvalidMatchParticipant {
                match_id: first_match.match_id.clone(),
                winner_id: players[10].clone(),
            })
        );

        // Valid winner succeeds; duplicate report on same match rejected.
        tourney
            .report_match_result(&first_match.match_id, &first_match.player_one)
            .unwrap();
        assert_eq!(
            tourney.report_match_result(&first_match.match_id, &first_match.player_one),
            Err(TournamentError::MatchAlreadyReported(
                first_match.match_id.clone()
            ))
        );
    }

    #[test]
    fn full_16_player_4_round_tournament_to_crowned_champion() {
        let (learner, players) = train_players(16);
        let mut tourney = CardTournament::new("veldris_open_1", "Veldris Grand Tavern Open", 1_000);
        assert_eq!(TOURNAMENT_PLAYER_COUNT, 16);
        assert_eq!(TOURNAMENT_TOTAL_ROUNDS, 4);

        for player in &players {
            tourney.register_player(player, &learner).unwrap();
        }

        // Round 1 (8 matches / 16 players) -> Round 2 (4 matches / 8 players)
        let r1_ids: Vec<(String, String)> = tourney
            .matches_for_round(1)
            .into_iter()
            .map(|m| (m.match_id.clone(), m.player_one.clone()))
            .collect();
        assert_eq!(r1_ids.len(), 8);
        for (idx, (mid, winner)) in r1_ids.iter().enumerate() {
            let progress = tourney.report_match_result(mid, winner).unwrap();
            if idx < 7 {
                assert!(!progress.round_completed);
                assert_eq!(progress.advanced_to_round, None);
            } else {
                assert!(progress.round_completed);
                assert_eq!(progress.advanced_to_round, Some(2));
            }
        }
        assert_eq!(
            tourney.status,
            TournamentStatus::InProgress { current_round: 2 }
        );
        assert_eq!(tourney.matches_for_round(2).len(), 4);

        // Reporting a Round 1 match while in Round 2 fails.
        assert!(matches!(
            tourney.report_match_result(&r1_ids[0].0, &r1_ids[0].1),
            Err(TournamentError::MatchNotInActiveRound {
                match_round: 1,
                current_round: 2,
                ..
            })
        ));

        // Round 2 (4 matches) -> Round 3 (2 matches)
        let r2_ids: Vec<(String, String)> = tourney
            .matches_for_round(2)
            .into_iter()
            .map(|m| (m.match_id.clone(), m.player_two.clone()))
            .collect();
        for (mid, winner) in &r2_ids {
            tourney.report_match_result(mid, winner).unwrap();
        }
        assert_eq!(
            tourney.status,
            TournamentStatus::InProgress { current_round: 3 }
        );
        assert_eq!(tourney.matches_for_round(3).len(), 2);

        // Round 3 (2 matches) -> Round 4 Final (1 match)
        let r3_ids: Vec<(String, String)> = tourney
            .matches_for_round(3)
            .into_iter()
            .map(|m| (m.match_id.clone(), m.player_one.clone()))
            .collect();
        for (mid, winner) in &r3_ids {
            tourney.report_match_result(mid, winner).unwrap();
        }
        assert_eq!(
            tourney.status,
            TournamentStatus::InProgress { current_round: 4 }
        );
        assert_eq!(tourney.matches_for_round(4).len(), 1);

        // Round 4 Final (1 match) -> Crown Champion!
        let final_match = tourney.matches_for_round(4)[0].clone();
        let expected_champion = final_match.player_one.clone();
        let expected_runner_up = final_match.player_two.clone();

        let final_progress = tourney
            .report_match_result(&final_match.match_id, &expected_champion)
            .unwrap();
        assert!(final_progress.round_completed);
        assert_eq!(final_progress.advanced_to_round, None);
        assert_eq!(
            final_progress.champion_crowned.as_deref(),
            Some(expected_champion.as_str())
        );

        assert_eq!(tourney.status, TournamentStatus::Completed);
        assert_eq!(tourney.champion.as_deref(), Some(expected_champion.as_str()));
        assert_eq!(tourney.champion_title.as_deref(), Some(TAVERN_CHAMPION_TITLE));
        assert_eq!(tourney.matches.len(), 15);

        let payout = tourney.champion_payout().unwrap();
        assert_eq!(payout.champion_id, expected_champion);
        assert_eq!(payout.runner_up_id, expected_runner_up);
        assert_eq!(payout.champion_gold, 700);
        assert_eq!(payout.runner_up_gold, 300);
        assert_eq!(payout.total_prize_pool, 1_000);
        assert!(payout.zero_pay_to_win);
    }

    #[test]
    fn tournament_executes_real_card_match_and_serde_roundtrip() {
        let (learner, players) = train_players(16);
        let mut tourney = CardTournament::new("cup_live", "Live Tavern Cup", 500);
        for player in &players {
            tourney.register_player(player, &learner).unwrap();
        }

        let r1_m1_id = tourney.matches_for_round(1)[0].match_id.clone();
        let mut live_match = tourney.spawn_card_match(&r1_m1_id, 777).unwrap();

        // Play out a full autonomous 1v1 starter-deck match until a hero falls naturally.
        let mut safety_turns = 0;
        while !live_match.is_finished() && safety_turns < 80 {
            let active_id = live_match.active_player().player_id.clone();

            // Play affordable cards from hand greedily.
            loop {
                if live_match.is_finished() {
                    break;
                }
                let playable = {
                    let active = live_match.active_player();
                    active
                        .hand
                        .iter()
                        .enumerate()
                        .find(|(_, c)| {
                            c.mana_cost <= active.current_mana
                                && (c.is_spell() || active.board.len() < MAX_BOARD_UNITS)
                        })
                        .map(|(i, c)| (i, c.kind))
                };
                let Some((idx, kind)) = playable else {
                    break;
                };
                match kind {
                    CardKind::Unit { .. } => {
                        live_match.play_unit(&active_id, idx).unwrap();
                    }
                    CardKind::Spell { damage, .. } => {
                        let target = if damage > 0 {
                            SpellTarget::EnemyHero
                        } else {
                            SpellTarget::FriendlyHero
                        };
                        live_match.cast_spell(&active_id, idx, target).unwrap();
                    }
                }
            }

            // Attack with all ready units, prioritizing active enemy Taunt units first.
            loop {
                if live_match.is_finished() {
                    break;
                }
                let next_attacker = live_match
                    .active_player()
                    .board
                    .iter()
                    .find(|u| u.can_attack())
                    .map(|u| u.instance_id);
                let Some(atk_id) = next_attacker else {
                    break;
                };
                let target = live_match
                    .opponent_player()
                    .board
                    .iter()
                    .find(|u| u.is_active_taunt())
                    .map(|u| AttackTarget::EnemyUnit(u.instance_id))
                    .unwrap_or(AttackTarget::EnemyHero);
                live_match.attack(&active_id, atk_id, target).unwrap();
            }

            if !live_match.is_finished() {
                live_match.end_turn(&active_id).unwrap();
            }
            safety_turns += 1;
        }
        assert!(live_match.is_finished());

        let progress = tourney.report_card_match(&r1_m1_id, &live_match).unwrap();
        assert_eq!(Some(progress.winner_id.as_str()), live_match.winner_id());

        // Verify JSON serialization round-trips cleanly.
        let match_json = serde_json::to_string(&live_match).unwrap();
        let match_decoded: CardMatch = serde_json::from_str(&match_json).unwrap();
        assert_eq!(live_match, match_decoded);

        let tourney_json = serde_json::to_string(&tourney).unwrap();
        let tourney_decoded: CardTournament = serde_json::from_str(&tourney_json).unwrap();
        assert_eq!(tourney, tourney_decoded);
    }

    #[test]
    fn elo_starts_at_5000_with_strict_per_game_isolation_and_floor() {
        let mut profile = PlayerTavernRatings::new("aria_veldris");
        for game in TavernGameKind::all() {
            let r = profile.rating(game);
            assert_eq!(r.elo, STARTING_ELO);
            assert_eq!(STARTING_ELO, 5000);
            assert_eq!(r.peak_elo, 5000);
            assert_eq!(r.games_played, 0);
        }

        // Winning in LaneBattle5v5 must leave CardTournament and MedievalSkirmish6v6 untouched.
        let mut opponent = PlayerTavernRatings::new("durn_opponent");
        let (aria_delta, opp_delta) = update_1v1(
            &mut profile,
            &mut opponent,
            TavernGameKind::LaneBattle5v5,
            MatchOutcome::Win,
        )
        .unwrap();
        assert_eq!(aria_delta.delta, 20);
        assert_eq!(opp_delta.delta, -20);
        assert_eq!(profile.rating(TavernGameKind::LaneBattle5v5).elo, 5020);
        assert_eq!(profile.rating(TavernGameKind::LaneBattle5v5).peak_elo, 5020);
        assert_eq!(profile.rating(TavernGameKind::CardTournament).elo, 5000);
        assert_eq!(profile.rating(TavernGameKind::MedievalSkirmish6v6).elo, 5000);

        // Verify MIN_ELO (1000) floor holds even under severe repeated losses.
        let mut floored = GameRating::with_elo(1005);
        floored.apply_match(1005, MatchOutcome::Loss);
        assert_eq!(floored.elo, MIN_ELO);
        assert_eq!(MIN_ELO, 1000);
    }

    #[test]
    fn chess_elo_upset_vs_favored_gains_and_adaptive_k_factors() {
        assert!((expected_score(5000, 5000) - 0.5).abs() < 1e-9);
        assert!(expected_score(5400, 5000) > 0.90);
        assert!(expected_score(5000, 5400) < 0.10);

        // Adaptive K-factor tiers: K=40 provisional (<10), K=32 standard, K=24 high tier (>=5800).
        assert_eq!(adaptive_k_factor(5000, 0), 40.0);
        assert_eq!(adaptive_k_factor(5900, 9), 40.0);
        assert_eq!(adaptive_k_factor(5200, 10), 32.0);
        assert_eq!(adaptive_k_factor(5799, 25), 32.0);
        assert_eq!(adaptive_k_factor(5800, 10), 24.0);

        // Underdog winning vs higher-rated opponent gains strictly more than favorite winning vs lower-rated.
        let mut underdog = PlayerTavernRatings::new("underdog");
        underdog.rating_mut(TavernGameKind::CardTournament).elo = 4800;
        let mut favorite = PlayerTavernRatings::new("favorite");
        favorite.rating_mut(TavernGameKind::CardTournament).elo = 5200;

        let (upset_gain, favorite_loss) = update_1v1(
            &mut underdog,
            &mut favorite,
            TavernGameKind::CardTournament,
            MatchOutcome::Win,
        )
        .unwrap();

        let mut favorite2 = PlayerTavernRatings::new("favorite2");
        favorite2.rating_mut(TavernGameKind::CardTournament).elo = 5200;
        let mut underdog2 = PlayerTavernRatings::new("underdog2");
        underdog2.rating_mut(TavernGameKind::CardTournament).elo = 4800;

        let (favored_gain, underdog_loss) = update_1v1(
            &mut favorite2,
            &mut underdog2,
            TavernGameKind::CardTournament,
            MatchOutcome::Win,
        )
        .unwrap();

        assert!(upset_gain.delta > favored_gain.delta);
        assert!(favorite_loss.delta < underdog_loss.delta); // losing to lower-rated costs more!
        assert_eq!(upset_gain.delta, -favorite_loss.delta);
    }

    #[test]
    fn named_ranks_cover_all_7_tiers_uniquely_per_game() {
        let samples = [
            (4199, RankTier::Tier1Novice),
            (4200, RankTier::Tier2Initiate),
            (4600, RankTier::Tier3Adept),
            (5000, RankTier::Tier4Silver),
            (5400, RankTier::Tier5Gilded),
            (5800, RankTier::Tier6Mythril),
            (6200, RankTier::Tier7Sovereign),
        ];

        let expected_cards = [
            "Tavern Novice",
            "Copper Scribe",
            "Iron Dealer",
            "Silver Chronicler",
            "Gilded Archivist",
            "Mythril Oracle",
            "Grand Archon of the Table",
        ];
        let expected_lane = [
            "Ash Scout",
            "Iron Vanguard",
            "Bronze Tactician",
            "Silver Commander",
            "Golden Warlord",
            "Mythril Strategos",
            "Sovereign General",
        ];
        let expected_skirmish = [
            "Straw-Target Recruit",
            "Fletcher's Hand",
            "Quiver-Guard",
            "Silver Marksman",
            "Gilded Deadeye",
            "Mythril Longbow",
            "Phantom Sovereign",
        ];

        for (idx, (elo, expected_tier)) in samples.iter().enumerate() {
            assert_eq!(rank_tier(*elo), *expected_tier);
            assert_eq!(named_rank(TavernGameKind::CardTournament, *elo), expected_cards[idx]);
            assert_eq!(named_rank(TavernGameKind::LaneBattle5v5, *elo), expected_lane[idx]);
            assert_eq!(
                named_rank(TavernGameKind::MedievalSkirmish6v6, *elo),
                expected_skirmish[idx]
            );
        }
    }

    #[test]
    fn team_elo_updates_5v5_and_6v6_using_opposing_team_average() {
        let mut team_a: Vec<PlayerTavernRatings> = (1..=5)
            .map(|i| {
                let mut p = PlayerTavernRatings::new(format!("dawn_{i}"));
                p.rating_mut(TavernGameKind::LaneBattle5v5).elo = 4800 + (i as i32 * 50); // 4850..5050, avg 4950
                p
            })
            .collect();
        let mut team_b: Vec<PlayerTavernRatings> = (1..=5)
            .map(|i| {
                let mut p = PlayerTavernRatings::new(format!("dusk_{i}"));
                p.rating_mut(TavernGameKind::LaneBattle5v5).elo = 5250; // avg 5250
                p
            })
            .collect();

        let result = update_team_match(
            &mut team_a,
            &mut team_b,
            TavernGameKind::LaneBattle5v5,
            MatchOutcome::Win,
        )
        .unwrap();

        assert_eq!(result.team_a_avg_elo_before, 4950);
        assert_eq!(result.team_b_avg_elo_before, 5250);
        assert_eq!(result.team_a_updates.len(), 5);
        assert_eq!(result.team_b_updates.len(), 5);
        // Lower-rated Dawn member gains more than higher-rated Dawn member against the same 5250 team average.
        assert!(result.team_a_updates[0].delta > result.team_a_updates[4].delta);
        assert!(result.team_b_updates.iter().all(|u| u.delta < 0));

        // Wrong team size rejected cleanly.
        let mut bad_a: Vec<PlayerTavernRatings> = (1..=5)
            .map(|i| PlayerTavernRatings::new(format!("w_{i}")))
            .collect();
        let mut bad_b: Vec<PlayerTavernRatings> = (1..=6)
            .map(|i| PlayerTavernRatings::new(format!("r_{i}")))
            .collect();
        assert!(matches!(
            update_team_match(
                &mut bad_a,
                &mut bad_b,
                TavernGameKind::MedievalSkirmish6v6,
                MatchOutcome::Win
            ),
            Err(EloError::InvalidTeamSize { expected: 6, .. })
        ));
    }

    #[test]
    fn tiered_matchmaker_expands_window_and_balances_teams() {
        assert_eq!(TieredMatchmaker::allowed_elo_window(0), 150);
        assert_eq!(TieredMatchmaker::allowed_elo_window(15), 200);
        assert_eq!(TieredMatchmaker::allowed_elo_window(30), 250);
        assert_eq!(TieredMatchmaker::allowed_elo_window(135), 600);
        assert_eq!(TieredMatchmaker::allowed_elo_window(600), 600);

        let mut mm = TieredMatchmaker::new();
        // Two players 250 ELO apart cannot pair at t=0 (±150), wait 30s (±250) -> pair!
        mm.enqueue("p1", TavernGameKind::CardTournament, 5000, 0).unwrap();
        mm.enqueue("p2", TavernGameKind::CardTournament, 5250, 0).unwrap();
        assert!(mm.try_match(TavernGameKind::CardTournament).is_none());

        mm.advance_wait_time(15); // ±200 still < 250
        assert!(mm.try_match(TavernGameKind::CardTournament).is_none());

        mm.advance_wait_time(15); // ±250 matches!
        let matched_1v1 = mm.try_match(TavernGameKind::CardTournament).unwrap();
        assert_eq!(matched_1v1.max_elo_spread, 250);
        assert_eq!(mm.queue_len(TavernGameKind::CardTournament), 0);

        // Players > 600 ELO apart never match even after huge wait.
        mm.enqueue("low", TavernGameKind::CardTournament, 4400, 500).unwrap();
        mm.enqueue("high", TavernGameKind::CardTournament, 5100, 500).unwrap();
        assert!(mm.try_match(TavernGameKind::CardTournament).is_none());

        // 10 players queued for 5v5 LaneBattle are balanced into near-equal average ELO teams.
        let elos = [4920, 4940, 4960, 4980, 5000, 5010, 5020, 5040, 5050, 5060];
        for (idx, elo) in elos.iter().enumerate() {
            mm.enqueue(
                format!("moba_{idx}"),
                TavernGameKind::LaneBattle5v5,
                *elo,
                0,
            )
            .unwrap();
        }
        let moba_match = mm.try_match(TavernGameKind::LaneBattle5v5).unwrap();
        assert_eq!(moba_match.team_a.len(), 5);
        assert_eq!(moba_match.team_b.len(), 5);
        assert!((moba_match.team_a_avg_elo - moba_match.team_b_avg_elo).abs() <= 5);
    }

    #[test]
    fn rewards_enforce_anti_afk_anti_stall_prestige_and_winner_only_gold() {
        // Under 60s blocked by anti-AFK guard -> 0 gold.
        let afk = compute_winner_payout(TavernGameKind::LaneBattle5v5, 45, 5000, 1);
        assert!(afk.was_anti_afk_blocked);
        assert_eq!(afk.winner_gold, 0);
        assert_eq!(afk.loser_gold, 0);
        assert!(afk.zero_pay_to_win);

        // Fast 7-minute stomp and 60-second quick match pay strictly proportional to actual time
        // (NEVER upward-clamped to 10m, eliminating 60s collusion gold-printer inflation!).
        let stomp = compute_winner_payout(TavernGameKind::LaneBattle5v5, 420, 5000, 1);
        let exact_min = compute_winner_payout(TavernGameKind::LaneBattle5v5, 600, 5000, 1);
        let sixty_sec = compute_winner_payout(TavernGameKind::LaneBattle5v5, 60, 5000, 0);
        assert_eq!(stomp.effective_seconds, 420);
        assert!(stomp.winner_gold < exact_min.winner_gold);
        assert_eq!(sixty_sec.effective_seconds, 60);
        assert!(sixty_sec.winner_gold < stomp.winner_gold / 4);
        assert!(!stomp.was_anti_stall_clamped);

        // 3-hour stall in 5v5 clamps down to 45 minutes max window.
        let stalled = compute_winner_payout(TavernGameKind::LaneBattle5v5, 10_800, 5000, 3);
        let exact_max = compute_winner_payout(TavernGameKind::LaneBattle5v5, 2_700, 5000, 3);
        assert!(stalled.was_anti_stall_clamped);
        assert_eq!(stalled.effective_seconds, LANE_BATTLE_MAX_SECONDS);
        assert_eq!(stalled.winner_gold, exact_max.winner_gold);
        assert!(exact_max.winner_gold < 3_500); // Calibrated well below 10,000g banker cap

        // Higher rank tier grants modest 1.00x..=1.25x prestige bonus.
        let novice = compute_winner_payout(TavernGameKind::MedievalSkirmish6v6, 900, 4000, 7);
        let sovereign = compute_winner_payout(TavernGameKind::MedievalSkirmish6v6, 900, 6300, 7);
        assert_eq!(novice.prestige_multiplier_bps, 10_000);
        assert_eq!(sovereign.prestige_multiplier_bps, 12_500);
        assert!(sovereign.winner_gold > novice.winner_gold);
        assert_eq!(sovereign.loser_gold, 0);
    }

    #[test]
    fn lane_battle_5v5_enforces_tavern_learning_draft_towers_keep_elo_and_payout() {
        let (learner, players) = train_players(10);
        let dawn = players[..5].to_vec();
        let dusk = players[5..].to_vec();

        // Untrained player rejected.
        let mut bad_dusk = dusk.clone();
        bad_dusk[4] = "untrained_rogue".to_string();
        assert_eq!(
            LaneBattleMatch::new("lane_bad", dawn.clone(), bad_dusk, &learner),
            Err(LaneBattleError::PlayerNotTrainedByTavernNpc(
                "untrained_rogue".to_string()
            ))
        );

        let mut match_5v5 =
            LaneBattleMatch::new("veldris_lane_1", dawn.clone(), dusk.clone(), &learner).unwrap();
        assert_eq!(match_5v5.status, LaneBattleStatus::HeroDraft);

        // Explicit zero-P2W hero draft + duplicate hero rejection.
        let roster = veldris_lane_hero_roster();
        assert!(roster.len() >= 10);
        assert!(roster.iter().all(|h| h.zero_pay_to_win));

        let started = match_5v5
            .draft_hero(&dawn[0], "kaelen_dawnblade", LaneId::Top)
            .unwrap();
        assert!(!started);
        assert_eq!(
            match_5v5.draft_hero(&dusk[0], "kaelen_dawnblade", LaneId::Top),
            Err(LaneBattleError::HeroAlreadyDrafted(
                "kaelen_dawnblade".to_string()
            ))
        );

        match_5v5.auto_draft_remaining().unwrap();
        assert_eq!(match_5v5.status, LaneBattleStatus::InProgress);

        // Ancient Keep cannot be damaged before at least one lane's Outer & Inner towers fall.
        assert_eq!(
            match_5v5.damage_ancient_keep(&dawn[0], 500, 30),
            Err(LaneBattleError::KeepProtectedByTowers)
        );

        // PvP takedown + Mid Outer -> Mid Inner -> Ancient Keep siege over 22 minutes (1320s).
        match_5v5
            .record_hero_kill(&dawn[1], &dusk[1], &[dawn[0].clone()], 420, 300)
            .unwrap();
        match_5v5.advance_time(120).unwrap();

        let outer = match_5v5
            .damage_tower(&dawn[1], LaneId::Mid, OUTER_TOWER_MAX_HP, 360)
            .unwrap();
        assert_eq!(outer.tier_hit, TowerTier::Outer);
        assert!(outer.tower_destroyed);

        let inner = match_5v5
            .damage_tower(&dawn[1], LaneId::Mid, INNER_TOWER_MAX_HP, 300)
            .unwrap();
        assert_eq!(inner.tier_hit, TowerTier::Inner);
        assert!(inner.tower_destroyed);

        let keep = match_5v5
            .damage_ancient_keep(&dawn[0], ANCIENT_KEEP_MAX_HP, 240)
            .unwrap();
        assert!(keep.keep_destroyed);
        assert_eq!(match_5v5.winner_team(), Some(LaneTeam::Dawn));
        assert_eq!(match_5v5.elapsed_seconds, 1_320);

        // Settle ELO and gold payouts.
        let mut ratings = TavernEloRegistry::new();
        let settlement = match_5v5.settle_match(&mut ratings).unwrap();
        assert!(settlement.zero_pay_to_win);
        assert_eq!(settlement.winning_team, LaneTeam::Dawn);
        assert!(settlement.winner_payout.winner_gold > 1_000);
        for pid in &dawn {
            assert_eq!(settlement.per_player_gold[pid], settlement.winner_payout.winner_gold);
            assert!(ratings.elo_of(pid, TavernGameKind::LaneBattle5v5) > STARTING_ELO);
            assert_eq!(ratings.elo_of(pid, TavernGameKind::CardTournament), STARTING_ELO);
        }
        for pid in &dusk {
            assert_eq!(settlement.per_player_gold[pid], 0);
            assert!(ratings.elo_of(pid, TavernGameKind::LaneBattle5v5) < STARTING_ELO);
        }

        // Double settlement rejected; JSON round-trip clean.
        assert_eq!(
            match_5v5.settle_match(&mut ratings),
            Err(LaneBattleError::AlreadySettled("veldris_lane_1".to_string()))
        );
        let json = serde_json::to_string(&match_5v5).unwrap();
        let decoded: LaneBattleMatch = serde_json::from_str(&json).unwrap();
        assert_eq!(match_5v5, decoded);
    }

    #[test]
    fn skirmish_6v6_strictly_medieval_zero_firearms_first_to_7_and_settlement() {
        assert!(ZERO_FIREARMS);
        for weapon in MedievalWeapon::all() {
            assert!(!weapon.is_firearm());
            assert!(weapon.is_period_medieval());
            assert!(!weapon.spec().is_firearm);
        }

        let (learner, players) = train_players(12);
        let wardens = players[..6].to_vec();
        let raiders = players[6..].to_vec();

        let mut skirmish =
            SkirmishMatch::new("veldris_skirmish_1", wardens.clone(), raiders.clone(), &learner)
                .unwrap();

        // SmokeFlask cannot direct-strike; equips and deploys tactical smoke cover cleanly.
        assert_eq!(
            skirmish.attack_player(&wardens[0], &raiders[0], MedievalWeapon::SmokeFlask, 5),
            Err(SkirmishError::UtilityWeaponCannotStrike)
        );
        skirmish.throw_smoke_flask(&wardens[5], 15).unwrap();

        // Round 1: Raiders win by eliminating Wardens, testing buckler block + ranged heavy crossbow.
        skirmish
            .equip_weapon(&wardens[0], MedievalWeapon::BucklerAndShortSword)
            .unwrap();
        let hit = skirmish
            .attack_player(
                &raiders[0],
                &wardens[0],
                MedievalWeapon::HeavyCrossbow,
                10,
            )
            .unwrap();
        // HeavyCrossbow base 70, buckler halved to 7 -> 63, halved by active smoke -> 31 damage!
        assert_eq!(hit.damage_dealt, 31);

        // Raiders finish off Round 1 via objective capture.
        let cap = skirmish
            .advance_objective_capture(&raiders[1], ROUND_OBJECTIVE_CAPTURE_GOAL, 60)
            .unwrap();
        assert!(cap.round_completed);
        assert_eq!(skirmish.raiders_rounds, 1);

        // Wardens win 7 consecutive rounds: 1 via 6-man elimination, 6 via Citadel Banner capture!
        for target_idx in 0..SKIRMISH_TEAM_SIZE {
            skirmish
                .attack_player(
                    &wardens[0],
                    &raiders[target_idx],
                    MedievalWeapon::HeavyCrossbow,
                    12,
                )
                .unwrap();
            let finish = skirmish
                .attack_player(
                    &wardens[1],
                    &raiders[target_idx],
                    MedievalWeapon::Longbow,
                    12,
                )
                .unwrap();
            assert!(finish.target_eliminated);
            if target_idx == SKIRMISH_TEAM_SIZE - 1 {
                assert!(finish.round_completed);
                assert_eq!(finish.round_winner, Some(SkirmishTeam::Wardens));
            }
        }

        for _ in 0..6 {
            skirmish.throw_smoke_flask(&wardens[5], 20).unwrap();
            skirmish
                .advance_objective_capture(&wardens[2], 75, 95)
                .unwrap();
        }

        assert_eq!(skirmish.wardens_rounds, SKIRMISH_ROUNDS_TO_WIN);
        assert_eq!(skirmish.winner_team(), Some(SkirmishTeam::Wardens));

        let mut ratings = TavernEloRegistry::new();
        let settlement = skirmish.settle_match(&mut ratings).unwrap();
        assert!(settlement.zero_firearms);
        assert!(settlement.zero_pay_to_win);
        assert_eq!(settlement.winning_team, SkirmishTeam::Wardens);
        assert_eq!(settlement.wardens_rounds, 7);
        assert_eq!(settlement.raiders_rounds, 1);
        for pid in &wardens {
            assert_eq!(settlement.per_player_gold[pid], settlement.winner_payout.winner_gold);
            assert!(settlement.per_player_gold[pid] > 500);
            assert!(ratings.elo_of(pid, TavernGameKind::MedievalSkirmish6v6) > STARTING_ELO);
        }
        for pid in &raiders {
            assert_eq!(settlement.per_player_gold[pid], 0);
            assert!(ratings.elo_of(pid, TavernGameKind::MedievalSkirmish6v6) < STARTING_ELO);
        }

        let json = serde_json::to_string(&skirmish).unwrap();
        let decoded: SkirmishMatch = serde_json::from_str(&json).unwrap();
        assert_eq!(skirmish, decoded);
    }

    #[test]
    fn matchmaker_to_skirmish_and_card_tournament_elo_integration() {
        let (learner, players) = train_players(16);
        let mut ratings = TavernEloRegistry::new();
        let mut mm = TieredMatchmaker::new();

        // Queue 12 players for 6v6 Medieval Skirmish and verify balanced match formation + settlement.
        for pid in &players[..12] {
            mm.enqueue_from_registry(pid.clone(), TavernGameKind::MedievalSkirmish6v6, &ratings, 0)
                .unwrap();
        }
        let teams = mm.try_match(TavernGameKind::MedievalSkirmish6v6).unwrap();
        assert_eq!(teams.team_a.len(), 6);
        assert_eq!(teams.team_b.len(), 6);
        assert_eq!(teams.team_a_avg_elo, STARTING_ELO);
        assert_eq!(teams.team_b_avg_elo, STARTING_ELO);

        let w_ids: Vec<String> = teams.team_a.into_iter().map(|p| p.player_id).collect();
        let r_ids: Vec<String> = teams.team_b.into_iter().map(|p| p.player_id).collect();
        let mut sk = SkirmishMatch::new("mm_skirmish", w_ids.clone(), r_ids.clone(), &learner).unwrap();
        for _ in 0..7 {
            sk.advance_objective_capture(&w_ids[0], 100, 90).unwrap();
        }
        let sk_settled = sk.settle_match(&mut ratings).unwrap();
        assert!(sk_settled.winner_payout.winner_gold > 0);

        // CardTournament 1v1 ELO updates remain independent from Skirmish ELO.
        let (p1_rep, p2_rep) = ratings
            .record_1v1(
                TavernGameKind::CardTournament,
                &players[0],
                &players[1],
                MatchOutcome::Win,
            )
            .unwrap();
        assert_eq!(p1_rep.elo_before, STARTING_ELO);
        assert_eq!(p1_rep.rank_before, "Silver Chronicler");
        assert!(p1_rep.delta > 0);
        assert!(p2_rep.delta < 0);

        let card_payout = compute_winner_payout(
            TavernGameKind::CardTournament,
            40 * 60,
            ratings.elo_of(&players[0], TavernGameKind::CardTournament),
            4,
        );
        assert!(card_payout.winner_gold > 2_500);
        assert_eq!(card_payout.loser_gold, 0);
    }

    #[test]
    fn rating_skins_catalog_is_strictly_cosmetic_medieval_and_covers_all_elo_milestones() {
        assert!(COSMETICS_ZERO_STAT_BONUS);
        assert_eq!(SKIN_ELO_MILESTONES, [5000, 5400, 5800, 6200]);

        let catalog = veldris_rating_skin_catalog();
        assert!(!catalog.is_empty());

        for skin in &catalog {
            assert!(skin.validate().is_ok(), "invalid skin: {}", skin.skin_id);
            assert!(skin.stat_bonus_zero);
            assert!(skin.is_strictly_cosmetic());
            assert!(SKIN_ELO_MILESTONES.contains(&skin.required_elo));

            if skin.category == SkinCategory::SkirmishWeaponSkin {
                let weapon = skin
                    .weapon_target
                    .expect("weapon skin must name a medieval weapon");
                assert!(!weapon.is_firearm());
                assert!(weapon.is_period_medieval());
                assert!(!weapon.spec().is_utility_smoke);
            }
        }

        // Verify every ranked ELO milestone (5000, 5400, 5800, 6200) has skins in both
        // 5v5 Lane Battle and 6v6 Medieval Skirmish (weapon + player armor).
        for milestone in SKIN_ELO_MILESTONES {
            assert!(catalog.iter().any(|s| {
                s.category == SkinCategory::LaneHeroSkin && s.required_elo == milestone
            }));
            assert!(catalog.iter().any(|s| {
                s.category == SkinCategory::SkirmishWeaponSkin && s.required_elo == milestone
            }));
            assert!(catalog.iter().any(|s| {
                s.category == SkinCategory::SkirmishPlayerSkin && s.required_elo == milestone
            }));
        }

        // Confirm all 5 lethal medieval skirmish weapons (zero guns) have weapon skins.
        let lethal_weapons = [
            MedievalWeapon::Longbow,
            MedievalWeapon::HeavyCrossbow,
            MedievalWeapon::ThrowingJavelin,
            MedievalWeapon::BucklerAndShortSword,
            MedievalWeapon::TwinDaggers,
        ];
        for weapon in lethal_weapons {
            assert!(
                catalog
                    .iter()
                    .any(|s| s.category == SkinCategory::SkirmishWeaponSkin
                        && s.weapon_target == Some(weapon)),
                "missing skirmish weapon skin for {weapon:?}"
            );
        }

        // Tampered non-zero stat bonus skin is rejected by validator.
        let mut p2w_skin = catalog[0].clone();
        p2w_skin.stat_bonus_zero = false;
        assert!(matches!(
            p2w_skin.validate(),
            Err(SkinError::InvalidSkinDefinition { .. })
        ));
    }

    #[test]
    fn player_skin_locker_permanently_unlocks_by_peak_elo_and_validates_equip() {
        let mut locker = PlayerSkinLocker::new("aria_veldris");
        assert_eq!(locker.unlocked_count(), 0);

        // Cannot equip unowned skins before reaching milestone ELO.
        assert_eq!(
            locker.equip_lane_hero_skin("lane_hero_silver_dawnblade"),
            Err(SkinError::SkinNotOwned {
                player_id: "aria_veldris".to_string(),
                skin_id: "lane_hero_silver_dawnblade".to_string(),
            })
        );

        // Below 5000 ELO unlocks nothing.
        assert!(locker
            .evaluate_elo_unlocks(TavernGameKind::LaneBattle5v5, 4999)
            .is_empty());
        assert_eq!(locker.unlocked_count(), 0);

        // Reaching 5400 ELO in 5v5 Lane Battle unlocks 5000 + 5400 Lane Hero skins only.
        let lane_unlocks = locker.evaluate_elo_unlocks(TavernGameKind::LaneBattle5v5, 5400);
        assert_eq!(lane_unlocks.len(), 2);
        assert!(locker.owns_skin("lane_hero_silver_dawnblade"));
        assert!(locker.owns_skin("lane_hero_gilded_frostweaver"));
        assert!(!locker.owns_skin("lane_hero_mythril_galebow"));
        assert!(!locker.owns_skin("skirmish_wpn_silver_longbow"));

        // Permanent unlock guarantee: dropping ELO later NEVER revokes unlocked skins!
        assert!(locker
            .evaluate_elo_unlocks(TavernGameKind::LaneBattle5v5, 4600)
            .is_empty());
        assert!(locker.owns_skin("lane_hero_gilded_frostweaver"));

        // Equip & unequip Lane Hero skin; reject wrong category or unknown skin.
        let equipped_hero = locker
            .equip_lane_hero_skin("lane_hero_gilded_frostweaver")
            .unwrap();
        assert!(equipped_hero.stat_bonus_zero);
        assert_eq!(
            locker.active_skin(SkinCategory::LaneHeroSkin),
            Some("lane_hero_gilded_frostweaver")
        );
        assert!(matches!(
            locker.equip_skirmish_weapon_skin("lane_hero_gilded_frostweaver"),
            Err(SkinError::WrongSkinCategory {
                expected: SkinCategory::SkirmishWeaponSkin,
                actual: SkinCategory::LaneHeroSkin,
                ..
            })
        ));
        assert_eq!(
            locker.equip_skin("nonexistent_gun_skin"),
            Err(SkinError::UnknownSkin("nonexistent_gun_skin".to_string()))
        );

        // Brand-new 0-game profile at default 5000 ELO must NOT receive free skins before playing.
        let fresh_ratings = PlayerTavernRatings::new("fresh_zero_games");
        let mut fresh_locker = PlayerSkinLocker::new("fresh_zero_games");
        assert!(fresh_locker.evaluate_from_ratings(&fresh_ratings).is_empty());

        // Evaluate 6v6 Medieval Skirmish up to 6200 peak ELO via PlayerTavernRatings (with played matches).
        let mut ratings = PlayerTavernRatings::new("aria_veldris");
        {
            let r = ratings.rating_mut(TavernGameKind::MedievalSkirmish6v6);
            r.games_played = 5;
            r.peak_elo = 6200;
        }
        let skirmish_unlocks = locker.evaluate_from_ratings(&ratings);
        assert!(skirmish_unlocks
            .iter()
            .any(|s| s.skin_id == "skirmish_wpn_sovereign_crossbow"));
        assert!(skirmish_unlocks
            .iter()
            .any(|s| s.skin_id == "skirmish_plr_sovereign_warden"));

        locker
            .equip_skirmish_weapon_skin("skirmish_wpn_sovereign_crossbow")
            .unwrap();
        locker
            .equip_skirmish_player_skin("skirmish_plr_sovereign_warden")
            .unwrap();
        assert_eq!(
            locker.active_skin(SkinCategory::SkirmishWeaponSkin),
            Some("skirmish_wpn_sovereign_crossbow")
        );
        assert_eq!(
            locker.active_skin(SkinCategory::SkirmishPlayerSkin),
            Some("skirmish_plr_sovereign_warden")
        );

        assert_eq!(
            locker.unequip_lane_hero_skin().as_deref(),
            Some("lane_hero_gilded_frostweaver")
        );
        assert_eq!(locker.active_skin(SkinCategory::LaneHeroSkin), None);

        // JSON persistence round-trip.
        let json = serde_json::to_string(&locker).unwrap();
        let decoded: PlayerSkinLocker = serde_json::from_str(&json).unwrap();
        assert_eq!(locker, decoded);
    }

    #[test]
    fn card_collection_rarity_tiers_ownership_gates_and_custom_deck_builder() {
        // Verify CardRarity -> required_cardsmith_level & strictly ascending effectiveness_tier.
        let expected_levels = [
            (CardRarity::Common, 1u8, 1u8),
            (CardRarity::Uncommon, 20u8, 2u8),
            (CardRarity::Rare, 45u8, 3u8),
            (CardRarity::Epic, 70u8, 4u8),
            (CardRarity::Mythic, 90u8, 5u8),
        ];
        for (rarity, req_lvl, eff_tier) in expected_levels {
            assert_eq!(rarity.required_cardsmith_level(), req_lvl);
            assert_eq!(rarity.effectiveness_tier(), eff_tier);
        }
        assert_eq!(card_rarity_for("lore_vaelor_first_smith"), CardRarity::Mythic);
        assert_eq!(card_rarity_for("lore_durgan_ironbrow"), CardRarity::Epic);

        let catalog = veldris_card_catalog();
        let mut collection = CardCollection::new("kael_cardsmith");
        assert_eq!(collection.total_cards_owned(), 0);
        assert_eq!(collection.owned_copies("water_silverglade_initiate"), 0);

        // Grant starter cards (idempotent: 10 distinct cards x 2 copies = 20 total).
        collection.grant_starter_cards();
        assert_eq!(collection.distinct_cards_owned(), 10);
        assert_eq!(collection.total_cards_owned(), 20);
        collection.grant_starter_cards();
        assert_eq!(collection.total_cards_owned(), 20);

        let starter_ids: Vec<String> = starter_veldris_deck()
            .cards
            .into_iter()
            .map(|c| c.id)
            .collect();

        // Building a valid 20-card custom deck from owned starter cards succeeds.
        let base_deck = collection
            .build_custom_deck("Starter Custom", &starter_ids, &catalog)
            .unwrap();
        assert_eq!(base_deck.len(), MIN_DECK_SIZE);
        assert!(base_deck.validate_official_pool().is_ok());

        // Cannot put unowned Mythic card (0 copies owned) into custom deck!
        let mut unowned_list = starter_ids.clone();
        unowned_list[0] = "lore_vaelor_first_smith".to_string();
        assert_eq!(
            collection.build_custom_deck("Cheater Deck", &unowned_list, &catalog),
            Err(CollectionError::InsufficientOwnedCopies {
                card_id: "lore_vaelor_first_smith".to_string(),
                requested: 1,
                owned: 0,
            })
        );

        // Craft/earn 1 copy of Lord Vaelor -> 1 copy allowed, 2 copies rejected!
        assert_eq!(collection.add_card("lore_vaelor_first_smith", 1), 1);
        assert_eq!(collection.owned_copies("lore_vaelor_first_smith"), 1);

        let one_copy_deck = collection
            .build_custom_deck("Vaelor Midrange", &unowned_list, &catalog)
            .unwrap();
        assert_eq!(one_copy_deck.len(), MIN_DECK_SIZE);
        assert!(one_copy_deck.validate_official_pool().is_ok());

        let mut two_copies_list = unowned_list.clone();
        two_copies_list[1] = "lore_vaelor_first_smith".to_string();
        assert_eq!(
            collection.build_custom_deck("Too Greedy", &two_copies_list, &catalog),
            Err(CollectionError::InsufficientOwnedCopies {
                card_id: "lore_vaelor_first_smith".to_string(),
                requested: 2,
                owned: 1,
            })
        );

        // Even if player owns 3 copies of a card, MAX_COPIES_PER_CARD (2) is still enforced!
        collection.add_card("water_silverglade_initiate", 1); // now owns 3 copies
        assert_eq!(collection.owned_copies("water_silverglade_initiate"), 3);
        let mut three_owned = starter_ids.clone();
        three_owned[19] = "water_silverglade_initiate".to_string();
        assert_eq!(
            collection.build_custom_deck("Three Copies", &three_owned, &catalog),
            Err(CollectionError::Deck(DeckError::TooManyCopies {
                card_id: "water_silverglade_initiate".to_string(),
                copies: 3,
                max: MAX_COPIES_PER_CARD,
            }))
        );

        // Under MIN_DECK_SIZE (19 owned cards) rejected.
        assert!(matches!(
            collection.build_custom_deck("Too Short", &starter_ids[..19], &catalog),
            Err(CollectionError::Deck(DeckError::TooFewCards {
                actual: 19,
                min: MIN_DECK_SIZE,
                ..
            }))
        ));

        // Unknown card ID rejected cleanly.
        let mut unknown_list = starter_ids.clone();
        unknown_list[0] = "p2w_cash_shop_dragon".to_string();
        assert_eq!(
            collection.build_custom_deck("Unknown", &unknown_list, &catalog),
            Err(CollectionError::UnknownCatalogCard {
                card_id: "p2w_cash_shop_dragon".to_string(),
            })
        );

        // Custom deck plays cleanly inside CardMatch and collection JSON round-trips.
        let live_match = CardMatch::new(
            "custom_match_1",
            "kael_cardsmith",
            one_copy_deck,
            "rival",
            starter_veldris_deck(),
            99,
        )
        .unwrap();
        assert!(!live_match.is_finished());

        let json = serde_json::to_string(&collection).unwrap();
        let decoded: CardCollection = serde_json::from_str(&json).unwrap();
        assert_eq!(collection, decoded);
    }
}
