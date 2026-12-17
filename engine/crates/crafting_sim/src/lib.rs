//! Veldris Universal Uniform-Based Gathering & Crafting Engine (`crafting_sim`).
//!
//! Combines *Last Kingdom* outfit-driven profession identity with *World of Warcraft*
//! skill-progression and multi-stage crafting pipelines across all **13 universal professions**:
//! - **Universal & Unlimited Jobs:** All 9 playable races can learn and level all 13
//!   professions (`Mining`, `Lumberjack`, `Blacksmithing`, `Skinning`, `Leatherworking`,
//!   `Weaving`, `Cardsmith`, `Hunting`, `Fishing`, `Gardening`, `Woodworking`, `Cooking`,
//!   `Apothecary`) independently from skill `1..=100` with zero racial restrictions or job caps.
//! - **Uniform + Tool Gates & PvP Vulnerability:** Equipping any civilian gathering/crafting
//!   uniform and its matching tool unlocks gathering/crafting while applying a PvP defense
//!   penalty multiplier (`< 1.0`) so wilderness gatherers remain vulnerable to raiders.
//! - **Dedicated World Locations (`mines_and_world`):** 6 Named Map Mines, Hunting Grounds,
//!   Fishing Waters, and Locked 1A Gardening (wild foraging + plantable Player House / Guild
//!   Hall `EstateGardenPlot` beds).
//! - **Strict Consumable Buff Cap (`buffs` — Locked 2A):** Max 1 active Meal Buff + max 1
//!   active Elixir Buff (30–60 min), with death persistence reserved solely for Guild Banquets.
//! - **Strict Blacksmithing vs. Woodworking Separation (`recipes`):** Blacksmithing crafts
//!   Heavy Plate Armor, Shields, and Metal Weapons ONLY (zero bows/staves); Woodworking crafts
//!   Bows, Crossbows, 1H/2H Staves, and House/Castle/Clan Hall furniture.

pub mod buffs;
pub mod cardsmith;
pub mod mines_and_world;
pub mod professions;
pub mod recipes;

pub use buffs::{
    consumable_buff_for_item, default_consumable_buffs, ActiveConsumableBuffs, BuffError,
    BuffStatBonuses, ConsumableBuffKind, FoodOrElixirBuff, MAX_ACTIVE_CONSUMABLE_BUFFS,
    MAX_CONSUMABLE_BUFF_DURATION_SEC, MIN_CONSUMABLE_BUFF_DURATION_SEC,
};
pub use cardsmith::{
    craft_card, craft_card_from_grimoire, default_cardsmith_recipes, CardCraftOutcome,
    CardCraftTier, CardsmithError, CardsmithGrimoire, CardsmithMaterial, CardsmithRecipe,
    MAT_ARCANE_ESSENCE, MAT_MYTHRIL_DUST, MAT_OAK_INK, MAT_PINE_PARCHMENT, MAT_SILVER_FOIL,
};
pub use mines_and_world::{
    cast_fishing_line, forage_wild_patch, hunt_wild_game, veldris_fishing_waters,
    veldris_hunting_grounds, veldris_named_mines, veldris_wild_garden_patches, EstateGardenPlot,
    EstatePlotOwnerKind, FishingCatchOutcome, FishingWater, GardenHarvestOutcome,
    GardenProduceKind, GardenSeedKind, HuntingGround, MineOreVein, NamedMineLocation,
    PlantedCropState, WaterBodyKind, WildGameSpawn, WildGardenPatch, WorldGatherError,
};
pub use professions::{
    CharacterProfessions, ChopOutcome, EquippedLoadout, GatherOutcome, PlayableRace,
    ProfessionError, ProfessionKind, ProfessionProgress, ResourceNode, SkillUpReport, TimberNode,
    TimberState, ToolKind, TreeSpecies, UniformKind, UniformRequirement, ALL_PLAYABLE_RACES,
    ALL_PROFESSIONS, ALL_UNIVERSAL_PROFESSIONS, DEFAULT_TREE_FALL_DURATION_SEC,
    MAX_PROFESSION_LEVEL, MIN_PROFESSION_LEVEL,
};
pub use recipes::{
    craft_recipe, craft_recipe_from_book, default_veldris_recipes, CraftError, CraftOutcome,
    CraftingInventory, CraftingRecipe, Ingredient, ItemCategory, RecipeBook,
};

#[cfg(test)]
mod tests {
    use super::*;
    use world_schema::ProfessionUniform;

    #[test]
    fn all_nine_races_can_learn_and_master_unlimited_jobs() {
        assert_eq!(ALL_PLAYABLE_RACES.len(), 9);
        assert_eq!(ALL_PROFESSIONS.len(), 6);

        for race in ALL_PLAYABLE_RACES {
            assert_eq!(race.max_professions(), None);
            let mut sheet = CharacterProfessions::new(format!("hero_{race:?}"), race);

            for prof in ALL_PROFESSIONS {
                assert!(race.can_learn_profession(prof));
                assert!(prof.is_open_to_race(race));
                sheet.learn_profession(prof);
            }

            assert_eq!(sheet.learned_count(), 6);
            assert!(ALL_PROFESSIONS.iter().all(|p| sheet.has_learned(*p)));
        }

        // Independent skill progression (1..=100) per profession on a single character.
        let mut artisan = CharacterProfessions::new("kael_durnwick", PlayableRace::Duskborn);
        artisan.learn_all_professions();

        let report = artisan.award_xp(ProfessionKind::Mining, 225); // 100 (lv2) + 125 (lv3)
        assert_eq!(report.previous_level, 1);
        assert_eq!(report.new_level, 3);
        assert_eq!(report.levels_gained, 2);
        assert_eq!(artisan.level_of(ProfessionKind::Mining), 3);
        assert_eq!(artisan.level_of(ProfessionKind::Blacksmithing), 1);

        // Mastery clamps cleanly at level 100.
        let mastery = artisan.award_xp(ProfessionKind::Weaving, 1_000_000);
        assert_eq!(mastery.new_level, MAX_PROFESSION_LEVEL);
        assert_eq!(artisan.level_of(ProfessionKind::Weaving), 100);
        assert_eq!(artisan.progress_of(ProfessionKind::Weaving).unwrap().xp, 0);
        assert_eq!(artisan.level_of(ProfessionKind::Lumberjack), 1);
    }

    #[test]
    fn uniform_and_tool_gates_enforce_exact_gear_and_schema_mapping() {
        let combat = EquippedLoadout::combat_ready();

        for prof in ALL_PROFESSIONS {
            let req = UniformRequirement::for_profession(prof);

            // Combat armor must be rejected for every profession.
            assert_eq!(
                req.validate_loadout(&combat),
                Err(ProfessionError::WrongUniform {
                    profession: prof,
                    required: req.uniform,
                    equipped: UniformKind::CombatArmor,
                })
            );

            // Correct uniform without a tool must be rejected.
            let no_tool = EquippedLoadout::new(req.uniform, None);
            assert_eq!(
                req.validate_loadout(&no_tool),
                Err(ProfessionError::MissingOrWrongTool {
                    profession: prof,
                    required: req.tool,
                    equipped: None,
                })
            );

            // Correct uniform with the wrong tool must be rejected.
            let wrong_tool = if req.tool == ToolKind::Pickaxe {
                ToolKind::FellingAxe
            } else {
                ToolKind::Pickaxe
            };
            assert_eq!(
                req.validate_loadout(&EquippedLoadout::new(req.uniform, Some(wrong_tool))),
                Err(ProfessionError::MissingOrWrongTool {
                    profession: prof,
                    required: req.tool,
                    equipped: Some(wrong_tool),
                })
            );

            // Exact uniform + tool passes cleanly.
            assert!(req
                .validate_loadout(&EquippedLoadout::for_profession(prof))
                .is_ok());

            // Seamless round-trip conversion with world_schema::ProfessionUniform.
            let schema_uniform: ProfessionUniform = req.uniform.into();
            let roundtrip: UniformKind = schema_uniform.into();
            assert_eq!(roundtrip, req.uniform);
        }
    }

