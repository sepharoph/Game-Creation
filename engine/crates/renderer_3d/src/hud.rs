//! Hardware-Accelerated 2D In-Game HUD Overlay:
//!   - Classic L2/WoW Character Unit Frame (HP, MP, PvP Flag, Uniform)
//!   - Classic World of Warcraft 12-Slot Action Skill Bar (live cooldowns, active glows, custom keybind tags)
//!   - Full Custom Keybind / Hotkey Remapping Menu (rebind every action live!)
//!   - Skyrim-Style Two-Page Open-Book Parchment Lore Reader (10+ page books)
//!   - Permanent 6-Stat Allocation Sheet

use bytemuck::{Pod, Zeroable};
use world_schema::{BaseArchetype, CameraViewMode, CoreStats, LoreBook, ProfessionUniform, PvpFlagState};

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
pub struct HudVertex {
    pub ndc_pos: [f32; 2],
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveHudPanel {
    None,
    LoreBookReader,
    CharacterStats,
    Keybinds,
    Options,
}

/// One slot on the World of Warcraft–style bottom action skill bar.
#[derive(Debug, Clone)]
pub struct SkillBarSlot {
    pub key_label: String,
    pub short_name: String,
    pub accent_rgb: [f32; 3],
    pub cooldown_frac: f32, // 0.0 = ready, 1.0 = full cooldown
    pub is_active: bool,
}

/// One editable row inside the Custom Keybinds UI.
#[derive(Debug, Clone)]
pub struct KeybindRowHud {
    pub action_label: String,
    pub key_label: String,
}

pub struct HudSnapshot<'a> {
    pub player_name: &'a str,
    pub archetype: BaseArchetype,
    pub level: u32,
    pub hp_fraction: f32,
    pub mp_fraction: f32,
    pub stats: CoreStats,
    pub uniform: ProfessionUniform,
    pub pvp_state: PvpFlagState,
    pub ore_mined: u32,
    pub zone_name: &'a str,
    pub is_safe_zone: bool,
    pub world_hour: f32,
    pub camera_mode: CameraViewMode,
    pub network_status: &'a str,
    pub toast_message: &'a str,
    pub active_panel: ActiveHudPanel,
    pub current_book: Option<(usize, usize, usize, &'a LoreBook)>,
    pub skill_bars: &'a [Vec<SkillBarSlot>],
    pub visible_skill_bars: u8,
    pub keybind_rows: &'a [KeybindRowHud],
    pub selected_keybind_row: usize,
    pub awaiting_rebind: bool,
    pub fps: f32,
    pub frame_ms: f32,
    pub quality_label: &'a str,
    pub vsync_on: bool,
    pub selected_option_row: usize,
}

pub struct HudBuilder {
    width: f32,
    height: f32,
    pub vertices: Vec<HudVertex>,
}

impl HudBuilder {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1) as f32,
            height: height.max(1) as f32,
            vertices: Vec::with_capacity(6144),
        }
    }

    fn px_to_ndc(&self, x: f32, y: f32) -> [f32; 2] {
        [(x / self.width) * 2.0 - 1.0, 1.0 - (y / self.height) * 2.0]
    }

    pub fn push_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let p0 = self.px_to_ndc(x, y);
        let p1 = self.px_to_ndc(x + w, y);
        let p2 = self.px_to_ndc(x + w, y + h);
        let p3 = self.px_to_ndc(x, y + h);
        for p in [p0, p2, p1, p0, p3, p2] {
            self.vertices.push(HudVertex { ndc_pos: p, color });
        }
    }

    pub fn push_panel(&mut self, x: f32, y: f32, w: f32, h: f32, bg: [f32; 4], border: [f32; 4]) {
        self.push_rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, border);
        self.push_rect(x, y, w, h, bg);
    }

    pub fn push_text(&mut self, mut x: f32, y: f32, scale: f32, text: &str, color: [f32; 4]) {
        for ch in text.chars() {
            let glyph = glyph_5x7(ch.to_ascii_uppercase());
            for (row_idx, row_bits) in glyph.iter().enumerate() {
                for col_idx in 0..5 {
                    if (row_bits >> (4 - col_idx)) & 1 == 1 {
                        self.push_rect(
                            x + col_idx as f32 * scale,
                            y + row_idx as f32 * scale,
                            scale,
                            scale,
                            color,
                        );
                    }
                }
            }
            x += 6.0 * scale;
        }
    }

    pub fn push_wrapped_text(
        &mut self,
        x: f32,
        mut y: f32,
        max_chars: usize,
        scale: f32,
        text: &str,
        color: [f32; 4],
    ) {
        let mut line = String::new();
        for word in text.split_whitespace() {
            if !line.is_empty() && line.len() + 1 + word.len() > max_chars {
                self.push_text(x, y, scale, &line, color);
                y += 10.5 * scale;
                line.clear();
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            self.push_text(x, y, scale, &line, color);
        }
    }

    pub fn build_hud(width: u32, height: u32, hud: &HudSnapshot<'_>) -> Vec<HudVertex> {
        let mut b = Self::new(width, height);
        let w = width.max(1) as f32;
        let h = height.max(1) as f32;

        let dark_bg = [0.05, 0.06, 0.08, 0.86];
        let gold_border = [0.74, 0.60, 0.28, 0.94];
        let cream = [0.95, 0.92, 0.84, 1.0];
        let muted = [0.72, 0.72, 0.75, 1.0];

        // 1. TOP-LEFT: Classic L2 / WoW Character Unit Frame
        b.push_panel(16.0, 16.0, 294.0, 114.0, dark_bg, gold_border);
        let header = format!(
            "{}  LV.{}  {:?}",
            hud.player_name.to_uppercase(),
            hud.level,
            hud.archetype
        );
        b.push_text(28.0, 26.0, 2.0, &header, cream);

        b.push_rect(28.0, 48.0, 270.0, 16.0, [0.18, 0.05, 0.05, 0.95]);
        b.push_rect(
            28.0,
            48.0,
            270.0 * hud.hp_fraction.clamp(0.0, 1.0),
            16.0,
            [0.78, 0.15, 0.15, 1.0],
        );
        b.push_text(34.0, 50.0, 1.6, &format!("HP {:.0}%", hud.hp_fraction * 100.0), cream);

        b.push_rect(28.0, 68.0, 270.0, 14.0, [0.05, 0.09, 0.20, 0.95]);
        b.push_rect(
            28.0,
            68.0,
            270.0 * hud.mp_fraction.clamp(0.0, 1.0),
            14.0,
            [0.18, 0.42, 0.86, 1.0],
        );
        b.push_text(34.0, 69.5, 1.4, &format!("MP {:.0}%", hud.mp_fraction * 100.0), cream);

        let (flag_label, flag_col) = match hud.pvp_state {
            PvpFlagState::Neutral => ("PVP: NEUTRAL".to_string(), [0.85, 0.88, 0.92, 1.0]),
            PvpFlagState::Flagged { remaining_secs } => (
                format!("PVP: FLAGGED {:.0}S", remaining_secs),
                [0.80, 0.36, 1.0, 1.0],
            ),
            PvpFlagState::Chaotic { karma, pk_count } => (
                format!("RED PK: {} ({} KARMA)", pk_count, karma),
                [1.0, 0.22, 0.22, 1.0],
            ),
        };
        b.push_text(28.0, 90.0, 1.6, &flag_label, flag_col);
        b.push_text(
            28.0,
            108.0,
            1.5,
            &format!("GEAR: {:?}  ORE: {}", hud.uniform, hud.ore_mined),
            [0.92, 0.78, 0.44, 1.0],
        );

        // 2. TOP-RIGHT: Zone Status, 24h Day/Night Clock, Live FPS & Graphics Preset
        let rw = 336.0;
        let rx = (w - rw - 16.0).max(324.0);
        b.push_panel(rx, 16.0, rw, 106.0, dark_bg, gold_border);
        let zone_col = if hud.is_safe_zone {
            [0.92, 0.80, 0.40, 1.0]
        } else {
            [0.96, 0.34, 0.28, 1.0]
        };
        b.push_text(rx + 12.0, 26.0, 1.8, hud.zone_name, zone_col);
        let day_tag = if hud.world_hour < 6.0 || hud.world_hour >= 20.0 {
            "NIGHT"
        } else {
            "DAY"
        };
        let cam_tag = match hud.camera_mode {
            CameraViewMode::FirstPerson => "1ST-PERSON",
            CameraViewMode::ThirdPerson { .. } => "3RD-PERSON",
        };
        b.push_text(
            rx + 12.0,
            48.0,
            1.5,
            &format!(
                "TIME {:02}:{:02} {} | {}",
                hud.world_hour as u32,
                ((hud.world_hour.fract()) * 60.0) as u32,
                day_tag,
                cam_tag
            ),
            cream,
        );
        let fps_col = if hud.fps >= 55.0 {
            [0.36, 0.94, 0.46, 1.0]
        } else if hud.fps >= 30.0 {
            [0.98, 0.82, 0.30, 1.0]
        } else {
            [0.98, 0.30, 0.26, 1.0]
        };
        b.push_text(
            rx + 12.0,
            68.0,
            1.55,
            &format!(
                "FPS: {:>3.0} ({:.1}MS) | GFX: {} [O]",
                hud.fps, hud.frame_ms, hud.quality_label
            ),
            fps_col,
        );
        b.push_text(rx + 12.0, 90.0, 1.4, hud.network_status, muted);

        // Toast Banner (Top Center)
        if !hud.toast_message.is_empty() {
            let tw = (hud.toast_message.len() as f32 * 9.5 + 32.0).clamp(240.0, 560.0);
            let tx = (w - tw) * 0.5;
            b.push_panel(tx, 16.0, tw, 30.0, [0.12, 0.10, 0.06, 0.90], gold_border);
            b.push_text(tx + 14.0, 24.0, 1.5, hud.toast_message, [1.0, 0.90, 0.55, 1.0]);
        }

        // 3. UP TO 6 CONFIGURABLE WORLD OF WARCRAFT SKILL BARS!
        // Bars 1..=4 stack cleanly at bottom-center; Bars 5..=6 dock vertically on the right edge!
        let vis_bars = (hud.visible_skill_bars as usize).clamp(1, 6).min(hud.skill_bars.len());
        let bottom_bars = vis_bars.min(4);
        let slot_w = if bottom_bars >= 3 { 48.0 } else { 54.0 };
        let slot_h = if bottom_bars >= 3 { 42.0 } else { 50.0 };
        let gap = 4.0;

        for bar_idx in 0..bottom_bars {
            let bar = &hud.skill_bars[bar_idx];
            let count = bar.len().max(1);
            let total_w = count as f32 * (slot_w + gap) - gap;
            let bar_x = (w - total_w) * 0.5;
            let bar_y = h - 14.0 - (bar_idx as f32 + 1.0) * (slot_h + 8.0);

            b.push_panel(
                bar_x - 6.0,
                bar_y - 4.0,
                total_w + 12.0,
                slot_h + 8.0,
                [0.04, 0.05, 0.07, 0.88],
                gold_border,
            );
            b.push_text(
                bar_x - 24.0,
                bar_y + slot_h * 0.35,
                1.2,
                &format!("B{}", bar_idx + 1),
                gold_border,
            );

            for (i, slot) in bar.iter().enumerate() {
                let sx = bar_x + i as f32 * (slot_w + gap);
                draw_skill_slot(&mut b, sx, bar_y, slot_w, slot_h, slot, cream);
            }
        }

        // Bars 5 & 6: Vertical Right-Side Action Bars (Classic WoW Right Bar 1 & 2!)
        if vis_bars > 4 {
            let side_w = 46.0;
            let side_h = 38.0;
            let side_gap = 4.0;
            for side_idx in 4..vis_bars {
                let bar = &hud.skill_bars[side_idx];
                let col_offset = (side_idx - 4) as f32;
                let col_x = w - 16.0 - (col_offset + 1.0) * (side_w + 10.0);
                let col_h = bar.len() as f32 * (side_h + side_gap) - side_gap;
                let start_y = ((h - col_h) * 0.5 + 36.0).max(134.0);

                b.push_panel(
                    col_x - 4.0,
                    start_y - 4.0,
                    side_w + 8.0,
                    col_h + 8.0,
                    [0.04, 0.05, 0.07, 0.88],
                    gold_border,
                );
                for (i, slot) in bar.iter().enumerate() {
                    let sy = start_y + i as f32 * (side_h + side_gap);
                    if sy + side_h > h - 10.0 {
                        break;
                    }
                    draw_skill_slot(&mut b, col_x, sy, side_w, side_h, slot, cream);
                }
            }
        }

        // 4. INTERACTIVE MODAL PANELS
        match hud.active_panel {
            ActiveHudPanel::LoreBookReader => {
                let pw = 860.0_f32.min(w - 48.0);
                let ph = 420.0_f32.min(h - 150.0);
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5 - 16.0;
                let cover = [0.28, 0.17, 0.09, 0.98];
                let parchment = [0.90, 0.84, 0.70, 0.97];
                let spine_shadow = [0.64, 0.56, 0.42, 0.95];
                let ink = [0.14, 0.10, 0.07, 1.0];
                let accent = [0.46, 0.22, 0.10, 1.0];

                b.push_panel(px, py, pw, ph, parchment, cover);
                let mid_x = px + pw * 0.5;
                b.push_rect(mid_x - 5.0, py, 10.0, ph, spine_shadow);
                b.push_rect(mid_x - 1.0, py, 2.0, ph, cover);

                if let Some((idx, total_books, spread_start, book)) = hud.current_book {
                    let total_pages = book.pages.len().max(1);
                    let left_idx = spread_start.min(total_pages.saturating_sub(1));
                    let right_idx = left_idx + 1;

                    b.push_text(
                        px + 18.0,
                        py + 14.0,
                        1.4,
                        &format!(
                            "BOOK {}/{}   [ / ] SWITCH BOOK   , / . TURN PAGE   ESC CLOSE",
                            idx + 1,
                            total_books
                        ),
                        accent,
                    );
                    b.push_rect(px + 16.0, py + 30.0, pw * 0.5 - 30.0, 2.0, accent);
                    b.push_rect(mid_x + 14.0, py + 30.0, pw * 0.5 - 30.0, 2.0, accent);

                    let col_w_chars = ((pw * 0.5 - 36.0) / (6.0 * 1.45)).max(24.0) as usize;
                    let mut left_y = py + 42.0;
                    if left_idx == 0 {
                        b.push_wrapped_text(px + 18.0, left_y, col_w_chars.saturating_sub(4), 1.6, &book.title, ink);
                        left_y += 38.0;
                        b.push_text(px + 18.0, left_y, 1.25, &format!("BY {}", book.author), accent);
                        left_y += 16.0;
                        b.push_text(
                            px + 18.0,
                            left_y,
                            1.2,
                            &format!("{} YRS AGO | {}", book.era_years_ago, book.region_tag),
                            accent,
                        );
                        left_y += 22.0;
                    }
                    if let Some(p_text) = book.pages.get(left_idx) {
                        b.push_wrapped_text(px + 18.0, left_y, col_w_chars, 1.45, p_text, ink);
                    }
                    b.push_text(
                        px + 18.0,
                        py + ph - 24.0,
                        1.3,
                        &format!("PAGE {} OF {}", left_idx + 1, total_pages),
                        accent,
                    );

                    if let Some(p_text) = book.pages.get(right_idx) {
                        b.push_wrapped_text(mid_x + 16.0, py + 44.0, col_w_chars, 1.45, p_text, ink);
                        b.push_text(
                            mid_x + 16.0,
                            py + ph - 24.0,
                            1.3,
                            &format!("PAGE {} OF {}", right_idx + 1, total_pages),
                            accent,
                        );
                    }
                    if right_idx + 1 >= total_pages {
                        if let Some(clue) = &book.quest_clue_tag {
                            b.push_text(
                                mid_x + 16.0,
                                py + ph - 44.0,
                                1.3,
                                &format!("CLUE: {}", clue),
                                [0.12, 0.34, 0.20, 1.0],
                            );
                        }
                    }
                }
            }
            ActiveHudPanel::CharacterStats => {
                let pw = 510.0_f32.min(w - 60.0);
                let ph = 330.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5 - 16.0;
                b.push_panel(px, py, pw, ph, [0.06, 0.07, 0.10, 0.95], gold_border);
                b.push_text(
                    px + 20.0,
                    py + 18.0,
                    2.0,
                    &format!("6-STAT SHEET  |  UNSPENT: {}", hud.stats.unspent_points),
                    [0.98, 0.85, 0.45, 1.0],
                );
                b.push_text(
                    px + 20.0,
                    py + 42.0,
                    1.35,
                    "PERMANENT ALLOCATION (3-DAY PILGRIMAGE QUEST REQUIRED TO RESET)",
                    [0.95, 0.48, 0.36, 1.0],
                );
                let derived = hud.stats.derive(hud.level);
                let rows = [
                    format!("[F1] STRENGTH     : {:>3}   (P.ATK {:.0} | WEIGHT {:.0})", hud.stats.strength, derived.physical_attack, derived.carry_weight),
                    format!("[F2] DEXTERITY    : {:>3}   (ATK SPD {:.2} | CRIT {:.0}%)", hud.stats.dexterity, derived.attack_speed, derived.crit_chance * 100.0),
                    format!("[F3] CONSTITUTION : {:>3}   (MAX HP {:.0})", hud.stats.constitution, derived.max_hp),
                    format!("[F4] INTELLIGENCE : {:>3}   (SPELL PWR {:.0})", hud.stats.intelligence, derived.spell_power),
                    format!("[F5] WISDOM       : {:>3}   (MAX MP {:.0})", hud.stats.wisdom, derived.max_mp),
                    format!("[F6] FOCUS        : {:>3}   (CAST SPD {:.2})", hud.stats.focus, derived.cast_speed),
                ];
                for (i, line) in rows.iter().enumerate() {
                    b.push_text(px + 22.0, py + 76.0 + i as f32 * 34.0, 1.65, line, cream);
                }
                b.push_text(
                    px + 20.0,
                    py + ph - 28.0,
                    1.4,
                    "PRESS F1-F6 TO LOCK IN 1 PERMANENT STAT POINT  |  ESC CLOSE",
                    muted,
                );
            }
            ActiveHudPanel::Keybinds => {
                let pw = 560.0_f32.min(w - 60.0);
                let ph = 420.0_f32.min(h - 140.0);
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5 - 16.0;
                b.push_panel(px, py, pw, ph, [0.06, 0.07, 0.10, 0.96], gold_border);
                b.push_text(
                    px + 20.0,
                    py + 16.0,
                    1.9,
                    "KEYBINDINGS & HOTKEYS (SAVED TO KEYBINDS.JSON)",
                    [0.98, 0.85, 0.45, 1.0],
                );
                b.push_text(
                    px + 20.0,
                    py + 38.0,
                    1.35,
                    "UP/DOWN SELECT  |  ENTER REBIND  |  BACKSPACE RESET DEFAULTS  |  ESC CLOSE",
                    muted,
                );

                let start_y = py + 62.0;
                let row_h = 23.0;
                for (idx, row) in hud.keybind_rows.iter().enumerate() {
                    let ry = start_y + idx as f32 * row_h;
                    if ry + row_h > py + ph - 28.0 {
                        break;
                    }
                    let is_sel = idx == hud.selected_keybind_row;
                    if is_sel {
                        let sel_bg = if hud.awaiting_rebind {
                            [0.42, 0.18, 0.08, 0.95]
                        } else {
                            [0.18, 0.24, 0.34, 0.90]
                        };
                        b.push_rect(px + 14.0, ry - 2.0, pw - 28.0, row_h - 1.0, sel_bg);
                    }
                    b.push_text(px + 24.0, ry + 4.0, 1.5, &row.action_label, cream);
                    let key_txt = if is_sel && hud.awaiting_rebind {
                        "PRESS ANY KEY...".to_string()
                    } else {
                        format!("[{}]", row.key_label)
                    };
                    let key_col = if is_sel && hud.awaiting_rebind {
                        [1.0, 0.78, 0.26, 1.0]
                    } else {
                        [0.86, 0.92, 1.0, 1.0]
                    };
                    b.push_text(px + pw - 190.0, ry + 4.0, 1.5, &key_txt, key_col);
                }
            }
            ActiveHudPanel::Options => {
                let pw = 580.0_f32.min(w - 60.0);
                let ph = 310.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5 - 24.0;
                b.push_panel(px, py, pw, ph, [0.06, 0.07, 0.10, 0.96], gold_border);
                b.push_text(
                    px + 20.0,
                    py + 18.0,
                    2.0,
                    "GRAPHICS & UI OPTIONS (SAVED TO SETTINGS.JSON)",
                    [0.98, 0.85, 0.45, 1.0],
                );
                b.push_text(
                    px + 20.0,
                    py + 42.0,
                    1.35,
                    "UP/DOWN SELECT  |  LEFT/RIGHT ADJUST LIVE  |  ESC CLOSE",
                    muted,
                );

                let rows = [
                    (
                        "GRAPHICS QUALITY",
                        format!("< {} >", hud.quality_label),
                        "LOW: NO SHADOWS/CLOUDS (MAX FPS) | MED: 1-TAP | HIGH: 3X3 PCF | ULTRA: 5X5 PCF",
                    ),
                    (
                        "VSYNC (FRAME CAP)",
                        if hud.vsync_on {
                            "< ON (60HZ SMOOTH) >".into()
                        } else {
                            "< OFF (UNLOCKED MAX FPS) >".into()
                        },
                        "TURN VSYNC OFF TO WATCH RAW FPS CLIMB AS YOU LOWER GRAPHICS QUALITY",
                    ),
                    (
                        "ON-SCREEN SKILL BARS",
                        format!("< {} / 6 BARS >", hud.visible_skill_bars),
                        "BARS 1-4 STACK AT BOTTOM | BARS 5-6 DOCK ON RIGHT EDGE (UP TO 72 SLOTS)",
                    ),
                ];

                for (idx, (label, val, desc)) in rows.iter().enumerate() {
                    let ry = py + 76.0 + idx as f32 * 70.0;
                    if idx == hud.selected_option_row {
                        b.push_rect(px + 14.0, ry - 6.0, pw - 28.0, 56.0, [0.16, 0.22, 0.34, 0.92]);
                    }
                    b.push_text(px + 24.0, ry, 1.7, label, cream);
                    b.push_text(px + pw - 260.0, ry, 1.7, val, [1.0, 0.88, 0.36, 1.0]);
                    b.push_text(px + 24.0, ry + 26.0, 1.2, desc, muted);
                }
            }
            ActiveHudPanel::None => {}
        }

        b.vertices
    }
}

