//! Chronicles of Veldris — Tavern Multiplayer Mini-Game #1.
//!
//! An MTG/Hearthstone-style 16-player, 4-round single-elimination tavern card
//! tournament system for **Fate of the Future (World of Veldris)** with strict
//! zero pay-to-win guarantees and organic Tavern/Inn NPC rule discovery.

pub mod cards;
pub mod match_sim;
pub mod tournament;

pub use cards::{
    starter_veldris_deck, veldris_card_catalog, CardDef, CardKeyword, CardKind, Deck, DeckError,
    ElementalSchool, TavernGameLearner, TavernLearnerError, TavernLearningRecord,
    MAX_CARD_MANA_COST, MAX_COPIES_PER_CARD, MAX_DECK_SIZE, MIN_DECK_SIZE,
};
pub use match_sim::{
    AttackTarget, BoardUnit, CardMatch, CombatSummary, MatchEndReason, MatchError,
    MatchPlayerState, MatchStatus, PlayOutcome, PlayerSeat, SpellTarget, MAX_BOARD_UNITS,
    MAX_HAND_SIZE, MAX_HERO_HP, MAX_MANA, OPENING_HAND_FIRST_PLAYER,
    OPENING_HAND_SECOND_PLAYER, SIEGE_HERO_BONUS_DAMAGE, STARTING_HERO_HP,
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
}