    #[test]
    fn civilian_uniforms_impose_pvp_defense_penalty_compared_to_combat_armor() {
        let base_defense = 200.0;
        let combat = EquippedLoadout::combat_ready();
        assert_eq!(combat.pvp_defense_multiplier(), 1.0);
        assert_eq!(combat.effective_pvp_defense(base_defense), 200.0);
        assert!(!combat.uniform.is_vulnerable_in_pvp());
        assert_eq!(combat.uniform.pvp_defense_penalty_percent(), 0.0);

        for prof in ALL_PROFESSIONS {
            let req = prof.uniform_requirement();
            assert!(req.pvp_defense_multiplier() > 0.0);
            assert!(req.pvp_defense_multiplier() < 1.0);
            assert!(req.uniform.is_vulnerable_in_pvp());
            assert!(req.uniform.pvp_defense_penalty_percent() > 30.0);

            let gatherer_defense = req.effective_pvp_defense(base_defense);
            assert!(
                gatherer_defense < base_defense,
                "{prof:?} uniform should reduce PvP defense below combat armor"
            );
        }

        // Verify classic Last Kingdom Miner's Outfit risk profile specifically.
        let miner_req = UniformRequirement::for_profession(ProfessionKind::Mining);
        assert_eq!(miner_req.uniform, UniformKind::MinersOutfit);
        assert_eq!(miner_req.tool, ToolKind::Pickaxe);
        assert!((miner_req.effective_pvp_defense(200.0) - 96.0).abs() < 0.001);
    }

    #[test]
    fn lumberjack_timber_node_fells_transitions_state_and_regrows_deterministically() {
        let mut profs = CharacterProfessions::new("rowan_woodcutter", PlayableRace::HighElf);
        let lumber_loadout = EquippedLoadout::for_profession(ProfessionKind::Lumberjack);
        let mut oak = TimberNode::new("thornwatch_oak_01", TreeSpecies::Oak, 75, 4, 110, 300.0);

        assert_eq!(oak.state_at(10.0), TimberState::Standing);

        // Combat armor cannot chop trees.
        assert!(matches!(
            oak.chop(&mut profs, &EquippedLoadout::combat_ready(), 10.0),
            Err(ProfessionError::WrongUniform { .. })
        ));

        // Level 1 Lumberjack deals 25 damage per swing -> 3 swings to fell 75 HP oak.
        assert_eq!(
            oak.chop(&mut profs, &lumber_loadout, 10.0).unwrap(),
            ChopOutcome::Damaged {
                damage: 25,
                remaining_health: 50,
                max_health: 75,
            }
        );
        assert_eq!(
            oak.chop(&mut profs, &lumber_loadout, 11.0).unwrap(),
            ChopOutcome::Damaged {
                damage: 25,
                remaining_health: 25,
                max_health: 75,
            }
        );

        let felled = oak.chop(&mut profs, &lumber_loadout, 12.0).unwrap();
        match felled {
            ChopOutcome::Felled {
                item_id,
                quantity,
                xp_gained,
                skill_up,
                felled_at_sec,
                regrow_at_sec,
            } => {
                assert_eq!(item_id, "oak_log");
                assert_eq!(quantity, 4);
                assert_eq!(xp_gained, 110);
                assert!(skill_up.leveled_up());
                assert_eq!(skill_up.new_level, 2);
                assert_eq!(felled_at_sec, 12.0);
                assert_eq!(regrow_at_sec, 312.0);
            }
            other => panic!("expected Felled outcome, got {other:?}"),
        }

        // Immediately after felling: tree is in Falling state and cannot be chopped.
        assert_eq!(oak.state_at(13.0), TimberState::Falling);
        assert!(matches!(
            oak.chop(&mut profs, &lumber_loadout, 13.0),
            Err(ProfessionError::TimberNodeNotStanding {
                state: TimberState::Falling,
                ..
            })
        ));

        // After fall_duration_sec (3.5s), it becomes a regrowing stump.
        assert_eq!(oak.state_at(20.0), TimberState::StumpRegrowing);
        assert!(!oak.sync_regrowth(311.9));
        assert!((oak.remaining_regrow_sec(212.0) - 100.0).abs() < 0.001);

        // At exactly felled_at_sec + regrow_duration_sec (312.0s), tree regrows deterministically.
        assert_eq!(oak.state_at(312.0), TimberState::Standing);
        assert!(oak.sync_regrowth(312.0));
        assert_eq!(oak.health, 75);
        assert_eq!(oak.felled_at_sec, None);

        // Regrown tree can be chopped again cleanly.
        assert!(matches!(
            oak.chop(&mut profs, &lumber_loadout, 315.0).unwrap(),
            ChopOutcome::Damaged {
                remaining_health: 50,
                ..
            }
        ));
    }

    #[test]
    fn end_to_end_mining_to_blacksmithing_pipeline() {
        let mut profs = CharacterProfessions::new("borin_smith", PlayableRace::StonekinDwarf);
        profs.set_level(ProfessionKind::Blacksmithing, 20);
        let mut inv = CraftingInventory::new();

        // Step 1: Mine iron ore and coal wearing Miner's Outfit + Pickaxe.
        let miner = EquippedLoadout::for_profession(ProfessionKind::Mining);
        let mut iron_vein = ResourceNode::ore_vein("deepanvil_iron_01", "iron_ore", 12, 3, 55);
        let mut coal_vein = ResourceNode::ore_vein("deepanvil_coal_01", "coal", 10, 2, 45);

        for _ in 0..3 {
            let g = iron_vein.harvest(&mut profs, &miner).unwrap();
            inv.add(g.item_id, g.quantity);
        }
        for _ in 0..2 {
            let g = coal_vein.harvest(&mut profs, &miner).unwrap();
            inv.add(g.item_id, g.quantity);
        }
        assert_eq!(inv.count("iron_ore"), 36);
        assert_eq!(inv.count("coal"), 20);
        assert!(profs.level_of(ProfessionKind::Mining) >= 3);

        // Step 2: Swap into Blacksmith Apron + Smithing Hammer and smelt 17 ingots.
        let smith = EquippedLoadout::for_profession(ProfessionKind::Blacksmithing);
        for _ in 0..17 {
            craft_recipe(&mut profs, &smith, &mut inv, "smelt_iron_ingot").unwrap();
        }
        assert_eq!(inv.count("iron_ingot"), 17);

        // Add supporting leather/oak supplies for full armor & weapon suite.
        inv.add("leather_strip", 1);
        inv.add("oak_log", 1);
        inv.add("cured_leather", 2);

        // Step 3: Forge sword, battle axe, siege hinges, and heavy plate cuirass.
        let sword = craft_recipe(&mut profs, &smith, &mut inv, "forged_iron_longsword").unwrap();
        assert_eq!(sword.output_item_id, "iron_longsword");
        assert_eq!(sword.output_category, ItemCategory::MeleeWeapon);

        let axe = craft_recipe(&mut profs, &smith, &mut inv, "bearded_battle_axe").unwrap();
        assert_eq!(axe.output_item_id, "bearded_battle_axe");

        let hinges = craft_recipe(&mut profs, &smith, &mut inv, "reinforced_siege_hinges").unwrap();
        assert_eq!(hinges.output_item_id, "siege_hinges");
        assert_eq!(hinges.output_quantity, 2);
        assert_eq!(hinges.output_category, ItemCategory::SiegeComponent);

        let plate = craft_recipe(&mut profs, &smith, &mut inv, "heavy_plate_cuirass").unwrap();
        assert_eq!(plate.output_item_id, "heavy_plate_cuirass");
        assert_eq!(plate.output_category, ItemCategory::HeavyArmor);

        assert_eq!(inv.count("iron_ingot"), 0);
        assert_eq!(inv.count("iron_longsword"), 1);
        assert_eq!(inv.count("bearded_battle_axe"), 1);
        assert_eq!(inv.count("siege_hinges"), 2);
        assert_eq!(inv.count("heavy_plate_cuirass"), 1);
        assert!(profs.level_of(ProfessionKind::Blacksmithing) > 20);
    }