fn draw_skill_slot(
    b: &mut HudBuilder,
    sx: f32,
    sy: f32,
    slot_w: f32,
    slot_h: f32,
    slot: &SkillBarSlot,
    cream: [f32; 4],
) {
    let border = if slot.is_active {
        [1.0, 0.88, 0.35, 1.0]
    } else {
        [0.44, 0.38, 0.24, 0.95]
    };
    let bg = [
        slot.accent_rgb[0] * 0.30 + 0.05,
        slot.accent_rgb[1] * 0.30 + 0.05,
        slot.accent_rgb[2] * 0.30 + 0.06,
        0.95,
    ];
    b.push_panel(sx, sy, slot_w, slot_h, bg, border);
    b.push_rect(
        sx + 5.0,
        sy + 14.0,
        slot_w - 10.0,
        (slot_h - 28.0).max(8.0),
        [slot.accent_rgb[0], slot.accent_rgb[1], slot.accent_rgb[2], 0.85],
    );
    if slot.cooldown_frac > 0.01 {
        let cd_h = slot_h * slot.cooldown_frac.clamp(0.0, 1.0);
        b.push_rect(sx, sy + (slot_h - cd_h), slot_w, cd_h, [0.02, 0.02, 0.04, 0.72]);
    }
    b.push_text(sx + 3.0, sy + 3.0, 1.1, &slot.key_label, [1.0, 0.92, 0.56, 1.0]);
    b.push_text(sx + 3.0, sy + slot_h - 12.0, 1.05, &slot.short_name, cream);
}

fn glyph_5x7(c: char) -> [u8; 7] {
    match c {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '%' => [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '"' => [0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        _ => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    }
}
