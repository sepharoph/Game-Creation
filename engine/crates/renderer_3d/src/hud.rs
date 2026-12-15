//! Hardware-Accelerated 2D In-Game HUD Overlay (Classic L2/WoW Unit Frames,
//! Skyrim-Style Collectible Lore Book Reader & Permanent 6-Stat Character Panel).
//!
//! Zero external font/UI dependencies — 100% cross-platform Windows DX12 / Linux Vulkan / macOS Metal.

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
}

/// Complete HUD frame state passed from `client_app` each frame.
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
            vertices: Vec::with_capacity(4096),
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

        let dark_bg = [0.06, 0.07, 0.09, 0.84];
        let gold_border = [0.72, 0.58, 0.28, 0.92];
        let cream = [0.95, 0.92, 0.84, 1.0];
        let muted = [0.72, 0.72, 0.74, 1.0];

        // 1. TOP-LEFT: Classic L2 / WoW Character Unit Frame
        b.push_panel(16.0, 16.0, 290.0, 114.0, dark_bg, gold_border);
        let header = format!(
            "{}  LV.{}  {:?}",
            hud.player_name.to_uppercase(),
            hud.level,
            hud.archetype
        );
        b.push_text(28.0, 26.0, 2.0, &header, cream);

        // HP Bar (Crimson)
        b.push_rect(28.0, 48.0, 266.0, 16.0, [0.18, 0.06, 0.06, 0.95]);
        b.push_rect(
            28.0,
            48.0,
            266.0 * hud.hp_fraction.clamp(0.0, 1.0),
            16.0,
            [0.78, 0.16, 0.16, 1.0],
        );
        b.push_text(34.0, 50.0, 1.6, &format!("HP {:.0}%", hud.hp_fraction * 100.0), cream);

        // MP Bar (Sapphire)
        b.push_rect(28.0, 68.0, 266.0, 14.0, [0.06, 0.09, 0.20, 0.95]);
        b.push_rect(
            28.0,
            68.0,
            266.0 * hud.mp_fraction.clamp(0.0, 1.0),
            14.0,
            [0.18, 0.42, 0.86, 1.0],
        );
        b.push_text(34.0, 69.5, 1.4, &format!("MP {:.0}%", hud.mp_fraction * 100.0), cream);

        // PvP Flag Badge + Uniform Status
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
        let gear_txt = format!("GEAR: {:?}  ORE: {}", hud.uniform, hud.ore_mined);
        b.push_text(28.0, 108.0, 1.5, &gear_txt, [0.92, 0.78, 0.44, 1.0]);

        // 2. TOP-RIGHT: Zone Status, 24h Day/Night Clock & Network Banner
        let rw = 310.0;
        let rx = (w - rw - 16.0).max(320.0);
        b.push_panel(rx, 16.0, rw, 84.0, dark_bg, gold_border);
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
        let clock_txt = format!(
            "TIME {:02}:{:02} {}  |  {}",
            hud.world_hour as u32,
            ((hud.world_hour.fract()) * 60.0) as u32,
            day_tag,
            cam_tag
        );
        b.push_text(rx + 12.0, 48.0, 1.6, &clock_txt, cream);
        b.push_text(rx + 12.0, 70.0, 1.5, hud.network_status, muted);

        // Optional Toast Notification Banner (top center)
        if !hud.toast_message.is_empty() {
            let tw = (hud.toast_message.len() as f32 * 10.2 + 32.0).clamp(240.0, 560.0);
            let tx = (w - tw) * 0.5;
            b.push_panel(tx, 16.0, tw, 30.0, [0.12, 0.10, 0.06, 0.90], gold_border);
            b.push_text(tx + 14.0, 24.0, 1.6, hud.toast_message, [1.0, 0.90, 0.55, 1.0]);
        }

        // 3. BOTTOM-CENTER: Classic MMO Action Hotbar
        let bar_w = 720.0_f32.min(w - 32.0);
        let bar_x = (w - bar_w) * 0.5;
        let bar_y = h - 54.0;
        b.push_panel(bar_x, bar_y, bar_w, 38.0, dark_bg, gold_border);
        let skill_lbl = match hud.archetype {
            BaseArchetype::Fighter => "[1] STRIKE",
            BaseArchetype::Mage => "[1] BOLT",
        };
        let bar_text = format!(
            "{}  [M] MINER  [E] MINE  [B] BOOKS  [C] STATS  [V] CAM  [T] +2H  [G] SAFE",
            skill_lbl
        );
        b.push_text(bar_x + 14.0, bar_y + 13.0, 1.6, &bar_text, cream);

        // 4. INTERACTIVE MODAL PANELS (Lore Book Reader OR Permanent 6-Stat Sheet)
        match hud.active_panel {
            ActiveHudPanel::LoreBookReader => {
                // Skyrim-style Two-Page Open-Book Parchment Spread
                let pw = 860.0_f32.min(w - 48.0);
                let ph = 420.0_f32.min(h - 130.0);
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                let cover = [0.28, 0.17, 0.09, 0.98];
                let parchment = [0.90, 0.84, 0.70, 0.97];
                let spine_shadow = [0.64, 0.56, 0.42, 0.95];
                let ink = [0.14, 0.10, 0.07, 1.0];
                let accent = [0.46, 0.22, 0.10, 1.0];

                // Leather book cover & parchment spread
                b.push_panel(px, py, pw, ph, parchment, cover);
                let mid_x = px + pw * 0.5;
                b.push_rect(mid_x - 5.0, py, 10.0, ph, spine_shadow);
                b.push_rect(mid_x - 1.0, py, 2.0, ph, cover);

                if let Some((idx, total_books, spread_start, book)) = hud.current_book {
                    let total_pages = book.pages.len().max(1);
                    let left_idx = spread_start.min(total_pages.saturating_sub(1));
                    let right_idx = left_idx + 1;

                    // Header bar across top of spread
                    b.push_text(
                        px + 18.0,
                        py + 14.0,
                        1.4,
                        &format!(
                            "BOOK {}/{}   [ / ] SWITCH BOOK   , / . TURN PAGE   [B] CLOSE",
                            idx + 1,
                            total_books
                        ),
                        accent,
                    );
                    b.push_rect(px + 16.0, py + 30.0, pw * 0.5 - 30.0, 2.0, accent);
                    b.push_rect(mid_x + 14.0, py + 30.0, pw * 0.5 - 30.0, 2.0, accent);

                    // LEFT PAGE
                    let col_w_chars = ((pw * 0.5 - 36.0) / (6.0 * 1.45)).max(24.0) as usize;
                    let mut left_y = py + 42.0;
                    if left_idx == 0 {
                        b.push_wrapped_text(px + 18.0, left_y, col_w_chars.saturating_sub(4), 1.6, &book.title, ink);
                        left_y += 38.0;
                        b.push_text(
                            px + 18.0,
                            left_y,
                            1.25,
                            &format!("BY {}", book.author),
                            accent,
                        );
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

                    // RIGHT PAGE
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
                } else {
                    b.push_text(px + 24.0, py + 40.0, 2.0, "NO LORE BOOKS LOADED YET.", ink);
                }
            }
            ActiveHudPanel::CharacterStats => {
                let pw = 500.0_f32.min(w - 60.0);
                let ph = 330.0;
                let px = (w - pw) * 0.5;
                let py = (h - ph) * 0.5;
                b.push_panel(px, py, pw, ph, [0.07, 0.08, 0.11, 0.94], gold_border);
                b.push_text(
                    px + 20.0,
                    py + 18.0,
                    2.0,
                    &format!("6-STAT SHEET  |  UNSPENT POINTS: {}", hud.stats.unspent_points),
                    [0.98, 0.85, 0.45, 1.0],
                );
                b.push_text(
                    px + 20.0,
                    py + 42.0,
                    1.4,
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
                    b.push_text(px + 22.0, py + 76.0 + i as f32 * 34.0, 1.7, line, cream);
                }
                b.push_text(
                    px + 20.0,
                    py + ph - 30.0,
                    1.5,
                    "PRESS F1-F6 TO LOCK IN 1 PERMANENT STAT POINT  |  [C] CLOSE",
                    muted,
                );
            }
            ActiveHudPanel::None => {}
        }

        b.vertices
    }
}

/// Crisp embedded 5x7 bitmap font for uppercase ASCII, digits & punctuation.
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