    #[test]
    fn end_to_end_skinning_to_leatherworking_pipeline() {
        let mut profs = CharacterProfessions::new("grak_hunter", PlayableRace::IronhideOrc);
        profs.set_level(ProfessionKind::Leatherworking, 15);
        let mut inv = CraftingInventory::new();

        let skinner = EquippedLoadout::for_profession(ProfessionKind::Skinning);

        // Skin 13 hides across wilderness beast carcasses.
        for i in 0..13 {
            let mut wolf = ResourceNode::beast_carcass(
                format!("dire_wolf_{i}"),
                "raw_beast_hide",
                2,
                30,
            );
            let hide = wolf.harvest(&mut profs, &skinner).unwrap();
            inv.add(hide.item_id, hide.quantity);

            // Second skinning attempt on the same carcass fails cleanly.
            assert!(matches!(
                wolf.harvest(&mut profs, &skinner),
                Err(ProfessionError::NodeDepleted { .. })
            ));
        }
        assert_eq!(inv.count("raw_beast_hide"), 26);
        assert!(profs.level_of(ProfessionKind::Skinning) >= 3);

        // Tan hides into cured leather and cut binding strips.
        let leatherworker = EquippedLoadout::for_profession(ProfessionKind::Leatherworking);
        for _ in 0..13 {
            craft_recipe(&mut profs, &leatherworker, &mut inv, "cure_beast_leather").unwrap();
        }
        for _ in 0..3 {
            craft_recipe(&mut profs, &leatherworker, &mut inv, "cut_leather_strips").unwrap();
        }
        assert_eq!(inv.count("cured_leather"), 10);
        assert_eq!(inv.count("leather_strip"), 6);

        // Craft greatbow grip, traveler's saddlebags, and ranger leather armor.
        let grip =
            craft_recipe(&mut profs, &leatherworker, &mut inv, "greatbow_leather_grip").unwrap();
        assert_eq!(grip.output_item_id, "greatbow_grip");

        let bags =
            craft_recipe(&mut profs, &leatherworker, &mut inv, "travelers_saddlebags").unwrap();
        assert_eq!(bags.output_item_id, "travelers_saddlebags");

        let armor =
            craft_recipe(&mut profs, &leatherworker, &mut inv, "ranger_leather_armor").unwrap();
        assert_eq!(armor.output_item_id, "ranger_leather_armor");
        assert_eq!(armor.output_category, ItemCategory::MediumArmor);

        assert_eq!(inv.count("cured_leather"), 0);
        assert_eq!(inv.count("leather_strip"), 1);
        assert_eq!(inv.count("greatbow_grip"), 1);
        assert_eq!(inv.count("travelers_saddlebags"), 1);
        assert_eq!(inv.count("ranger_leather_armor"), 1);
    }

    #[test]
    fn end_to_end_lumberjack_housing_bows_bookshelf_and_siege_pipeline() {
        let mut profs = CharacterProfessions::new("elara_carpenter", PlayableRace::Human);
        profs.set_level(ProfessionKind::Lumberjack, 25);
        let mut inv = CraftingInventory::new();
        let lumber = EquippedLoadout::for_profession(ProfessionKind::Lumberjack);

        // Fell 7 oak trees (yield 4 oak_log each -> 28 oak_log) and 1 pine tree (4 pine_log).
        for i in 0..7 {
            let mut oak = TimberNode::new(format!("oak_{i}"), TreeSpecies::Oak, 60, 4, 40, 180.0);
            loop {
                match oak.chop(&mut profs, &lumber, 100.0 + i as f64).unwrap() {
                    ChopOutcome::Damaged { .. } => continue,
                    ChopOutcome::Felled {
                        item_id, quantity, ..
                    } => {
                        inv.add(item_id, quantity);
                        break;
                    }
                }
            }
        }
        let mut pine = TimberNode::new("pine_0", TreeSpecies::Pine, 50, 4, 35, 180.0);
        loop {
            match pine.chop(&mut profs, &lumber, 200.0).unwrap() {
                ChopOutcome::Damaged { .. } => continue,
                ChopOutcome::Felled {
                    item_id, quantity, ..
                } => {
                    inv.add(item_id, quantity);
                    break;
                }
            }
        }
        assert_eq!(inv.count("oak_log"), 28);
        assert_eq!(inv.count("pine_log"), 4);

        // Mill 4 batches of House Timber Beams (16 oak_log -> 8 house_timber_beam).
        for _ in 0..4 {
            craft_recipe(&mut profs, &lumber, &mut inv, "house_timber_beams").unwrap();
        }
        assert_eq!(inv.count("house_timber_beam"), 8);

        // Craft Guild Hall Pillars and Siege Ram with Lumberjack; swap to Woodworking for
        // 10-Page Lore Bookshelf, Longbow, and 2H Mage Staff!
        profs.set_level(ProfessionKind::Woodworking, 25);
        let woodworker = EquippedLoadout::for_profession(ProfessionKind::Woodworking);
        inv.add("flax_bowstring", 1);
        inv.add("arcane_crystal_shard", 1);
        inv.add("siege_hinges", 2);

        let pillars = craft_recipe(&mut profs, &lumber, &mut inv, "guild_hall_pillars").unwrap();
        assert_eq!(pillars.output_item_id, "guild_hall_pillar");
        assert_eq!(pillars.output_quantity, 2);

        let shelf =
            craft_recipe(&mut profs, &woodworker, &mut inv, "lore_bookshelf_10page").unwrap();
        assert_eq!(shelf.output_item_id, "lore_bookshelf_10page");
        assert_eq!(shelf.output_category, ItemCategory::LoreFurniture);

        let bow = craft_recipe(&mut profs, &woodworker, &mut inv, "yew_longbow").unwrap();
        assert_eq!(bow.output_item_id, "yew_longbow");
        assert_eq!(bow.output_category, ItemCategory::RangedWeapon);

        let staff =
            craft_recipe(&mut profs, &woodworker, &mut inv, "runed_oak_mage_staff").unwrap();
        assert_eq!(staff.output_item_id, "runed_oak_mage_staff");
        assert_eq!(staff.output_category, ItemCategory::CasterWeapon);

        let ram = craft_recipe(&mut profs, &lumber, &mut inv, "siege_battering_ram").unwrap();
        assert_eq!(ram.output_item_id, "siege_battering_ram");
        assert_eq!(ram.output_category, ItemCategory::SiegeEngine);

        assert_eq!(inv.count("guild_hall_pillar"), 2);
        assert_eq!(inv.count("lore_bookshelf_10page"), 1);
        assert_eq!(inv.count("yew_longbow"), 1);
        assert_eq!(inv.count("runed_oak_mage_staff"), 1);
        assert_eq!(inv.count("siege_battering_ram"), 1);
    }

