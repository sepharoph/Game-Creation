//! Full Custom Hotkey / Keybind Remapping Manager (Persisted to `keybinds.json`).
//! Allows players to rebind movement, jumping, camera view, every skill bar slot, and all UI panels!

use renderer_3d::KeybindRowHud;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use winit::keyboard::KeyCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GameAction {
    MoveForward,
    MoveBackward,
    MoveLeft,
    MoveRight,
    Jump,
    Skill1,
    Skill2,
    Skill3,
    Skill4,
    MinerOutfit,
    MineOre,
    LoreBooks,
    CharacterStats,
    ToggleCamera,
    AdvanceTime,
    DepositSafe,
    KeybindsMenu,
    OptionsMenu,
}

impl GameAction {
    pub const ALL: &'static [GameAction] = &[
        GameAction::MoveForward,
        GameAction::MoveBackward,
        GameAction::MoveLeft,
        GameAction::MoveRight,
        GameAction::Jump,
        GameAction::Skill1,
        GameAction::Skill2,
        GameAction::Skill3,
        GameAction::Skill4,
        GameAction::MinerOutfit,
        GameAction::MineOre,
        GameAction::LoreBooks,
        GameAction::CharacterStats,
        GameAction::ToggleCamera,
        GameAction::AdvanceTime,
        GameAction::DepositSafe,
        GameAction::KeybindsMenu,
        GameAction::OptionsMenu,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            GameAction::MoveForward => "MOVE FORWARD",
            GameAction::MoveBackward => "MOVE BACKWARD",
            GameAction::MoveLeft => "STRAFE LEFT",
            GameAction::MoveRight => "STRAFE RIGHT",
            GameAction::Jump => "JUMP",
            GameAction::Skill1 => "SKILL BAR 1 (STRIKE/BOLT)",
            GameAction::Skill2 => "SKILL BAR 2 (SPRINT SURGE)",
            GameAction::Skill3 => "SKILL BAR 3 (BATTLE CRY)",
            GameAction::Skill4 => "SKILL BAR 4 (BANDAGE MEND)",
            GameAction::MinerOutfit => "EQUIP MINER'S OUTFIT",
            GameAction::MineOre => "MINE ORE VEIN",
            GameAction::LoreBooks => "OPEN LORE BOOK LIBRARY",
            GameAction::CharacterStats => "OPEN 6-STAT SHEET",
            GameAction::ToggleCamera => "TOGGLE 1ST / 3RD PERSON",
            GameAction::AdvanceTime => "ADVANCE WORLD CLOCK (+2H)",
            GameAction::DepositSafe => "DEPOSIT 250K TO SAFE",
            GameAction::KeybindsMenu => "OPEN KEYBINDS MENU",
            GameAction::OptionsMenu => "GRAPHICS & UI OPTIONS",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeybindManager {
    pub bindings: HashMap<GameAction, String>,
}

impl Default for KeybindManager {
    fn default() -> Self {
        let mut m = HashMap::new();
        m.insert(GameAction::MoveForward, "W".into());
        m.insert(GameAction::MoveBackward, "S".into());
        m.insert(GameAction::MoveLeft, "A".into());
        m.insert(GameAction::MoveRight, "D".into());
        m.insert(GameAction::Jump, "SPACE".into());
        m.insert(GameAction::Skill1, "1".into());
        m.insert(GameAction::Skill2, "2".into());
        m.insert(GameAction::Skill3, "3".into());
        m.insert(GameAction::Skill4, "4".into());
        m.insert(GameAction::MinerOutfit, "M".into());
        m.insert(GameAction::MineOre, "E".into());
        m.insert(GameAction::LoreBooks, "B".into());
        m.insert(GameAction::CharacterStats, "C".into());
        m.insert(GameAction::ToggleCamera, "V".into());
        m.insert(GameAction::AdvanceTime, "T".into());
        m.insert(GameAction::DepositSafe, "G".into());
        m.insert(GameAction::KeybindsMenu, "K".into());
        m.insert(GameAction::OptionsMenu, "O".into());
        Self { bindings: m }
    }
}

impl KeybindManager {
    fn config_path() -> PathBuf {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("keybinds.json")
    }

    pub fn load_or_default() -> Self {
        let p = Self::config_path();
        if let Ok(raw) = std::fs::read_to_string(&p) {
            if let Ok(mut parsed) = serde_json::from_str::<KeybindManager>(&raw) {
                let defs = Self::default();
                for &act in GameAction::ALL {
                    parsed
                        .bindings
                        .entry(act)
                        .or_insert_with(|| defs.bindings[&act].clone());
                }
                return parsed;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::config_path(), json);
        }
    }

    pub fn reset_defaults(&mut self) {
        *self = Self::default();
        self.save();
    }

    pub fn key_name(&self, action: GameAction) -> String {
        self.bindings
            .get(&action)
            .cloned()
            .unwrap_or_else(|| "UNBOUND".into())
    }

    pub fn rebind(&mut self, action: GameAction, code: KeyCode) -> Option<String> {
        let name = keycode_to_name(code)?;
        self.bindings.insert(action, name.clone());
        self.save();
        Some(name)
    }

    pub fn matches(&self, action: GameAction, code: KeyCode) -> bool {
        let Some(bound) = self.bindings.get(&action) else {
            return false;
        };
        keycode_to_name(code).as_deref() == Some(bound.as_str())
    }

    pub fn is_held(&self, action: GameAction, held: &std::collections::HashSet<KeyCode>) -> bool {
        held.iter().any(|&c| self.matches(action, c))
    }

    pub fn to_hud_rows(&self) -> Vec<KeybindRowHud> {
        GameAction::ALL
            .iter()
            .map(|&act| KeybindRowHud {
                action_label: act.display_name().to_string(),
                key_label: self.key_name(act),
            })
            .collect()
    }
}

pub fn keycode_to_name(code: KeyCode) -> Option<String> {
    let s = match code {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::Space => "SPACE",
        KeyCode::Tab => "TAB",
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "SHIFT",
        KeyCode::ControlLeft | KeyCode::ControlRight => "CTRL",
        KeyCode::AltLeft | KeyCode::AltRight => "ALT",
        KeyCode::Minus => "-",
        KeyCode::Equal => "=",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        _ => return None,
    };
    Some(s.to_string())
}
