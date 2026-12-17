# Fate of the Future - Game Design Document

> **Ownership Note:** This document captures the official game design, worldbuilding, and mechanics for **Fate of the Future** (set in the mythic world of **Veldris**), inspired by classic MMORPGs (*Lineage 2*, *Last Kingdom*, *World of Warcraft*) and epic high fantasy (*Lord of the Rings*). All names, lore, races, classes, and assets are 100% original.

---

## 1. High-Level Vision & Setting

- **Official Game Title:** **Fate of the Future** *(set in the mythic continent/world of **Veldris**)*
- **Genre:** High-Fantasy MMORPG (online multiplayer, open-world PvP)
- **Target Platforms (Tier-1 Native):** **Windows (DX12/Vulkan)**, **Linux (Vulkan -- X11 & Wayland)**, and **macOS (Metal -- Apple Silicon & Intel)**.
- **Server Scale Target:** Designed from day one to support **25,000+ concurrent players** per seamless realm (via distributed Rust Multi-Zone Servers + isolated Arena/Mini-game fleet), with turnkey **horizontal multi-server/realm expansion** as population grows.
- **Setting & Era:** Grounded mythic high fantasy set in the continent of **Veldris** across a medieval/ancient timeline (swords, sorcery, ancient kingdoms, epic conflicts -- *no* futuristic sci-fi or cyberpunk).
- **Perspective & Camera:** **3D** with player-selectable **Third-Person and First-Person view** (toggleable / smooth zoom between over-the-shoulder/third-person and first-person).
- **Fidelity & Performance Target:** **GTA 6–caliber realism, living world immersion, and frame-rate optimization** combined with the **large-scale multiplayer world & siege performance** of *Lineage 2* and *World of Warcraft* (PBR realism, seamless open-world streaming, NPC daily routines, aggressive LOD/culling & spatial networking for high-player-count cities and castle sieges).
- **Tech Stack / Engine (Hybrid Architecture — Unreal Engine 5 Client + Open-Source Rust MMO & AI-Agent Backend):**
  - **Photorealistic 3D Client (Unreal Engine 5 C++):** Delivers true *GTA 6 × Lineage 2 × Lord of the Rings* fidelity via Nanite, Lumen, World Partition, Quixel Megascans medieval stone/forests, MetaHuman rigged characters, skeletal animation, Enhanced Input custom keybinds, 1–6 WoW skill bars, and built-in scalability (`Low` → `Cinematic`)—while retaining **100% IP ownership of the game** (free to develop; Epic's 5% royalty only applies after \$1M gross revenue).
  - **Custom Open-Source Rust MMO & AI-Agent Brain (`engine/`, MIT Licensed):** Houses all authoritative world logic (`core_ecs`, `sim_kernel`, `world_schema`), 25,000-player multi-zone networking (`net_mmo`), and our **AI-Agent-Native I/O & Agent-to-Agent Communication Bus (`agent_bus`)** connected to Unreal Engine 5 through our open-source `ForgeBridge` C++ plugin.

---

## 2. Core Pillars

1. **Conflict-Driven Open-World PvP, No Fixed Factions**
   - No hardcoded NPC factions (no red vs. blue team split).
   - **Player-led Guilds** replace factions as the political, diplomatic, and military forces of the world.
   - **Designed for Conflict, Not Global Peace:** Open-world PvP, *Lineage 2* Karma/item-drop risk, resource/mining rivalries, guild wars, stealth heists, and castle sieges actively incentivize daily player conflict and emergent drama.
2. **Guild Warfare — The 10 Major Castles & Regional Economies (7 at Launch + 3 via Expansions)**
   - Guilds compete for control of **10 major castles** (80%–100% city scale) across the continent—launching with **7 castles/cities** and slow-rolling the remaining **3 (one per major expansion)** while referencing all 10 in the world's lore from day one.
   - Each castle governs and **taxes its adjacent city**, tying territory control directly into distinct regional economies and server-wide alliance politics.
3. **Classic Tactical Combat (Lineage 2 + World of Warcraft Hybrid)**
   - Combines the deliberate, high-stakes feel of *Lineage 2* with the responsive ability/rotation polish of *World of Warcraft*.
4. **Deep Character Identity, Race-Specific Classes & Olympiad Heroes**
   - **7–10 unique original races**, each with distinct situational passive skills—some synergizing naturally with their classes, and some intentionally unconventional to encourage unique builds and player identity.
   - **~50 unique classes** branching from **2 Simple Starting Paths (Basic Fighter or Basic Mage)** → **Role Narrowing (Lv. 15–25: DPS / Heals / Tank)** → **Race-Specific Class Specialization** (with asymmetric branching and race-unique class names).
   - **Olympiad Tournament & Heroes (*Lineage 2* System):** Every unique race-specific class competes to crown its own **Hero**.
5. **Living Towns & Narrative-Driven Questing (No Chore Quests)**
   - Every quest genuinely **helps towns and individual townspeople**, producing visible, meaningful effects (prosperity, NPC services, defenses, local reputation).
   - Inspired by **GTA-style organic quest design**: character-driven stories, dynamic world encounters, multi-step missions with real stakes, and reactive NPCs—eliminating generic "kill 10 rats" MMO filler.
6. **Ultima Online–Style Open-World Housing, Hired Henchmen & Stealth Heists**
   - Physical open-world **player housing** and **Guild Halls** that players can fortify with **hireable NPC henchmen/guards**.
   - Late-progression **stealth classes** can attempt to **rob player houses**—while **hidden guard tiers** (including expensive anti-stealth elites) keep robbers blind to what security a homeowner paid for until combat actually erupts.
7. **Strict Zero Pay-to-Win (Inviolable Rule)**
   - **No pay-to-win in any form.** Zero paid power, gear, gold, stat-reset skips, XP/drop boosts, guard/housing advantages, or Olympiad/Siege perks. Every ounce of strength, wealth, territory, and Hero status is 100% earned in-game.
8. **Tavern & Inn Multiplayer Mini-Games (Living Social Hubs)**
   - Players discover and learn **3 distinct multiplayer mini-games** organically by interacting with NPCs inside taverns and inns/hotels—a fantasy **TCG** (*MTG/Hearthstone*-style), a **Tactical Lane Battle** (*Dota 2/LoL*-style), and a **period-correct medieval skirmish arena** (*CS/CoD*-style using bows, spears, javelins, and medieval weapons—zero guns).
9. **Adaptive *Skyrim*-Caliber Musical Score & Seamless Audio (Top Priority)**
   - Deep, diverse orchestral & folk score rivaling *Skyrim*, *Lineage 2*, and *Lord of the Rings*—with distinct musical identities for every castle, city, racial homeland, mine, tavern, and biome.
   - **Seamless Adaptive Crossfading:** Smooth, beat/stem-aware transitions across Day/Night cycles, Safe Town → Wilderness borders, Stealth House Heists → Hidden Guard ambushes, Olympiad finals, and Bi-Weekly Castle Sieges (zero jarring audio cuts; 100% original owned score).

---

## 3. PvP & Guild Warfare

- **Guild Structure:** Player-led guilds form alliances, declare wars, and control world power.
- **The 10 Castles & Adjacent Cities Guilds Fight Over:**
  - There are **10 major castles** in the world (each paired with an adjacent city ranging from **80% to 100%** of the biggest city's scale), each with a **distinct regional economy**.
  - **Ownership Limit & Alliances:** Each guild can hold at most **1 castle**. However, guilds can form **Alliances** with other guilds, and **each guild in an alliance** may hold its own castle (enabling multi-castle alliance blocs and server-wide politics).
  - **City Taxation & Protection Tax:**
    - Every item sold in a castle's adjacent city is taxed—covering **NPC shops, crafters/player shops, and the Auction House**.
    - Auction House taxes are tied to the **specific city where the Auctioneer NPC is located**.
    - Taxes are **paid by the patron** (the customer/user of the service), creating real trade-route and tax-rate competition across the 10 distinct economies.
    - **Town Protection Tax:** As the ruler and protector of the adjacent town/city, the castle-owning guild also collects a **protection tax** (including from guilds holding **in-town purchasable Guild Halls**).
  - *Full roster of all 10 Castle & City pairs listed in Section 6.*
- **Siege Schedule & Mechanics:**
  - **Bi-weekly** sieges during a scheduled **weekend window** (inspired by *Lineage 2*).
  - *Detailed siege victory conditions, castle perks, and tax rate caps:* TBD
- **PvP Flagging, Safe Zones & Karma (Classic *Lineage 2* Model):**
  - **All Towns Are Safe Zones:** Every town is a strict safe zone where PvP combat is disabled; town guards attack chaotic (Red/PK) players on sight near entrances.
  - **PvP Flagging (Purple):**
    - Attacking a neutral (White) player flags the attacker temporarily.
    - If the target retaliates, both are flagged—killing a flagged opponent counts as a legitimate PvP kill with **no Karma penalty**.
    - Buffing, healing, or aiding a flagged player also flags the helper.
  - **PK & Karma (Red / Chaotic State):**
    - Killing an unflagged (White) player who does not fight back is a **PK**, turning the killer **Red** and adding **Karma** (scaling up with total PK count).
    - Red players can be attacked freely without flagging, are barred from normal town NPC services, are attacked by guards, and face a **chance to drop items/gear on death** (*Lineage 2* model)—creating real hunting/bounty incentives, adrenaline, and active player conflict rather than passive global peace.
  - **Working Off Karma:**
    - Players clear Karma the classic *Lineage 2* way: by **grinding monsters** (XP gained burns off Karma instead of leveling), **dying**, or via an optional **penitence/sin-clearing quest** *(to be finalized)*.
  - **Declared Guild Wars:** Guilds in an active mutual war can fight in the open world without incurring Karma.
- **Olympiad Tournament & Hero System (Classic *Lineage 2* Model):**
  - Competitive tournament system where top players compete within their specific class.
  - Because classes are uniquely named and tailored per race, **each race's class crowns its own Hero** (creating ~50 distinct Hero mantles across the server).
  - **Hero Weapons:** Crowned Heroes unlock exclusive, visually iconic **Hero Weapons** usable for the duration of their reign (100% skill-earned—zero pay-to-win).
  - **Hero Abilities:** Heroes gain signature **Hero Skills** (battlefield-shaping cooldowns & aura buffs inspired by *Lineage 2*—making Heroes legendary rallying points in Castle Sieges and open-world Guild Wars).
  - *Exact Olympiad cadence (e.g., monthly), qualification requirements, and Hero aura/voice perks:* TBD
- **Top 10% Global Prestige Chat (*Last Kingdom* Model):**
  - The **top 10% of players on the server** unlock access to a **unique, globally visible chat channel** seen across the entire world.
  - Earned strictly through in-game progression/standing (zero pay-to-win megaphones), fueling server-wide guild politics, siege rivalries, PK bounties, and legendary server identity while naturally curbing spam.

---

## 4. Races & Classes

### Races (Target: 7–10 Unique Original Races — D&D × *Lineage 2* × *Lord of the Rings* Mix, Including Playable Evil Races)
- Each race starts in its own **Racial Starting Village** adjacent to a **50%-scale Racial City**.
- Each race has distinct **situational passive skills**—some providing clear class/environmental synergy, and **at least one intentionally unconventional passive ("not making sense on purpose")** to reward creative players and build uniqueness.
- **Race-Specific Class Pools:** Not every race can play every class; each race has its own curated, asymmetric class branches and **race-specific class names** (no faction lock—evil and noble races can war or ally freely via player-led guilds).
- **Working Roster (9 Original Playable Races — ~50–52 Unique Race-Named Classes Total):**
  - *Noble / Light-Touched Lineages:*
    1. **Humans (Valen)** — *Racial City:* **Alderwatch** | Versatile kingdoms of knights, battlemages, clerics, and rogues.
       - *Passives:* Faster town reputation & Karma work-off | *Unexpected:* **Stubborn Hearthblood** (bonus carry weight & reduced stamina drain in a *Miner's Outfit* or hauling heavy loot).
    2. **High Elves (Aelari)** — *Racial City:* **Silverglade** | Swift, ageless masters of water/light magic, archery, and blade-song.
       - *Passives:* Higher forest/river mobility, evasion & cast fluidity | *Unexpected:* **Hollow-Bone Recklessness** (bonus critical damage with heavy two-handed weapons—tempting off-meta Elven berserkers).
    3. **Stonekin Dwarves (Khazrun)** — *Racial City:* **Deepanvil** | Mountain warriors, rune-smiths, spoilers, and siege-wardens.
       - *Passives:* **Vein-Sense** (bonus rare ore yield & faster mining in *Miner's Outfit*; stun/poison resist) | *Unexpected:* **Vault-Greed Instinct** (bonus safe/trap detection & lockpick durability—making Dwarven house-burglars hilariously viable).
  - *Wild / Neutral Lineages:*
    4. **Ironhide Orcs (Grimnar)** — *Racial City:* **Kraghold** | Towering tribal titans and ancestral fire-shamans.
       - *Passives:* **Blood-Fury Surge** (attack power & melee haste rise below 40% HP; frost resist) | *Unexpected:* **Ancestral Whisper** (bonus mana regen while stationary & WIS scaling on war-chants—rewarding Orcish battlefield casters/buffers).
    5. **Dragon-Blooded (Draken)** — *Racial City:* **Wyrmcrest** | Ancient scaled warriors and elemental invokers of dragon-age bloodlines.
       - *Passives:* Natural scale armor & elemental affinity | *Unexpected:* **Hoard-Keeper's Eye** (better NPC appraisal & fear resistance when carrying heavy gold).
    6. **Brackenfolk (Wildkin Halflings)** — *Racial City:* **Bramblehill** | Nimble hillside tricksters, scouts, and guerrilla alchemists.
       - *Passives:* Tighter stealth indoors/in towns & higher dodge vs. larger foes | *Unexpected:* **Little Giant's Resolve** (bonus threat & knockback resistance with heavy shields—enabling iconic tiny main-tanks).
  - *Playable Evil / Dark Lineages:*
    7. **Duskborn / Dark Elves (Vael'Dusk)** — *Racial City:* **Nyxspire** | Ruthless subterranean shadow-elves of void sorcery, twin-blades, and assassins.
       - *Passives:* Night vision + stronger stealth & crit at night/indoors | *Unexpected:* **Sun-Scorned Alacrity** (speed burst when hit by Holy/Light magic—letting Duskborn bait Light casters).
    8. **Hellbound / Fiend-Blooded (Malakor)** — *Racial City:* **Brimstone Gate** | Horned, ember-eyed pact-born warlocks, hex-knights, and soul-reapers (deep 4–5 branch Mage pool).
       - *Passives:* Fire/curse resistance & life-siphon proc on spell crits | *Unexpected:* **Forbidden Charity** (healing allies grants bonus Focus/Crit—rewarding wicked off-meta fiendish healers).
    9. **Graveborn / Palebloods (Veyl-Undying)** — *Racial City:* **Mournhaven** | Spectral/vampiric cursed immortals of necromancy, dread-plate, and silent stalking.
       - *Passives:* Reduced bleed/fatigue & stronger fear resistance/life-drain | *Unexpected:* **Rotting Botanist** (bonus yield on rare alchemical herbs & flowers—creating an eerie niche for undead master herbalists).

### Classes (Target: ~50 Unique Race-Specific Classes)
- **Max Level (Launch):** **Level 60** (classic *World of Warcraft* cap).
- **Clean 3-Stage Branching Funnel (*Lineage 2* + *World of Warcraft* Hybrid):**
  - **Level 1 — 2 Simple Starting Paths:** Every player starts cleanly as either a **Basic Fighter** or a **Basic Mage** (classic *Lineage 2* clarity—zero overwhelm at character creation!).
  - **Levels 15–25 — 1st Class Transfer (Role Narrowing):** Guided by playable GTA-style narrative quests (right as players reach the 100%-scale hub city), players narrow their path into **DPS, Healer/Support, or Tank** branches appropriate to their race and base path.
  - **Higher Level (e.g., Lv. 35–40) — 2nd Class Specialization (~50 Final Classes):** Players specialize into their **unique race-specific final class**—with **asymmetric branch counts per race & path** (e.g., mage-heavy races offering 3–5 mage specializations while fighter paths offer 2–3 depending on race).
  - **Levels 55–60 — Class Mastery & Olympiad Qualification:** Signature capstone quest, Master title, and Olympiad Hero eligibility.
- **Race-Unique Class Identities, Martial-Support Fighters & Distinct Buffs:**
  - Even when two races share a general combat role, each race has its own distinct class name, flavor, and **unique stat-targeted buffs**—so **each race's class has its own Olympiad Hero**, and mixing different races/classes in a party produces genuinely different playstyles and synergies.
  - **Martial-Support (Fighter-Buffer) Archetypes (*Bladedancer* / *Swordsinger* Inspired):** Frontline melee fighters who are **not main tanks**, instead empowering their party mid-combat with short-duration rhythmic buffs that stack alongside Mystic buffs—encouraging races like High Elves and Duskborn to be played as Fighters:
    - *Example — High Elf (Aelari) **Blade-Cantor**:* Frontline sword-fighter weaving defensive/evasive **Hymns** (boosting party Armor, Magic Resist, Evasion, Movement/Crit Rate).
    - *Example — Duskborn (Vael'Dusk) **Shadow-Dancer**:* Dual-blade frontline fighter weaving aggressive **War-Dances** (boosting party Attack Power, Attack Speed, Crit Damage, Focus/Cast Haste, or Life-Leech).
    - Other races can feature their own distinct non-tank Fighter-Supports targeting different stats (e.g., Orc War-Chanter/Drummer, Human Banner-Knight, Dwarf Forge-Herald).
  - *Math sanity check:* Across 7–10 races averaging ~5–7 final classes each, the world naturally lands right around **~50 unique classes**.
- **Progression Philosophy:** *Lineage 2*–style **branching class transfers**, guided by GTA-style narrative quests & playable skill trials so players naturally discover the branch that fits their playstyle (no confusing wiki-hunting).
  - **Confirmed Racial Archer Classes (5 Distinct Playstyles & Olympiad Heroes):**
    - **Human (*Valen*) Archer** *(e.g., Crown Marksman)* — Disciplined longbow ranger with steady range, accuracy, and siege volley precision.
    - **High Elf (*Aelari*) Archer** *(e.g., Starbow Sentinel)* — Swift, mobile kiting archer with top attack speed, evasion, and wind-haste buffs.
    - **Duskborn (*Vael'Dusk*) Archer** *(e.g., Dusk-Sniper)* — Lethal, high-crit shadow/venom marksman built for devastating burst and ambushes.
    - **Ironhide Orc (*Grimnar*) Archer** *(e.g., Warbow Ravager)* — Heavy iron-and-bone greatbow powerhouse scaling off raw **STR/DEX** for armor-piercing heavy shots, stagger/knockback, and ferocious war-cries.
    - **Dark Race Archer *(Graveborn OR Hellbound — Player Choice)*** — Either **Graveborn (*Barrow-Hunter*)** (eerie Dark-Ranger style firing cursed/life-siphon bone arrows) or **Hellbound (*Brimstone Stalker*)** (ember-forged bow/crossbow firing burning hex-bolts).
  - **Magic School Exclusivity:**
    - **Water Elemental Magic** is **exclusive to only 1 race** *(working assignment: **High Elves / Aelari** — e.g., Tideweaver, classic L2 Spellsinger spirit)*.
    - **Wind Elemental Magic** is **exclusive to only 1 race** *(working assignment: **Duskborn / Vael'Dusk** — e.g., Gale-Howler / Tempest Caller, classic L2 Spellhowler spirit)*.
    - **Fire Elemental Magic** is **exclusive to only 1 race** *(working assignment: **Humans / Valen** — classic L2 Pyromancer/Sorcerer spirit, OR **Hellbound / Malakor** — easily swapped to whichever race you prefer!)*.
    - **Light Magic** is **usable only by Good (Noble) and Neutral races/characters**.
    - **Dark Magic** is **usable only by Neutral and Evil races/characters**.
    - **Healing Magic** is **playable by ALL races**—with each race healing through its own distinct cultural/magical style (e.g., Light prayers, Water-mending, Rune-wards, Ancestral chants, Herbal alchemy, Blood/Soul siphoning) and bringing **different stat-targeted party buffs**.
    - *(This gives every race sharp elemental and mythic contrast across PvP, Sieges, and Olympiad matchups, while Neutral races sit uniquely in the middle with access to select Light or Dark traditions.)*
- *Full ~50-class roster & buff matrix TBD* (tanks, healers, buffers/supports, melee/ranged DPS, casters, crafters/spoilers, summoners, etc.).

---

## 5. Combat, Progression & Economy

- **Combat Mechanics & Controls:** Hybrid *Lineage 2* / *World of Warcraft* style *(specifics TBD: tab-target, resources, crowd control, movement)*.
  - **Responsive 3D Movement & Jumping:** Full character movement including **`Spacebar` jumping** (gravity, terrain/obstacle traversal, high-ground positioning).
  - **Classic *World of Warcraft* Multi-Skill Bars (Up to 6 Bars):** Players can enable **1 to 6 customizable skill bars** on screen simultaneously (up to 72 slots—bottom bars + right-side bars) for abilities, buffs, Dota-style active relics, potions, and quick-swap uniforms with live cooldowns.
  - **Scalable Graphics Quality & Stability Presets (`Low / Medium / High / Ultra` + VSync):** Real GPU pipeline scaling (shadows, PCF softness, cloud octaves, normal/specular detail, draw distance) so lowering graphics genuinely boosts FPS and stability on older GPUs or during 500-player Castle Sieges.
  - **Full Custom Hotkey / Keybind UI:** Every single action, movement key, jump, camera mode, skill-bar slot, and UI panel is **fully rebindable by the player** through an in-game Keybinds menu (saved per-user).
  - **Asymmetric Party Buffs:** Buffs granted by race-specific classes target **different types of stats**, avoiding homogenized party kits and encouraging varied, multi-racial groups so every party feels unique.
- **Leveling & Stat System (Classic *Last Kingdom* Inspired):**
  - **Manual Stat Allocation (Permanent):** Players earn manual stat points on level-up; once confirmed, **spent stat points cannot be freely reversed**.
  - **The 3-Day Stat Reset Quest (*"Pilgrimage of Unbinding"* — Confirmed):**
    - Takes **at least 3 real-world days** and plays as a meaningful world journey rather than a passive timer:
      - **Day 1 — Service & Preparation:** Complete a demanding local service for a town artisan/sage and gather rare purified ore/reagents (tying into townspeople & miners).
      - **Day 2 — The Open-World Trial:** Carry a bound relic to ancient shrines across contested open-world regions (real PvP tension & guild-escort gameplay).
      - **Day 3 — The Dawn Ritual:** After the third day's cycle completes, overcome a solo symbolic mirror-trial to wipe and refund all manually allocated stat points.
  - **6 Core Stats:**
    1. **Strength (STR):** Physical attack power, heavy melee weapons, carry weight (also helpful for miners hauling ore).
    2. **Dexterity (DEX):** Attack speed, physical accuracy, evasion/dodge, physical crit chance, bows/daggers.
    3. **Constitution (CON):** Max HP, HP regen, physical toughness, stun/poison resistance.
    4. **Intelligence (INT):** Spell damage, elemental potency, magic accuracy.
    5. **Wisdom (WIS):** Max MP, MP regen, healing power, magic & curse resistance.
    6. **Focus (FOC):** Casting speed, skill cooldown haste, critical strike multiplier, status/debuff land rate.
  - **Beginner-Friendly Clarity (Zero Misclicks):** Soft class recommendations highlighted on the stat sheet (never forced), live derived-stat preview before locking in, and small automatic base growth per level so new players can't accidentally brick a character while still rewarding smart builds.
  - **Buff & Gear Synergy:** Asymmetric race-class buffs target distinct core/derived stats (e.g., Focus/Cast Speed vs. STR/Crit vs. CON/Toughness), and gear tiers can tie into stat requirements (*Last Kingdom* feel).
- **Gear Aesthetics, Universal Crafting & Loot:**
  - Gear visual design draws on *Last Kingdom*'s grounded classic fantasy aesthetics (paired with *L2 × LOTR* high-fantasy craftsmanship).
  - **Universal Gathering & Crafting (Open to All Races — Unlimited Jobs, Uniform & Tools System):**
    - Crafting and gathering are **not restricted to any specific race**, and there is **no artificial cap on how many jobs a character can learn**—each character can level **as many professions as they are willing to dedicate the time to**.
    - **Uniform & Tools Requirement (*Last Kingdom* Heritage & Open-World PvP Risk):** Anyone who equips the required **job uniform and tools** (`MinersOutfit`, `LumberjackGear`, `BlacksmithApron`, `SkinnersGear`, `WeaversRobes`, `CardsmithApron` + `InscribingQuill`) can perform and level up that profession—creating strong visual identity in towns and genuine open-world PvP stakes: wearing any gathering/crafting uniform instead of `CombatArmor` incurs a **`+35%` incoming PvP damage vulnerability** (`vuln_mult = 1.35`, with a `3.0s` combat uniform-swap window), driving guild escorts, scout patrols, and convoy ambushes.
    - **The 6 Universal Race-Agnostic Gathering & Crafting Pipelines (`game_data/crafting/professions_and_recipes.json`):**
      - **Mining** *(Miner's Outfit + Pickaxe)* → **Blacksmithing** *(Blacksmith's Apron + Forging Hammer)* — smelting Copper, Durnwick High-Carbon Iron, Darksteel, and Deep-Vein Mithril into Heavy Plate, shields, weapons, safe-boxes, tools, and Siege Ram iron hoops.
      - **Lumberjack** *(Lumberjack's Timber-Garb + Broad Felling-Axe / Two-Man Crosscut Saw)* → **Carpentry, Bowyery & Siege-Craft** — felling tiered forests (**Young Pine**, **Highland Fir & Oak**, **Mountain Yew**, and **30-Pace Ancient Ironwood**) across *Timberwatch / Whispering Gorge*, *Elowen Reach*, *Valenford Northern Fords*, and *Karngard*. Features directional felling, stump-to-sapling regrowth (`180s`–`900s`, accelerated `20%` by Woodsman's Creed sapling replanting), and 2–4 Lumberjack cooperative crews (`+40%` chop speed on Ancient Ironwood) to craft **House Beams**, **Guild Hall Pillars**, **Lore-Bookshelves (25–150 vols)**, **Longbows / War-Greatbows**, **Arcane Staves**, and **Iron-Hoop Siege Rams**.
      - **Skinning** *(Skinner's Field Gear + Curved Knife)* → **Leatherworking** *(Skinner's/Leatherworker's Gear + Awl & Tanning Rack)* — harvesting tiered hides into Scout & Shadow-Stalker Leather Armor, quivers, twisted-sinew bowstrings, and cloaks.
      - **Weaving** *(Weaver's Robes + Shuttle & Loom)* — spinning Flax Linen, Waxed Canvas, Solmere Sun-Silk, and Nyxspire Shadow-Weave / Lyrhaven Sight-Thread into Mage Robes, Healer Vestments, gathering uniforms, and Guild War-Banners.
      - **Cardsmith** *(Cardsmith's Ink-Stained Apron `CardsmithApron` + Runed Inscribing Quill `InscribingQuill`)* — inscribing and illuminating collectible *Chronicles of Veldris* cards from Runed Vellum, Linen, Hides, Timber, Metals, and Pigments across effectiveness level gates (`Common: Lv 1` → `Uncommon: Lv 20` → `Rare: Lv 45` → `Epic: Lv 70` → `Mythic/LoreHero: Lv 90`); full rules in `game_data/tavern/rating_skins_and_cardsmith.json`.
      - Parallel open pipelines for remaining crafts (e.g., Herbalism/Alchemy, Jewelcrafting/Enchanting)—all leveled by practice with their matching uniforms & tools.
    - Racial passives may offer subtle situational perks (e.g., Stonekin Dwarves *Vein-Sense* or Human *Stubborn Hearthblood*), but **any race** can master any or all professions with zero pay-to-win.
  - *Enchanting/glow rules and world-boss drop tables TBD.*
- **Mining & Lumberjack Field Gathering (*Last Kingdom* Signature System):**
  - Players must **equip `MinersOutfit` or `LumberjackGear`** to enter the active gathering state (`attempt_mine` / `attempt_chop_lumber`), sacrificing `CombatArmor` (`+35%` incoming PvP damage) in contested mines (*Redridge Iron Outcrop*, *Durgan's Shaft*) and wild groves (*Timberwatch Old Pines*, *Whispering Gorge*).
  - Ties directly into Open-World PvP, Housing construction, and Bi-Weekly Castle Sieges—loaded ironwood siege-ram wagons and deep-mine ore haulers become high-value guild escort objectives.
- **Questing, Floating WoW `!`/`?` Markers & SWTOR 3-Choice Dialogue Wheel (GTA-Style Organic Missions):**
  - **No "Chore" Quests:** Eliminates repetitive fetch/kill-count busywork in favor of handcrafted, character-driven stories, dynamic street/roadside encounters, and multi-stage missions with real stakes.
  - **Floating World of Warcraft Overhead Quest Markers (`AFateHud` × `UForgeQuestNpcSubsystem`):** Quest-giving townsfolk project crisp, glowing 3D-to-screen medieval crests directly above their heads alongside their name & title plates:
    - **Gold `!` (`AvailableGoldBang`):** New living-town restoration, frontier, or faction-free guild-era quest ready to accept.
    - **Purple `!` (`ClassBranchPurpleBang`):** Signature **Class Branch Transfer** or **5,000-Year Lore Archive** milestone quest.
    - **Silver `?` (`InProgressSilverQuestion`):** Active objective currently underway in the surrounding frontier or town landmarks.
    - **Gold `?` (`ReadyToTurnInGoldQuestion`):** Objective completed—return to the NPC to resolve the story beat and claim XP, Valenford Prosperity, and role affinity.
    - Walking within interaction range reveals a **`[F] or Click to Talk`** prompt; players can press **`F`** or **Left-Click** the projected crest/nameplate to open dialogue immediately.
  - **SWTOR-Inspired Interactive 3-Choice Dialogue Wheel:** Every quest-giver conversation opens a dark-gold cinematic dialogue panel with **3 clickable wheel wedges** (also selectable via keys **`1`**, **`2`**, **`3`** without triggering action-bar skill casts, and **`Esc`** to close):
    1. **Choice 1 — Gold Shield (`[Vanguard / Tank]`):** Steadfast, honorable, frontline-protection ethos (`VanguardNoble`, builds Tank affinity).
    2. **Choice 2 — Crimson Blade (`[Tactical / DPS]`):** Bold, decisive, offensive-initiative ethos (`BoldTactical`, builds DPS affinity).
    3. **Choice 3 — Emerald Dawn (`[Compassionate / Heals]`):** Empathetic, diplomatic, arcane/restorative ethos (`CompassionateArcane`, builds Heals affinity).
    - Hovering a wedge previews the character's full spoken reply; choices dynamically shape NPC reactions, quest branching, and the hero's dominant Tank/DPS/Heals role affinity heading into the Lv. 15–25 1st Class Transfer.
  - **Valenford Plaza Starter Roster (4 Live Quest-Givers):** *Captain Elara* (Valenford Watch Commander — Old River Bridge restoration), *Blacksmith Torin* (Master Forge-Smith — Ironhollow Ore Cart & Artisan Path), *Chronicler Maelis* (Keeper of the 5,000-Year Archive — Purple `!` Echoes of Highspire & 4 Paths to 60), and *Sentinel Varen* (Tavern & Border Marshal — 5,000-Start ELO Tavern Games & Highspire Border Watch).
  - **Tangible Impact on Towns & Townspeople:** Completing quests raises live **Town Prosperity** (e.g., Valenford Prosperity %) and materially helps citizens (restoring bridges, freeing ore carts, unlocking NPC services, better stock, and stronger defenses)—tying PvE storytelling directly into the guild/castle tax economy.
  - **Class Quests Included:** Branching class trials weave directly into real town/world crises rather than feeling like artificial grind checklists.
- **Four Complete Level 1–60 Leveling Paths (Tracked Live via `[L]` + Classic WoW Lv. 1–60 XP Bar):**
  - Every player can progress **all the way from Level 1 to Level 60** along any single path—or mix all four freely at any time—with **strict zero pay-to-win** and zero forced chore-grinding. Cumulative XP earned on each path is tracked alongside the classic WoW purple-and-gold Lv. 1–60 XP bar:
    1. **Path 1 — Living Towns & SWTOR Campaigns (`LivingTownCampaign`):** Handcrafted GTA-style settlement restoration stories, SWTOR 3-choice dialogue chains, Town Prosperity milestones, and racial class transfers across Valenford, the 10 castle cities, and ~40 villages.
    2. **Path 2 — Wilderness Hunts, Dungeons & 46+ Collectible Lore Books (`WildernessGrindAndDungeons`):** Open-world monster hunting, Highspire Frontier expeditions, ancient ruins, 5-player dungeons, world bosses, and discovering Veldris's 10+ page collectible Lore Tomes.
    3. **Path 3 — Artisan, Miner, Lumberjack & Merchant Frontier (`ArtisanTradeFrontier`):** Leveling through universal race-agnostic gathering & crafting in uniforms (`MinersOutfit`, `LumberjackGear`, `BlacksmithApron`, `SkinnersGear`, `WeaversRobes`, `CardsmithApron`), contested Ironhollow ore runs, cooperative Scots Pine / Ancient Ironwood felling crews, Master Forge contracts, and guild supply caravans.
    4. **Path 4 — Border PvP, Sieges & Ranked Tavern Mini-Games (`ContestedPvpAndTavern`):** Highspire Border Skirmishes, open-world Guild Wars, Bi-Weekly Castle & Monthly Guild Hall Sieges, Olympiad bouts, and ranked `5,000`-start Chess ELO Tavern Mini-Games (*Chronicles of Veldris* 16-player Card Tournaments, *War-Table of the Ten Castles* 5v5 Lane Battle, and *Redtusk Proving Grounds* 6v6 Medieval Skirmish).
- **Collectible Lore Books & Libraries (*Skyrim* Inspired — Target: ~1,000 Unique Books, Minimum 10 Pages Each):**
  - Roughly **1,000 unique, readable multi-page books** (every book **a minimum of 10 pages**, enforced by automated schema validation) found across the world (towns, villages, ruins, dungeons, rare vendors, and quests).
  - **Functional Lore:** Reading books reveals world history (including lore referencing all 10 castles/cities from day one), hidden clues that directly help solve **quests and missions**, regional secrets, and ancient legends.
  - **Physical Collection & Libraries:** Books are physical inventory items that can be **stored and displayed in player Houses, Guild Halls, and Castles**—turning Guild Hall and Castle libraries into shared knowledge vaults and collectible treasures (and naturally reinforcing housing progression alongside the capped Town Banker).
- **Open-World Housing, Guild Halls, Bankers, Henchmen & Lockpicking (*Ultima Online* × *Skyrim* Inspired — Locked Ruleset `1: A, A, A`):**
  - **Locked Decision 1A — Hard-Capped Town Bankers (`10,000g` + `40` Item Slots, Safe-Zone Only):**
    - Safe-zone **Town Bankers enforce a strict hard cap of `10,000` gold and `40` item slots** per character (never bypassable via pay-to-win), canonically established by the Second Guild Charter (`game_data/housing/estates_catalog.json`).
    - Once players outgrow the banker cap, they are naturally driven to **purchase real estate/housing, upgrade estates, acquire Guild/Clan Halls, or conquer Castles** across the 6 property tiers (`Cottage`, `Townhouse`, `Manor`, `PurchasableGuildHall`, `ConquerableGuildHall`, `CastleVault`) to store and defend their growing wealth and Lore Book libraries.
  - **Physical Housing & Guild Halls (Open-World, In-Town & Conquerable):**
    - Open-world player houses (`Cottage`, `Townhouse`, `Manor`) and Guild Halls (inspired by *Ultima Online*), serving as real physical homes, expanding vault storage, bookshelf libraries, and guild headquarters across the world.
    - **In-Town Purchasable Guild Halls (`PurchasableGuildHall`):** Select Guild Halls can be purchased directly inside towns/cities (e.g., *Guild Hall of the Dawn* in Valenford, *Stonekin Miners' Guild Hall* in Durnwick)—giving safe-zone access while owing a **town protection tax** to the guild that owns the adjacent Castle.
    - **Conquerable Guild Halls (`ConquerableGuildHall` — Monthly Siege Timer):** Special stronghold Guild Halls can be **conquered by guilds on a monthly scheduled siege timer** (similar to the bi-weekly Castle Siege window)—giving rising and mid-sized guilds their own recurring territorial warfare and prestigious tax-free headquarters.
  - **Locked Decision 2A — 4 Hidden Henchman Tiers Redacted Until Combat (Daily Upkeep Gold Sink):**
    - Homeowners and Guild leaders can hire up to their property tier's cap of NPC guards across **4 distinct tiers** (each with an upfront hire fee and daily gold upkeep):
      1. **Militia Watch (`MilitiaWatch`):** Affordable spear-and-buckler watchman (`detects_stealth: false`).
      2. **Veteran Mercenary (`VeteranMercenary`):** Heavy polearm siege-veteran (`detects_stealth: false`, high burst once cover breaks).
      3. **Arcane Sentinel (`ArcaneSentinel`):** Expensive battlemage ward-breaker (`detects_stealth: true`, mid-range true-sight detection).
      4. **Shadow-Bane Elite (`ShadowBaneElite`):** Costliest master anti-stealth hunter (`detects_stealth: true`, long-range anti-stealth detection & lockdown).
    - **Hidden Security (Fog-of-War Rule):** All 4 tiers wear identical plain Militia Watch livery and display the exact same public label (**"Estate Guard"**). A robber **cannot inspect, scan, or know** a guard's tier, stats, or anti-stealth capability **until after combat actually erupts**—preserving high-stakes heist tension and homeowner bluffing strategy.
  - **Late-Progression Stealth Robbery & Physical Safes (Skyrim-Style Lockpicking & Expanding Treasury Space):**
    - Classes with stealth unlock the ability later in progression to infiltrate and rob player housing.
    - Houses, Guild/Clan Halls, and Castles feature physical **Safes / Vaults**. Once a stealth robber locates the safe, they must crack it using a **Skyrim-style skill-based lockpicking minigame** (tension pins and hidden sweet-spot angle) while risking hidden guard patrols or returning owners.
    - **Unlimited Money, Physical Space Cost:** Safes can hold an **unlimited amount of money**, **but the more money stored inside, the more physical room/footprint (`max_safe_footprint_m2`) it takes up** in the house, Clan Hall, or Castle—visually turning vast wealth into expanding vaults/treasuries and creating a natural reason for rich players and tax-collecting guilds to upgrade to larger estates, Clan Halls, and Castles.
  - **Locked Decision 3A — Instant Criminal Flag (`Purple -> Red Karma`) on Failed Lockpick or Guard Detection:**
    - Failing a lockpicking attempt (snapping a pick) or being detected by any patrolling Estate Guard **immediately flags the robber with criminal Karma (`PurpleToRedKarma`)**, stripping safe-zone protection, alerting nearby estate defenders, and exposing the caught housebreaker to homeowners, guards, and bounty hunters (with classic *Lineage 2* chaotic gear-drop risk on death).
  - *Catalog & Lore Reference:* Authoritative caps, property tiers, 4 henchman tiers, and 6 starter estates in Valenford & Durnwick live in `game_data/housing/estates_catalog.json`, accompanied by Books 26–28 in `game_data/books/housing_thieves_books.json`.
- **Tavern & Inn Multiplayer Mini-Games (Discovered Organically From NPCs — Separate `5000`-Start Chess ELO, Unique Named Ranks & Time-Proportional Gold Payouts):**
  - Players learn how to play **3 built-in multiplayer mini-games** by talking to specific NPCs inside **Taverns and Inns/Hotels** across towns and villages (*The Gilded Stag Tavern* in Valenford, *The Anvil & Flagon Tavern* in Durnwick, *The Silver Lantern Tavern* in Elowen Reach, *The Sun-Arch Caravanserai* in Solmere)—turning safe-zone taverns into lively competitive social hubs (**strict zero pay-to-win**: zero paid ELO boosts, entry tickets, cards, or gear advantages):
    1. **`CardTournament` — Chronicles of Veldris (*MTG / Hearthstone* Inspired):** Collectible lore-based card game played at tavern tables; all 40+ cards earned strictly in-game. Features on-demand **16-player, 4-round single-elimination tournaments** that auto-launch as soon as 16 trained players sign up (`16 → 8 → 4 → 2 → Tavern Champion`).
    2. **`LaneBattle5v5` — War-Table of the Ten Castles (*Dota 2 / League of Legends* Inspired):** **5v5** queued tactical lane-battle mode (styled as an enchanted tavern war-table / magical arena) pitting two balanced teams of 5 against each other using equalized mythic champions.
    3. **`MedievalSkirmish6v6` — Redtusk Proving Grounds (*CS / CoD* Inspired — Strictly Period-Correct Medieval, Zero Guns):** **6v6 (2 teams of 6)** queued Best-of-11 tactical matches (ideal for 1st-person or 3rd-person) strictly using period-correct medieval weapons: **recurve bows, yew longbows, war-greatbows, crossbows, throwing spears/javelins, slings, buckler/kite shields, and daggers**.
  - **Separate `5000`-Start Chess ELO Per Mini-Game (`engine/crates/tavern_games/src/elo.rs`):**
    - Each of the 3 mini-games maintains its own **completely independent Chess ELO ladder** starting at **`5000`** (hard floor `1000`), using `E = 1 / (1 + 10^((Rb - Ra) / 400))` and `Ra_new = max(1000, round(Ra + K * (S - E)))` with adaptive K-factors: **`K = 40`** (Provisional, `< 10` games), **`K = 32`** (Standard, `10+` games & `< 5800` ELO), and **`K = 24`** (High-Tier Master, `5800+` ELO).
    - In `CardTournament`, ELO updates per 1v1 bracket match; in `LaneBattle5v5` and `MedievalSkirmish6v6`, each player evaluates `E` against the opposing team's average ELO and updates individually.
  - **7 Unique Named Ranks Per Mini-Game (`5000` Starting Tier `Tier4Silver` → `6200+` Apex Tier `Tier7Sovereign`):**
    - **`CardTournament`:** *Tavern Novice* (`< 4200`) → *Copper Scribe* (`4200–4599`) → *Iron Dealer* (`4600–4999`) → ***Silver Chronicler*** (`5000–5399`, Start) → *Gilded Archivist* (`5400–5799`) → *Mythril Oracle* (`5800–6199`) → ***Grand Archon of the Table*** (`6200+`).
    - **`LaneBattle5v5`:** *Ash Scout* (`< 4200`) → *Iron Vanguard* (`4200–4599`) → *Bronze Tactician* (`4600–4999`) → ***Silver Commander*** (`5000–5399`, Start) → *Golden Warlord* (`5400–5799`) → *Mythril Strategos* (`5800–6199`) → ***Sovereign General*** (`6200+`).
    - **`MedievalSkirmish6v6`:** *Straw-Target Recruit* (`< 4200`) → *Fletcher's Hand* (`4200–4599`) → *Quiver-Guard* (`4600–4999`) → ***Silver Marksman*** (`5000–5399`, Start) → *Gilded Deadeye* (`5400–5799`) → *Mythril Longbow* (`5800–6199`) → ***Phantom Sovereign*** (`6200+`).
  - **Tiered Matchmaking Search Window:** Queues start strictly at **`±150` ELO**, expand by **`+50` ELO every `15` seconds**, and cap at **`±600` ELO** (reached at `135s`), followed by minimum-delta team snake-drafting (`<= 75` ELO team mean gap target) and escalating abandon lockouts (`5m → 15m → 60m`).
  - **Economy-Calibrated Time-Proportional Winner Gold Payouts (`engine/crates/tavern_games/src/rewards.rs` & `game_data/tavern/elo_rankings_and_rewards.json`):**
    - Calibrated directly to Veldris's core economy (Banker cap `10,000g`, Militia Watch `150g/day` upkeep / `500g–1,500g` hire, Cottage `15,000g–25,000g`, Townhouse `45,000g–75,000g`, Manor & Guild Hall `120,000g–250,000g`).
    - **Winners-Only Time-Proportional Formula (`loser_gold = 0`):** `winner_gold = round((floor(clamp(duration_secs, min_secs, max_secs) * gold_per_min / 60) + min(rounds_won, max_rounds) * round_bonus) * prestige_multiplier)`, where tier prestige scales smoothly from **`1.00x`** (`Tier1Novice`) to **`1.12x`** (`Tier4Silver` at `5000` ELO) up to **`1.25x`** (`Tier7Sovereign` at `6200+` ELO):
      - `CardTournament`: `8–55 min` clamped window, `55g/min + 125g/round` (up to `4` rounds) — e.g., `2,716g` for a 35-min 4-round win at Silver (`5000` ELO), capped at `4,406g` at Sovereign (`6200+`).
      - `LaneBattle5v5`: `10–45 min` clamped window, `50g/min + 60g/milestone` (up to `3`) — e.g., `1,882g` for a 30-min win at Silver (`5000` ELO), capped at `3,038g` at Sovereign (`6200+`).
      - `MedievalSkirmish6v6`: `6–25 min` clamped window, `55g/min + 25g/round` (up to `7` rounds) — e.g., `1,120g` for a 15-min win at Silver (`5000` ELO), capped at `1,938g` at Sovereign (`6200+`).
    - **Anti-AFK & Anti-Stall Protections:** Matches shorter than `60s` (`ANTI_AFK_MIN_MATCH_SECONDS`) are blocked and pay `0g`; stalling past each mode's `max_active_seconds` cap awards `0` extra gold; losers always earn `0g` (preventing AFK loss-farming) — strictly zero pay-to-win.
  - **Rating-Unlocked Cosmetic Skins (`5v5` Hero Skins & `6v6` Medieval Weapon & Player Skins — `game_data/tavern/rating_skins_and_cardsmith.json`):**
    - **Purely Cosmetic / Zero Pay-to-Win:** Every skin grants **zero combat stats** and cannot be bought; skins unlock permanently when a player reaches **`5000` (`Tier4Silver`)**, **`5400` (`Tier5Gilded`)**, **`5800` (`Tier6Mythril`)**, or **`6200` (`Tier7Sovereign`)** ELO on that mini-game's isolated ladder:
      - **`LaneBattle5v5` Hero Skins (12 Medieval-Fantasy Skins):** Unlocked at *Silver Commander* (`5000`: *Silvercrest Bulwark*, *Silverglade Aqueduct Weaver*, *Highspire Horizon Ranger*), *Golden Warlord* (`5400`: *Gilded Sunvault Champion*, *Ember-Crown Cinderblade*, *Gilded Gale Shadow-Dancer*), *Mythril Strategos* (`5800`: *Mythril Thane of Ironhollow*, *Mythril Arch-Tempest*, *Mythril-String Greatbow Ravager*), and *Sovereign General* (`6200`: *Sovereign Regent of the Ten Castles*, *Sovereign Dread-Monarch*, *Sovereign Elder-Scale Invoker*).
      - **`MedievalSkirmish6v6` Weapon & Player Skins (10 Weapon Skins + 8 Player Skins — Zero Guns):** Strictly period-correct medieval weapon skins across **Longbows, Crossbows, Javelins, Twin Daggers, and Bucklers** (e.g., *Silver-Fletched Valen Longbow*, *Durnwick Steel-Prod Arbalest*, *Alderwatch Silver-Guard Twin Daggers*, *Solmere Sun-Brass Throwing Javelins*, *Gilded Sun-Boss Duelist Buckler*, *Gilded Siege-Windlass Crossbow*, *Mythril-Limbed Starbow*, *Nyxspire Crescent Twin Daggers*, *Phantom Sovereign Ironwood War-Greatbow*, *Sovereign Redtusk Spear & Buckler Set*) paired with 8 matching skirmisher armor/cloak player skins across *Silver Marksman* (`5000`), *Gilded Deadeye* (`5400`), *Mythril Longbow* (`5800`), and *Phantom Sovereign* (`6200`).
  - **Persistent Card Collection, Custom Decks & Universal `Cardsmith` Profession (`Chronicles of Veldris`):**
    - **Persistent Collection & Custom Deck Building:** All cards earned via Starter Tavern Decks, Town Quests, Tavern Rival duels, collectible Lore Books, 16-player Tournament finishes, or Cardsmith crafting are stored permanently in the player's `CardCollection` ledger (zero paid packs). Players assemble and save up to **10 custom decks** (`20–30` cards, **`30`-card** standard for 16-player tournaments; max **`2`** copies per standard card, max **`1`** copy per `LoreHero` legend) strictly from cards they own—validated on tournament queue entry. Surplus copies can be traded player-to-player or salvaged into Runed Vellum and Luminous Ink.
    - **Universal `Cardsmith` Profession (`CardsmithApron` + `InscribingQuill`):** Open to **all 9 playable races** with no profession cap (and subject to the standard `+35%` incoming PvP damage vulnerability while wearing `CardsmithApron` outside safe zones). Players craft cards at Tavern Scriptorium Desks, Player House Study Desks, or Guild Hall Vellum Presses under strict effectiveness level gates: **`Common` (`Lv 1`)**, **`Uncommon` (`Lv 20`)**, **`Rare` (`Lv 45`)**, **`Epic` (`Lv 70`)**, and **`Mythic / LoreHero` (`Lv 90`)**.
- **Complete 13-Profession Universal Gathering & Crafting Ecosystem (Race-Agnostic, Unlimited Jobs, Uniform+Tool Gated):**
  - **6 Gathering Professions:**
    1. **Mining (Dedicated Named Map Mines):** Specific named Mine locations across Veldris (*Ironhollow Quarry*, *Silvervein Deep*, *Obsidian Hollow*, *Sunstone Delve*, *Mithril Abyss*, *Runesteel Caldera*) yield tiered ores feeding **Blacksmithing**.
    2. **Lumberjack:** Vast conifer/oak forests with deterministic tree felling & regrowth feeding **Woodworking**.
    3. **Skinning:** Hides and pelts from felled beasts feeding **Leatherworking**.
    4. **Hunting:** Stalking & dressing wild game across biomes for meats (venison, wild boar, highland elk, drake flank) feeding **Cooking** (pairs naturally with Skinning).
    5. **Fishing:** Rivers, lakes, coasts & deep-sea shoals for fish meats feeding **Cooking** (+ rare scales/oils for **Apothecary**).
    6. **Gardening (Wild Foraging + Plantable House/Guild Hall Plots — Locked 1A):** Foraging wild flowers, herbs, vegetables & fruits across biomes AND tending plantable garden beds at player Houses & Guild Halls for rare crops feeding both **Apothecary** and **Cooking**.
  - **7 Crafting Professions:**
    7. **Blacksmithing (Plate Armor & Metal Weapons ONLY):** Crafts **Plate Armor**, **1H/2H Swords**, **Polearms**, **1H/2H Axes**, **1H/2H Maces**, **Daggers**, and **Shields** — explicitly **excluding Bows and Wooden Staves**.
    8. **Woodworking:** Uses Lumberjack timber to craft **Bows**, **Crossbows**, **1H/2H Staves**, AND **Furniture, Fixtures & Decor** for **Player Houses, Castles, and Clan/Guild Halls** (tables, thrones, weapon racks, bookshelves, beds, alchemy benches, banners, timber fortifications).
    9. **Leatherworking:** Crafts **Leather Armor**, quivers, saddles & pouches.
    10. **Weaving:** Crafts **Cloth Armor**, cloaks, guild tabards & tapestries.
    11. **Cooking (Timed Well-Fed Buffs — Locked 2A):** Combines Hunting meats, Fishing meats & Gardening produce into meals & guild feasts granting **30–60 min stat/regen buffs** (strictly **1 active Meal Buff + 1 active Apothecary Elixir/Potion Buff** at a time for clean PvP/Siege balance).
    12. **Apothecary (Locked 2A):** Uses Gardening flowers/herbs (+ rare reagents) to brew **Potions, Elixirs, Salves & Antidotes** (max 1 active Elixir alongside 1 active Meal Buff).
    13. **Cardsmith:** Crafts collectible cards for *Chronicles of Veldris* (`CardCollection` + skill-level card tiers).
- **Lv. 1–60 Equipment Progression, Lv. 30+ Set Bonuses, WoW×L2 Weapons & Zero-Safe-Floor Enchanting:**
  - **3 Armor Weights Across ~15 Named Tiers (Every 3–5 Levels: Lv. 1, 5, 9, 13, 17, 21, 25, 30, 34, 38, 42, 46, 50, 55, 60):** **Cloth**, **Leather**, and **Plate** obtainable via **Monster/NPC Drops**, **Town Merchants/Auction House**, OR **Player Crafting**.
  - **Lv. 30+ Graduated 2 / 3 / 4 / 5-Piece Set Bonuses *(Helm, Chest, Legs, Gloves, Boots)*:** Levels 1–29 stay clean standalone pieces; starting at Lv. 30, matching sets grant modest incremental bonuses at 2, 3, 4, and 5 pieces that steadily grow in impact through Lv. 60 to reward set continuity.
  - **WoW × Lineage 2 Weapon System & Per-Weapon Proficiency (`1..=300`, capped at `Level × 5`):**
    - Characters build independent **Weapon Skill** by fighting with each weapon family (improving hit accuracy, crit precision & glancing-blow mitigation).
    - **Class-Tied Affinities:** Archers/Rangers are tied to **Bows & Crossbows** (+ Daggers backup); Mages wield **2H Staves**, **1H Staves** (+ offhand focus/tome), and **Daggers**; Shield-capable classes (Tanks, armored Clerics/Healers & eligible Fighters) pair **Shields** with appropriate **1H weapons**; Melee Fighters/Knights wield **Two-Handed Swords**, **Polearms**, 1H+Shield, Axes, Maces, or Dual-Wield per specialization.
  - **High-Stakes Lineage 2 Enchanting — ZERO Safe `+1..+3` Floor (Locked 3A):**
    - Every enchant scroll starting at **`+0 → +1`** carries a small, steadily growing chance to break the item (server-authoritative RNG + Class A WAL atomic commit; strict Zero Pay-to-Win).
    - On break, the item shatters into **Enchantment Crystals/Shards** proportional to its tier & enchant level for crafters/alchemists to recycle (healthy permanent item sink).
- **PvE Content — Multi-Day Epic Raid Bosses, Attunement Quests & Iconic Boss Jewels (100% Original Veldris IP):**
  - **Lair Raid Bosses (`9–18` players, `24–48h` randomized respawn):** Scaled party loot, Enchant Scrolls, rare crafting mats & slim chance at a **Lesser Boss Jewel**.
  - **Grand Sanctum Bosses (`27–45` players, `3–5 day` randomized respawn, Mandatory Boss Entry Quest):** Forged Lair Seal/Ward required to enter; drops multiple Set Pieces, High-Tier Enchant Scrolls, Boss Reagents & rare **Grand Boss Ring/Earring**.
  - **Calamity / Elder World Bosses (`45–90+` players, `7–11 day` randomized respawn, Multi-Step Lore Attunement Quest + Open Contested Lair PvP):** Scaled multi-party Raid Caches + ultra-rare **Mythic Boss Relic Jewels** (*Signet of the Ash-King*, *Earring of the Tempest Wyrm*, *Tear of Vaelor*, *Band of the Shattered Sun*, *Collar of the Hollow Sovereign* — strictly earn-only, zero pay-to-win).
- **Client Footprint Target:** **~60–75 GB Base Install** (UE 5.9 IoStore + Oodle Kraken, playable at **~12–15 GB Chunk 0** for Valenford + Tavern while outer regions stream) + optional free **25–35 GB 4K Ultra Texture Pack** DLC.

---

## 6. World, Lore & Art Direction

- **Visual Style & Atmosphere (*Lineage 2* × *Lord of the Rings* Hybrid):**
  - Combines the **grounded, mythic medieval realism** of *Lord of the Rings* (weathered ancient stonework, sweeping natural biomes, believable timber-and-stone towns, deep history) with the **soaring gothic/high-fantasy grandeur** of *Lineage 2* (iconic silhouettes visible from miles away, ornate carved arches, tiered siege walls, glowing banners, and rich fantasy gear aesthetics).
- **Musical Score & Seamless Adaptive Audio (*Skyrim* × *Lineage 2* × *LOTR* Priority):**
  - **Location Diversity:** Unique musical leitmotifs & instrumentation for all 10 Castles/Cities, all 9 Racial Homelands, Contested Mines, Dungeons, and lively Tavern folk-music suites (e.g., sunlit horns/strings in Valenford, deep alpine brass/anvils/choir in Durnwick, misty harp/flute in Elowen Reach, stormy coastal drums in Ashencrown, haunting subterranean strings/choir in Nyxspire & Mournhaven).
  - **Seamless State Machine (`audio_engine`):** Multi-stem vertical layering & smooth horizontal crossfading tied directly to the 24h Day/Night clock, Zone borders, Stealth/Heist tension, PvP/Hidden Guard ambushes, Olympiad 1v1s, and Castle Sieges.
  - **100% Original Ownership:** All shipped music composed/licensed cleanly with full IP ownership.
- **The 10 Major Castles & Adjacent Cities (80%–100% Scale — 7 at Launch, 3 via Expansions):**
  - *All 10 castles/cities are referenced in launch lore, NPC dialogue, maps, and trade rumors from day one; **7 release at launch**, with the final **3 slow-rolled one per major expansion**.*
  - **Launch Castles & Cities (7):**
    1. **Highspire Citadel & Valenford (100% Scale — The Biggest City / Lv. 15–20 Hub)** *(Golden River Valley Crossroads)*
       - **Look:** Terraced pale-limestone citadel with bronze-tipped spires overlooking a grand sunlit river-port and open-air Auction Square.
       - **Economy:** Continental trade crossroads, caravan exchange, guild halls, and world-launching quests for Level 15–20 players.
    2. **Ironhollow Keep & Durnwick (95% Scale)** *(Misty Alpine Crags & Deep Mines)*
       - **Look:** Dark granite mountain fortress beside waterfalls with narrow switchback siege ramps above a forge-lit slate-roofed mining city.
       - **Economy:** Heavy mining, rare ore smelting, master armor/weapon forging (heart of the *Last Kingdom* Miner's Outfit runs).
    3. **Sunvault Keep & Solmere (95% Scale)** *(Sun-Baked Terraced Canyons & Golden Steppes)*
       - **Look:** Towering ochre-and-ivory sandstone fortress with carved sun-arches overlooking tiered oasis plazas and arched bazaar streets.
       - **Economy:** Gem-cutting, fine jewelry, silks, rare dyes, spices, and long-haul caravan trade.
    4. **Thornwatch Bastion & Elowen Reach (90% Scale)** *(Ancient Mist-Forest & Sunken Ruins)*
       - **Look:** Slender silver-grey gothic towers woven around ancient trees and monoliths, linked by sky-bridges above a lantern-lit river-forest city.
       - **Economy:** Enchanted timber, alchemy, bowyery, herbalism, and ancient relic scholarship.
    5. **Ashencrown Fortress & Blackwater Crossing (90% Scale)** *(Storm-Swept Basalt Coast)*
       - **Look:** Stark dark-basalt fortress on volcanic sea cliffs with twin amber-lit lighthouse siege towers above a rugged sea-walled port city.
       - **Economy:** Maritime shipping, mercenary contracts, deep-sea rare goods, and high-risk frontier trade.
    6. **Mirrorwater Citadel & Lyrhaven (90% Scale)** *(Crystal Lake & Canal Isles)*
       - **Look:** Gleaming white-and-blue-slate island citadel connected by graceful stone causeways to a terraced canal city of bridges and spires.
       - **Economy:** Arcane scrolls, enchanting supplies, fine glasswork, luxury crafting, and barge shipping.
    7. **Redstone Bastion & Oakhaven (85% Scale)** *(Rolling Amber Plains & Horse-Lords' Heartland)*
       - **Look:** Warm red-stone hill fortress ringed by wooden palisades and stone watchtowers above a sprawling plains trade city and grand stables.
       - **Economy:** Mount breeding/stables, grain & provisions, leathercraft, and cavalry/archery arms.
  - **Planned Expansion Castles & Cities (3 — Released 1 Per Expansion, Seeded in Launch Lore):**
    8. **Expansion 1 — Frostspire Hold & Karngard (85% Scale)** *(Glacial Tundra & Frozen Mountain Pass)*
       - **Look:** Heavy buttressed frost-stone fortress crowned with jagged ice-rimmed battlements above a timber-and-stone hearth-lit winter city.
       - **Economy:** Cold-forged steel, heavy furs, monster-hunting trophies, and hardy northern beasts.
    9. **Expansion 2 — Duskveil Citadel & Grimhollow (80% Scale)** *(Fog-Shrouded Marshlands & Ancient Barrows)*
       - **Look:** Tall, brooding gothic black-stone spire citadel rising out of mist-choked wetlands above a cobbled, lantern-lit border city.
       - **Economy:** Shadow/rare reagents, swamp alchemy, dark enchanting materials, and bounty-hunter contracts.
    10. **Expansion 3 — Cinderfall Keep & Vaelor's Anvil (80% Scale)** *(Scorched Obsidian Highlands & Geothermal Ridges)*
        - **Look:** Massive obsidian-and-iron war citadel perched over glowing lava fissures above an armored endgame frontier bastion-city.
        - **Economy:** Endgame volcanic ores, master-tier weapon enchanting catalysts, raid-boss trophy markets, and siege supplies.
- **World Geography & Settlement Hierarchy:**
  - **Racial Starting Villages → Racial Cities (~50% Scale):** Each of the 7–10 races begins in its own smaller starting village adjacent to a regional racial city roughly **50% the size of Highspire/Valenford**.
  - **The Biggest City (100% Scale — Level 15–20 Crossroads):** Players naturally funnel toward **Valenford / Highspire Citadel** around **Levels 15–20** (aligning right with the 1st Class Transfer), which launches them outward to explore the wider continent.
  - **~40 Total Villages:** Roughly **40 villages** of starting-village scale dotted across the world—fueling GTA-style organic town quests, local trade, mining camps, and regional lore (all towns/villages are strict safe zones).
  - **10 Major Castles & Cities (80%–100% Scale):** Ten major castle/city pairs ranging from **80% to 100% scale**, each with its own **distinct local economy**, resources, and trade character.
- **World History & Deep Lore (5,000-Year Timeline):**
  - **5,000 Years of Recorded & Mythic History:** Deep multi-age lore spanning up to **5,000 years prior to the present era** (*Lord of the Rings* / *Elder Scrolls* gravitas).
  - **Living Environmental Storytelling:** Ancient legends, heroes, traitors, kings, and archmages from across those 5,000 years are continuously woven into the world—referenced in **NPC dialogue and town quests**, chronicled across the **~1,000 collectible books** (often with competing racial perspectives), and memorialized physically through **statues, ruined monuments, bridges, valleys, castles, and towns named after them**.
  - *Detailed 5,000-year timeline, Ages, and legendary historical figures to be fleshed out in `LORE.md`.*

---

## 7. Development Roadmap & Phase 1 Vertical Slice

> Even when designing a massive MMO vision (~50 classes, 7–10 races, guild warfare), building a **modular architecture** and shipping a **small playable vertical slice** first lets us prove combat, networking, and progression early—then scale content cleanly.

- **Phase 1 Slice Scope:** *TBD* (e.g., 1 zone, 2–3 races, 3–4 starter classes, core combat, loot, guild prototype)