    #[test]
    fn end_to_end_cloth_to_weaving_pipeline() {
        let mut profs = CharacterProfessions::new("seraphina_loom", PlayableRace::Graveborn);
        profs.set_level(ProfessionKind::Weaving, 20);
        let mut inv = CraftingInventory::new();
        let weaver = EquippedLoadout::for_profession(ProfessionKind::Weaving);

        // Harvest 35 flax_fiber from open-world fiber patches.
        let mut patch = ResourceNode::fiber_patch("valenford_flax_01", "flax_fiber", 7, 5, 35);
        for _ in 0..5 {
            let g = patch.harvest(&mut profs, &weaver).unwrap();
            inv.add(g.item_id, g.quantity);
        }
        assert_eq!(inv.count("flax_fiber"), 35);

        // Weave 11 bolts of linen cloth + spin 1 flax bowstring.
        for _ in 0..11 {
            craft_recipe(&mut profs, &weaver, &mut inv, "weave_linen_cloth").unwrap();
        }
        craft_recipe(&mut profs, &weaver, &mut inv, "spin_flax_bowstring").unwrap();
        assert_eq!(inv.count("linen_cloth_bolt"), 11);
        assert_eq!(inv.count("flax_bowstring"), 1);

        inv.add("dyed_silk_thread", 5);
        inv.add("house_timber_beam", 1);

        // Craft bard cloak, arcane mage robes, and woven guild banner.
        let cloak = craft_recipe(&mut profs, &weaver, &mut inv, "velvet_bard_cloak").unwrap();
        assert_eq!(cloak.output_item_id, "velvet_bard_cloak");
        assert_eq!(cloak.output_category, ItemCategory::ClothArmor);

        let robes = craft_recipe(&mut profs, &weaver, &mut inv, "arcane_mage_robes").unwrap();
        assert_eq!(robes.output_item_id, "arcane_mage_robes");

        let banner = craft_recipe(&mut profs, &weaver, &mut inv, "woven_guild_banner").unwrap();
        assert_eq!(banner.output_item_id, "woven_guild_banner");
        assert_eq!(banner.output_category, ItemCategory::GuildBanner);

        assert_eq!(inv.count("linen_cloth_bolt"), 0);
        assert_eq!(inv.count("dyed_silk_thread"), 0);
        assert_eq!(inv.count("velvet_bard_cloak"), 1);
        assert_eq!(inv.count("arcane_mage_robes"), 1);
        assert_eq!(inv.count("woven_guild_banner"), 1);
    }

    #[test]
    fn craft_recipe_is_atomic_on_skill_gate_and_missing_ingredient_failures() {
        let mut profs = CharacterProfessions::new("tomas_novice", PlayableRace::Brackenfolk);
        let smith = EquippedLoadout::for_profession(ProfessionKind::Blacksmithing);
        let mut inv = CraftingInventory::new();
        inv.add("iron_ingot", 6);
        inv.add("cured_leather", 2);

        // Insufficient skill: level 1 cannot craft level 20 Heavy Plate Cuirass.
        let skill_err =
            craft_recipe(&mut profs, &smith, &mut inv, "heavy_plate_cuirass").unwrap_err();
        assert_eq!(
            skill_err,
            CraftError::InsufficientSkill {
                recipe_id: "heavy_plate_cuirass".into(),
                profession: ProfessionKind::Blacksmithing,
                required: 20,
                actual: 1,
            }
        );
        // Inventory and XP remain untouched.
        assert_eq!(inv.count("iron_ingot"), 6);
        assert_eq!(inv.count("cured_leather"), 2);
        assert_eq!(profs.progress_of(ProfessionKind::Blacksmithing), None);

        // Missing second ingredient must NOT consume the first ingredient.
        profs.set_level(ProfessionKind::Blacksmithing, 25);
        inv.consume("cured_leather", 1).unwrap();
        let ing_err =
            craft_recipe(&mut profs, &smith, &mut inv, "heavy_plate_cuirass").unwrap_err();
        assert_eq!(
            ing_err,
            CraftError::MissingIngredient {
                item_id: "cured_leather".into(),
                required: 2,
                available: 1,
            }
        );
        assert_eq!(inv.count("iron_ingot"), 6);
        assert_eq!(inv.count("cured_leather"), 1);

        // Unknown recipe fails cleanly.
        assert_eq!(
            craft_recipe(&mut profs, &smith, &mut inv, "mythic_spaceship_hull").unwrap_err(),
            CraftError::UnknownRecipe {
                recipe_id: "mythic_spaceship_hull".into(),
            }
        );
    }

    #[test]
    fn json_roundtrip_for_professions_timber_node_and_recipe_book() {
        let mut profs = CharacterProfessions::new("lyra_archivist", PlayableRace::Draken);
        profs.learn_all_professions();
        profs.award_xp(ProfessionKind::Lumberjack, 150);

        let profs_json = serde_json::to_string_pretty(&profs).unwrap();
        let profs_back: CharacterProfessions = serde_json::from_str(&profs_json).unwrap();
        assert_eq!(profs_back, profs);

        let oak = TimberNode::new("valenford_oak_09", TreeSpecies::Oak, 100, 5, 80, 240.0);
        let oak_json = serde_json::to_string(&oak).unwrap();
        let oak_back: TimberNode = serde_json::from_str(&oak_json).unwrap();
        assert_eq!(oak_back, oak);

        let book = RecipeBook::veldris_default();
        assert!(book.recipes.len() >= 20);
        let book_json = book.to_json_pretty().unwrap();
        let book_back = RecipeBook::from_json(&book_json).unwrap();
        assert_eq!(book_back, book);
    }

    #[test]
    fn cardsmith_is_universal_across_all_9_races_with_uniform_tool_and_pvp_penalty() {
        assert_eq!(ALL_UNIVERSAL_PROFESSIONS.len(), 13);
        assert!(ALL_UNIVERSAL_PROFESSIONS.contains(&ProfessionKind::Cardsmith));
        assert_eq!(ProfessionKind::Cardsmith.display_name(), "Cardsmith");

        // All 9 races can learn all 13 universal professions including Cardsmith with zero job caps.
        for race in ALL_PLAYABLE_RACES {
            assert!(race.can_learn_profession(ProfessionKind::Cardsmith));
            assert!(ProfessionKind::Cardsmith.is_open_to_race(race));
            assert_eq!(race.max_professions(), None);

            let mut sheet = CharacterProfessions::new(format!("scribe_{race:?}"), race);
            sheet.learn_all_professions();
            assert_eq!(sheet.learned_count(), 13);
            assert!(sheet.has_learned(ProfessionKind::Cardsmith));
        }

        // Cardsmith requires CardsmithApron + InscribingQuill and incurs PvP defense penalty.
        let req = UniformRequirement::for_profession(ProfessionKind::Cardsmith);
        assert_eq!(req.uniform, UniformKind::CardsmithApron);
        assert_eq!(req.tool, ToolKind::InscribingQuill);
        assert!(req.pvp_defense_multiplier() > 0.0 && req.pvp_defense_multiplier() < 1.0);
        assert!(req.uniform.is_vulnerable_in_pvp());
        assert!(req.effective_pvp_defense(200.0) < 200.0);

        assert_eq!(
            req.validate_loadout(&EquippedLoadout::combat_ready()),
            Err(ProfessionError::WrongUniform {
                profession: ProfessionKind::Cardsmith,
                required: UniformKind::CardsmithApron,
                equipped: UniformKind::CombatArmor,
            })
        );
        assert_eq!(
            req.validate_loadout(&EquippedLoadout::new(UniformKind::CardsmithApron, None)),
            Err(ProfessionError::MissingOrWrongTool {
                profession: ProfessionKind::Cardsmith,
                required: ToolKind::InscribingQuill,
                equipped: None,
            })
        );
        assert!(req
            .validate_loadout(&EquippedLoadout::for_profession(ProfessionKind::Cardsmith))
            .is_ok());
    }

    #[test]
    fn cardsmith_tiers_strictly_scale_level_and_effectiveness_and_craft_atomically() {
        // Verify exact level milestones (1, 20, 45, 70, 90) and strictly ascending power bands.
        let tiers = [
            (CardCraftTier::Common, 1u32),
            (CardCraftTier::Uncommon, 20u32),
            (CardCraftTier::Rare, 45u32),
            (CardCraftTier::Epic, 70u32),
            (CardCraftTier::Mythic, 90u32),
        ];
        for (tier, expected_lvl) in tiers {
            assert_eq!(tier.min_cardsmith_level(), expected_lvl);
        }

        let grimoire = CardsmithGrimoire::veldris_default();
        assert_eq!(grimoire.recipes.len(), 16);
        for recipe in grimoire.recipes.values() {
            assert!(recipe.validate().is_ok());
        }

        // Higher card power/effectiveness strictly requires a higher Cardsmith tier level.
        let mut prev_max_eff = 0u32;
        let mut prev_min_lvl = 0u32;
        for tier in CardCraftTier::all() {
            let tier_recipes = grimoire.recipes_for_tier(tier);
            assert!(!tier_recipes.is_empty());
            let min_eff = tier_recipes
                .iter()
                .map(|r| r.effectiveness_score)
                .min()
                .unwrap();
            let max_eff = tier_recipes
                .iter()
                .map(|r| r.effectiveness_score)
                .max()
                .unwrap();
            let min_lvl = tier.min_cardsmith_level();
            assert!(min_lvl > prev_min_lvl);
            assert!(min_eff > prev_max_eff);
            prev_max_eff = max_eff;
            prev_min_lvl = min_lvl;
        }

        let mut profs = CharacterProfessions::new("lyra_cardsmith", PlayableRace::HighElf);
        let cardsmith_loadout = EquippedLoadout::for_profession(ProfessionKind::Cardsmith);
        let mut inv = CraftingInventory::new();
        inv.add(MAT_PINE_PARCHMENT, 20);
        inv.add(MAT_OAK_INK, 20);
        inv.add(MAT_SILVER_FOIL, 15);
        inv.add(MAT_MYTHRIL_DUST, 10);
        inv.add(MAT_ARCANE_ESSENCE, 5);

        // Wrong uniform rejected atomically without consuming materials.
        assert!(matches!(
            craft_card(
                &mut profs,
                &EquippedLoadout::combat_ready(),
                &mut inv,
                "water_silverglade_initiate",
            ),
            Err(CardsmithError::Profession(ProfessionError::WrongUniform { .. }))
        ));
        assert_eq!(inv.count(MAT_PINE_PARCHMENT), 20);

        // Level 1 Cardsmith cannot craft Uncommon (Lv. 20) or Mythic (Lv. 90) cards!
        assert_eq!(
            craft_card(&mut profs, &cardsmith_loadout, &mut inv, "lore_vaelor_first_smith")
                .unwrap_err(),
            CardsmithError::InsufficientCardsmithLevel {
                card_id: "lore_vaelor_first_smith".into(),
                tier: CardCraftTier::Mythic,
                required: 90,
                actual: 1,
            }
        );
        assert_eq!(inv.count(MAT_ARCANE_ESSENCE), 5);

        // Craft Common cards at Lv. 1 -> consumes materials, awards XP, levels up, returns card_id.
        let c1 = craft_card(
            &mut profs,
            &cardsmith_loadout,
            &mut inv,
            "light_alderwatch_dawn_mend",
        )
        .unwrap();
        assert_eq!(c1.card_id, "light_alderwatch_dawn_mend");
        assert_eq!(c1.tier, CardCraftTier::Common);
        assert_eq!(c1.copies_crafted, 1);
        assert_eq!(c1.xp_gained, 55);
        assert_eq!(inv.count(MAT_PINE_PARCHMENT), 18);
        assert_eq!(inv.count(MAT_OAK_INK), 18);

        let c2 = craft_card(
            &mut profs,
            &cardsmith_loadout,
            &mut inv,
            "fire_cinder_pact_bolt",
        )
        .unwrap();
        assert!(c2.skill_up.leveled_up());
        assert_eq!(profs.level_of(ProfessionKind::Cardsmith), 2);

        // Level up to 90 and craft Mythic Lord Vaelor card!
        profs.set_level(ProfessionKind::Cardsmith, 90);
        let mythic = craft_card(
            &mut profs,
            &cardsmith_loadout,
            &mut inv,
            "lore_vaelor_first_smith",
        )
        .unwrap();
        assert_eq!(mythic.card_id, "lore_vaelor_first_smith");
        assert_eq!(mythic.tier, CardCraftTier::Mythic);
        assert_eq!(mythic.effectiveness_score, 100);
        assert_eq!(inv.count(MAT_ARCANE_ESSENCE), 2);

        // Missing last material (needs 3 Arcane Essence, only 2 left) fails atomically!
        let parchment_before = inv.count(MAT_PINE_PARCHMENT);
        let err = craft_card(
            &mut profs,
            &cardsmith_loadout,
            &mut inv,
            "lore_grommash_redtusk",
        )
        .unwrap_err();
        assert_eq!(
            err,
            CardsmithError::MissingMaterial {
                item_id: MAT_ARCANE_ESSENCE.into(),
                required: 3,
                available: 2,
            }
        );
        assert_eq!(inv.count(MAT_PINE_PARCHMENT), parchment_before);

        // Grimoire JSON round-trip.
        let json = grimoire.to_json_pretty().unwrap();
        let decoded = CardsmithGrimoire::from_json(&json).unwrap();
        assert_eq!(grimoire, decoded);
    }

    #[test]
    fn all_nine_races_learn_all_13_universal_professions_with_uniforms_and_pvp_vulnerability() {
        assert_eq!(ALL_PLAYABLE_RACES.len(), 9);
        assert_eq!(ALL_PROFESSIONS.len(), 6);
        assert_eq!(ALL_UNIVERSAL_PROFESSIONS.len(), 13);

        for race in ALL_PLAYABLE_RACES {
            assert_eq!(race.max_professions(), None);
            let mut sheet = CharacterProfessions::new(format!("master_{race:?}"), race);
            sheet.learn_all_professions();
            assert_eq!(sheet.learned_count(), 13);
            for prof in ALL_UNIVERSAL_PROFESSIONS {
                assert!(race.can_learn_profession(prof));
                assert!(prof.is_open_to_race(race));
                assert!(sheet.has_learned(prof));
                assert!(!prof.display_name().is_empty());
            }
        }

        // Every single one of the 13 professions enforces uniform + tool, PvP vulnerability < 1.0,
        // and clean conversion into `world_schema::ProfessionUniform`.
        let combat = EquippedLoadout::combat_ready();
        for prof in ALL_UNIVERSAL_PROFESSIONS {
            let req = UniformRequirement::for_profession(prof);
            assert!(req.uniform.is_vulnerable_in_pvp());
            assert!(req.pvp_defense_multiplier() > 0.0 && req.pvp_defense_multiplier() < 1.0);
            assert!(req.effective_pvp_defense(200.0) < 200.0);

            assert!(matches!(
                req.validate_loadout(&combat),
                Err(ProfessionError::WrongUniform {
                    equipped: UniformKind::CombatArmor,
                    ..
                })
            ));
            assert!(matches!(
                req.validate_loadout(&EquippedLoadout::new(req.uniform, None)),
                Err(ProfessionError::MissingOrWrongTool { equipped: None, .. })
            ));
            assert!(req
                .validate_loadout(&EquippedLoadout::for_profession(prof))
                .is_ok());

            let wire_uniform: ProfessionUniform = req.uniform.into();
            assert_ne!(wire_uniform, ProfessionUniform::CombatArmor);
        }

        // Explicit verification of the 6 newly added Phase 2 professions.
        let expected_phase2 = [
            (
                ProfessionKind::Hunting,
                UniformKind::HunterLeathers,
                ToolKind::HuntingKnife,
            ),
            (
                ProfessionKind::Fishing,
                UniformKind::AnglerVest,
                ToolKind::FishingRod,
            ),
            (
                ProfessionKind::Gardening,
                UniformKind::GardenerTunics,
                ToolKind::PruningTrowel,
            ),
            (
                ProfessionKind::Woodworking,
                UniformKind::WoodworkerApron,
                ToolKind::WoodworkingChisel,
            ),
            (
                ProfessionKind::Cooking,
                UniformKind::ChefCoat,
                ToolKind::CookingSkillet,
            ),
            (
                ProfessionKind::Apothecary,
                UniformKind::ApothecaryRobes,
                ToolKind::MortarPestle,
            ),
        ];
        for (prof, uniform, tool) in expected_phase2 {
            let req = UniformRequirement::for_profession(prof);
            assert_eq!(req.uniform, uniform);
            assert_eq!(req.tool, tool);
        }
    }

    #[test]
    fn six_named_map_mines_yield_all_tiered_ores_into_blacksmithing() {
        let mut mines = veldris_named_mines();
        assert_eq!(mines.len(), 6);

        let expected_names = [
            "Ironhollow Quarry",
            "Silvervein Deep",
            "Obsidian Hollow",
            "Sunstone Delve",
            "Mithril Abyss",
            "Runesteel Caldera",
        ];
        for (mine, expected_name) in mines.iter().zip(expected_names) {
            assert_eq!(mine.name, expected_name);
            assert!(mine.recommended_level_range.0 < mine.recommended_level_range.1);
            let (x, z) = mine.world_coords();
            assert!(x.is_finite() && z.is_finite());
            assert!(!mine.veins.is_empty());
        }
        // Contested high-tier mines carry PvP risk.
        assert!(!mines[0].is_contested_pvp);
        assert!(mines[2].is_contested_pvp);
        assert!(mines[5].is_contested_pvp);

        // Combat armor cannot mine in Named Mines.
        let mut profs = CharacterProfessions::new("durin_miner", PlayableRace::StonekinDwarf);
        profs.set_level(ProfessionKind::Mining, 80);
        profs.set_level(ProfessionKind::Blacksmithing, 85);
        assert!(matches!(
            mines[0].mine_vein(
                "ironhollow_copper_01",
                &mut profs,
                &EquippedLoadout::combat_ready(),
            ),
            Err(WorldGatherError::Profession(
                ProfessionError::WrongUniform { .. }
            ))
        ));

        // Harvest every tiered ore across all 6 Named Mines wearing MinersOutfit + Pickaxe.
        let miner = EquippedLoadout::for_profession(ProfessionKind::Mining);
        let mut inv = CraftingInventory::new();
        for mine in &mut mines {
            let vein_ids: Vec<String> = mine.veins.iter().map(|v| v.vein_id.clone()).collect();
            for vein_id in vein_ids {
                for _ in 0..2 {
                    let g = mine.mine_vein(&vein_id, &mut profs, &miner).unwrap();
                    inv.add(g.item_id, g.quantity);
                }
            }
        }

        for ore in [
            "copper_ore",
            "iron_ore",
            "silver_ore",
            "mithril_ore",
            "runesteel_ore",
            "obsidian_ore",
        ] {
            assert!(
                inv.count(ore) >= 6,
                "expected at least 6 units of {ore} from the 6 Named Mines"
            );
        }

        // Feed harvested ores directly into Blacksmithing smelting & metal weapons/shields/plate.
        let smith = EquippedLoadout::for_profession(ProfessionKind::Blacksmithing);
        for recipe_id in [
            "smelt_copper_ingot",
            "smelt_iron_ingot",
            "smelt_iron_ingot",
            "smelt_iron_ingot",
            "smelt_iron_ingot",
            "smelt_iron_ingot",
            "smelt_iron_ingot",
            "smelt_silver_ingot",
            "smelt_silver_ingot",
            "smelt_obsidian_alloy",
            "smelt_obsidian_alloy",
            "smelt_obsidian_alloy",
            "smelt_obsidian_alloy",
            "smelt_mithril_ingot",
            "smelt_mithril_ingot",
            "smelt_mithril_ingot",
            "smelt_mithril_ingot",
        ] {
            craft_recipe(&mut profs, &smith, &mut inv, recipe_id).unwrap();
        }
        // Smelt runesteel ingots using obsidian alloy + runesteel_ore.
        inv.add("runesteel_ore", 10);
        inv.add("obsidian_ingot", 6);
        for _ in 0..4 {
            craft_recipe(&mut profs, &smith, &mut inv, "smelt_runesteel_ingot").unwrap();
        }
        inv.add("leather_strip", 4);
        inv.add("cured_leather", 4);

        let dagger = craft_recipe(&mut profs, &smith, &mut inv, "silver_stiletto_dagger").unwrap();
        assert_eq!(dagger.output_category, ItemCategory::MeleeWeapon);
        let mace = craft_recipe(&mut profs, &smith, &mut inv, "obsidian_war_mace").unwrap();
        assert_eq!(mace.output_category, ItemCategory::MeleeWeapon);
        let halberd = craft_recipe(&mut profs, &smith, &mut inv, "mithril_war_halberd").unwrap();
        assert_eq!(halberd.output_category, ItemCategory::MeleeWeapon);
        let shield = craft_recipe(&mut profs, &smith, &mut inv, "runesteel_kite_shield").unwrap();
        assert_eq!(shield.output_category, ItemCategory::Shield);
    }

    #[test]
    fn hunting_fishing_and_gardening_wild_plus_estate_plots_feed_cooking_and_apothecary() {
        let mut profs = CharacterProfessions::new("mira_homesteader", PlayableRace::Brackenfolk);
        profs.learn_all_professions();
        profs.set_level(ProfessionKind::Hunting, 70);
        profs.set_level(ProfessionKind::Fishing, 70);
        profs.set_level(ProfessionKind::Gardening, 70);
        profs.set_level(ProfessionKind::Cooking, 75);
        profs.set_level(ProfessionKind::Apothecary, 75);

        let mut inv = CraftingInventory::new();

        // 1. Hunting Grounds -> venison_cut, wild_boar_loin, highland_elk_haunch, drake_flank.
        let hunter = EquippedLoadout::for_profession(ProfessionKind::Hunting);
        let mut grounds = veldris_hunting_grounds();
        assert!(matches!(
            hunt_wild_game(
                &mut grounds[0],
                "meadow_stag",
                &mut profs,
                &EquippedLoadout::combat_ready(),
            ),
            Err(WorldGatherError::Profession(
                ProfessionError::WrongUniform { .. }
            ))
        ));
        for (ground_idx, prey_id) in [
            (0, "meadow_stag"),
            (0, "bramble_boar"),
            (1, "highland_elk"),
            (1, "cinder_drake"),
        ] {
            let out = hunt_wild_game(&mut grounds[ground_idx], prey_id, &mut profs, &hunter)
                .unwrap();
            inv.add(out.item_id, out.quantity);
        }
        assert!(inv.count("venison_cut") >= 2);
        assert!(inv.count("wild_boar_loin") >= 2);
        assert!(inv.count("highland_elk_haunch") >= 2);
        assert!(inv.count("drake_flank") >= 2);

        // 2. Fishing Waters -> river_trout, silver_salmon, storm_eel, abyssal_sturgeon + luminous_fish_oil.
        let angler = EquippedLoadout::for_profession(ProfessionKind::Fishing);
        let mut waters = veldris_fishing_waters();
        assert_eq!(waters.len(), 4);
        assert!(matches!(
            cast_fishing_line(
                &mut waters[0],
                0,
                &mut profs,
                &EquippedLoadout::combat_ready(),
            ),
            Err(WorldGatherError::Profession(
                ProfessionError::WrongUniform { .. }
            ))
        ));
        for water in &mut waters {
            for cast_idx in 0..3 {
                let catch = cast_fishing_line(water, cast_idx, &mut profs, &angler).unwrap();
                inv.add(catch.fish_item_id, catch.fish_quantity);
                if let Some(oil_id) = catch.bonus_oil_item_id {
                    inv.add(oil_id, catch.bonus_oil_quantity);
                }
            }
        }
        assert!(inv.count("river_trout") >= 2);
        assert!(inv.count("silver_salmon") >= 2);
        assert!(inv.count("storm_eel") >= 2);
        assert!(inv.count("abyssal_sturgeon") >= 2);
        assert!(inv.count("luminous_fish_oil") >= 5);

        // 3a. Wild Gardening Foraging -> herbs/flowers + veggies/fruits.
        let gardener = EquippedLoadout::for_profession(ProfessionKind::Gardening);
        let mut patches = veldris_wild_garden_patches();
        assert_eq!(patches.len(), 6);
        for patch in &mut patches {
            for _ in 0..2 {
                let g = forage_wild_patch(patch, &mut profs, &gardener).unwrap();
                inv.add(g.item_id, g.quantity);
            }
        }
        for wild_item in [
            "moonbloom_petal",
            "sunleaf_herb",
            "duskroot_blossom",
            "valen_root",
            "honeyapple",
            "frostberry",
        ] {
            assert!(inv.count(wild_item) >= 4, "missing wild item {wild_item}");
        }

        // 3b. Plantable EstateGardenPlot for Player House AND Guild Hall (Locked 1A)!
        let mut house_plot = EstateGardenPlot::new(
            "house_plot_01",
            "mira_homesteader",
            EstatePlotOwnerKind::PlayerHouse,
        );
        let mut guild_plot = EstateGardenPlot::new(
            "guild_plot_01",
            "iron_vanguard_hall",
            EstatePlotOwnerKind::GuildHall,
        );

        // Player House plot grows Apothecary Moonbloom -> astral_moonbloom_extract.
        house_plot
            .plant_seed(GardenSeedKind::MoonbloomSeed, 100.0, &mut profs, &gardener)
            .unwrap();
        assert!(!house_plot.is_ready_at(500.0));
        assert!(matches!(
            house_plot.tend_and_harvest(500.0, &mut profs, &gardener),
            Err(WorldGatherError::CropNotReady { .. })
        ));
        assert!(house_plot.is_ready_at(1000.0));
        let house_harvest = house_plot
            .tend_and_harvest(1000.0, &mut profs, &gardener)
            .unwrap();
        assert_eq!(house_harvest.owner_kind, EstatePlotOwnerKind::PlayerHouse);
        assert_eq!(house_harvest.base_item_id, "moonbloom_petal");
        assert_eq!(house_harvest.bonus_tier_item_id, "astral_moonbloom_extract");
        inv.add(house_harvest.base_item_id, house_harvest.base_quantity);
        inv.add(
            house_harvest.bonus_tier_item_id,
            house_harvest.bonus_tier_quantity,
        );

        // Guild Hall plot yields larger crops for both Cooking and Apothecary!
        for seed in [
            GardenSeedKind::ValenRootSeed,
            GardenSeedKind::HoneyappleSeed,
            GardenSeedKind::FrostberrySeed,
            GardenSeedKind::SunleafSeed,
            GardenSeedKind::DuskrootSeed,
        ] {
            guild_plot
                .plant_seed(seed, 0.0, &mut profs, &gardener)
                .unwrap();
            let h = guild_plot
                .tend_and_harvest(2000.0, &mut profs, &gardener)
                .unwrap();
            assert_eq!(h.owner_kind, EstatePlotOwnerKind::GuildHall);
            assert!(h.base_quantity > house_harvest.base_quantity);
            assert!(h.bonus_tier_quantity > house_harvest.bonus_tier_quantity);
            inv.add(h.base_item_id, h.base_quantity);
            inv.add(h.bonus_tier_item_id, h.bonus_tier_quantity);
        }

        // 4. Cooking Recipes (Meals + Guild Banquet) linked to MealBuff.
        let chef = EquippedLoadout::for_profession(ProfessionKind::Cooking);
        for recipe_id in [
            "cook_hearthside_venison_stew",
            "cook_pan_seared_river_trout",
            "cook_spiced_boar_salmon_platter",
            "cook_highland_elk_storm_eel_roast",
            "cook_sovereign_guild_war_banquet",
        ] {
            let crafted = craft_recipe(&mut profs, &chef, &mut inv, recipe_id).unwrap();
            assert_eq!(crafted.output_category, ItemCategory::ConsumableMeal);
            let buff = crafted
                .linked_buff()
                .expect("every Cooking recipe must link to a FoodOrElixirBuff");
            assert_eq!(buff.kind, ConsumableBuffKind::MealBuff);
            assert!(buff.validate().is_ok());
        }

        // 5. Apothecary Recipes (Salves, Antidotes, Elixirs) linked to ElixirBuff.
        let apothecary = EquippedLoadout::for_profession(ProfessionKind::Apothecary);
        for recipe_id in [
            "brew_sunleaf_vitality_salve",
            "brew_duskroot_venom_antidote",
            "brew_moonbloom_mana_elixir",
            "brew_luminous_warlord_draught",
            "brew_astral_archmage_elixir",
        ] {
            let crafted = craft_recipe(&mut profs, &apothecary, &mut inv, recipe_id).unwrap();
            assert_eq!(crafted.output_category, ItemCategory::ConsumableElixir);
            let buff = crafted
                .linked_buff()
                .expect("every Apothecary recipe must link to a FoodOrElixirBuff");
            assert_eq!(buff.kind, ConsumableBuffKind::ElixirBuff);
            assert!(!buff.persists_through_death);
            assert!(buff.validate().is_ok());
        }
    }

    #[test]
    fn active_consumable_buffs_enforce_strict_1_meal_plus_1_elixir_cap_tick_and_death() {
        let mut active = ActiveConsumableBuffs::new();
        assert_eq!(active.active_count(), 0);

        let stew = consumable_buff_for_item("hearthside_venison_stew").unwrap();
        let platter = consumable_buff_for_item("spiced_boar_salmon_platter").unwrap();
        let banquet = consumable_buff_for_item("sovereign_guild_war_banquet").unwrap();
        let salve = consumable_buff_for_item("sunleaf_vitality_salve").unwrap();
        let draught = consumable_buff_for_item("luminous_warlord_draught").unwrap();

        // Apply 1 Meal + 1 Elixir -> active_count == 2.
        assert!(active.apply(stew).unwrap().is_none());
        assert!(active.apply(salve).unwrap().is_none());
        assert_eq!(active.active_count(), 2);

        // Eating another meal strictly replaces the existing Meal Buff (never stacks!).
        let replaced_meal = active.apply(platter).unwrap().unwrap();
        assert_eq!(replaced_meal.source_item_id, "hearthside_venison_stew");
        assert_eq!(active.active_count(), 2);
        assert_eq!(
            active.meal().unwrap().source_item_id,
            "spiced_boar_salmon_platter"
        );

        // Drinking another elixir strictly replaces the existing Elixir Buff (never stacks!).
        let replaced_elixir = active.apply(draught.clone()).unwrap().unwrap();
        assert_eq!(replaced_elixir.source_item_id, "sunleaf_vitality_salve");
        assert_eq!(active.active_count(), 2);
        assert_eq!(
            active.elixir().unwrap().source_item_id,
            "luminous_warlord_draught"
        );

        // Combined bonuses sum strictly 1 meal + 1 elixir.
        let totals = active.total_bonuses();
        assert_eq!(totals.strength, 6 + 10);
        assert!((totals.physical_attack - (12.0 + 28.0)).abs() < 0.001);

        // Standard meal and elixir BOTH clear on player death.
        active.on_player_death();
        assert_eq!(active.active_count(), 0);
        assert!(active.meal().is_none());
        assert!(active.elixir().is_none());

        // High-tier Guild Banquet persists through death, while Elixir still clears on death!
        assert!(banquet.is_guild_banquet && banquet.persists_through_death);
        active.apply(banquet).unwrap();
        active.apply(draught).unwrap();
        assert_eq!(active.active_count(), 2);

        active.on_player_death();
        assert_eq!(active.active_count(), 1);
        assert_eq!(
            active.meal().unwrap().source_item_id,
            "sovereign_guild_war_banquet"
        );
        assert!(active.elixir().is_none());

        // Tick advances timers and expires buff cleanly at 3600s.
        active.tick(1800.0);
        assert_eq!(active.active_count(), 1);
        assert!((active.meal().unwrap().remaining_sec - 1800.0).abs() < 0.001);
        active.tick(1800.0);
        assert_eq!(active.active_count(), 0);

        // Validation rejects out-of-range durations and non-banquet death persistence.
        let mut invalid_duration = consumable_buff_for_item("hearthside_venison_stew").unwrap();
        invalid_duration.duration_sec = 300.0;
        assert!(matches!(
            active.apply(invalid_duration),
            Err(BuffError::DurationOutOfRange { .. })
        ));

        let mut invalid_persist = consumable_buff_for_item("luminous_warlord_draught").unwrap();
        invalid_persist.persists_through_death = true;
        assert!(matches!(
            active.apply(invalid_persist),
            Err(BuffError::InvalidDeathPersistence { .. })
        ));
    }

    #[test]
    fn blacksmithing_has_zero_bows_or_staves_and_woodworking_crafts_bows_staves_and_furniture() {
        let book = RecipeBook::veldris_default();

        // 1. Strict Blacksmithing check: ZERO bows, crossbows, or wooden staves anywhere!
        let smith_recipes = book.for_profession(ProfessionKind::Blacksmithing);
        assert!(!smith_recipes.is_empty());
        for recipe in &smith_recipes {
            assert_ne!(
                recipe.output_category,
                ItemCategory::RangedWeapon,
                "Blacksmithing must NEVER craft bows/crossbows: {}",
                recipe.id
            );
            assert_ne!(
                recipe.output_category,
                ItemCategory::CasterWeapon,
                "Blacksmithing must NEVER craft wooden staves: {}",
                recipe.id
            );
            let lower_id = recipe.id.to_lowercase();
            let lower_name = recipe.display_name.to_lowercase();
            for forbidden in ["bow", "staff", "stave", "wand"] {
                assert!(
                    !lower_id.contains(forbidden) && !lower_name.contains(forbidden),
                    "Blacksmithing recipe '{}' violates strict metal-only weapon separation",
                    recipe.id
                );
            }
        }

        // 2. Lumberjack also has ZERO bows or wooden staves (moved cleanly to Woodworking).
        for recipe in book.for_profession(ProfessionKind::Lumberjack) {
            assert_ne!(recipe.output_category, ItemCategory::RangedWeapon);
            assert_ne!(recipe.output_category, ItemCategory::CasterWeapon);
        }

        // 3. Woodworking crafts Bows, Crossbows, 1H Staves, 2H Staves, AND House/Castle/Hall furniture!
        let mut profs = CharacterProfessions::new("aldrin_woodworker", PlayableRace::HighElf);
        profs.set_level(ProfessionKind::Woodworking, 60);
        let woodworker = EquippedLoadout::for_profession(ProfessionKind::Woodworking);
        let mut inv = CraftingInventory::new();
        inv.add("pine_log", 30);
        inv.add("oak_log", 40);
        inv.add("cedar_log", 30);
        inv.add("ironbark_log", 30);
        inv.add("house_timber_beam", 15);
        inv.add("flax_bowstring", 10);
        inv.add("greatbow_grip", 4);
        inv.add("arcane_crystal_shard", 10);
        inv.add("iron_ingot", 10);
        inv.add("linen_cloth_bolt", 10);

        // Bows & Crossbows
        for ranged_id in ["yew_longbow", "heavy_oak_crossbow", "ironbark_warbow"] {
            let out = craft_recipe(&mut profs, &woodworker, &mut inv, ranged_id).unwrap();
            assert_eq!(out.profession, ProfessionKind::Woodworking);
            assert_eq!(out.output_category, ItemCategory::RangedWeapon);
        }

        // 1H & 2H Staves
        for staff_id in [
            "carved_cedar_wand_staff",
            "runed_oak_mage_staff",
            "ironbark_archmage_greatstaff",
        ] {
            let out = craft_recipe(&mut profs, &woodworker, &mut inv, staff_id).unwrap();
            assert_eq!(out.profession, ProfessionKind::Woodworking);
            assert_eq!(out.output_category, ItemCategory::CasterWeapon);
        }

        // Player House, Castle & Clan/Guild Hall Furniture/Fixtures/Decor
        for furniture_id in [
            "oak_dining_table",
            "sovereign_castle_throne",
            "guild_hall_weapon_rack",
            "apothecary_alchemy_bench",
            "estate_hearth_frame",
            "clan_banner_standard",
        ] {
            let out = craft_recipe(&mut profs, &woodworker, &mut inv, furniture_id).unwrap();
            assert_eq!(out.profession, ProfessionKind::Woodworking);
            assert_eq!(out.output_category, ItemCategory::CastleAndHallFurniture);
        }
        let bookshelf =
            craft_recipe(&mut profs, &woodworker, &mut inv, "lore_bookshelf_10page").unwrap();
        assert_eq!(bookshelf.profession, ProfessionKind::Woodworking);
        assert_eq!(bookshelf.output_category, ItemCategory::LoreFurniture);
    }
}
