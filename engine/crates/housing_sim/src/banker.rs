//! Hard-capped Safe-Zone Town Banker storage.
//!
//! Town banks offer strict safe-zone security, but are intentionally hard-capped at
//! 10,000 gold and 40 item slots so wealthy players and guilds must invest in physical
//! estates, guild halls, and castles with expanding physical safes.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Hard maximum gold allowed in a Safe-Zone Town Banker account.
pub const BANKER_GOLD_CAP: u64 = 10_000;

/// Hard maximum item slots allowed in a Safe-Zone Town Banker account.
pub const BANKER_ITEM_SLOT_CAP: usize = 40;

/// An item stored inside a town bank account or physical estate safe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredItem {
    pub item_id: String,
    pub name: String,
    pub quantity: u32,
}

impl StoredItem {
    pub fn new(item_id: impl Into<String>, name: impl Into<String>, quantity: u32) -> Self {
        Self {
            item_id: item_id.into(),
            name: name.into(),
            quantity,
        }
    }
}

/// Errors produced by Safe-Zone Town Banker operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BankerError {
    #[error("gold deposit of {attempted_add} exceeds town banker cap of {cap} (current: {current})")]
    GoldCapExceeded {
        current: u64,
        attempted_add: u64,
        cap: u64,
    },
    #[error("town banker item slots full ({current}/{cap})")]
    ItemSlotCapExceeded { current: usize, cap: usize },
    #[error("insufficient banked gold (available: {available}, requested: {requested})")]
    InsufficientGold { available: u64, requested: u64 },
    #[error("item '{0}' not found in town bank account")]
    ItemNotFound(String),
}

/// Player's hard-capped Safe-Zone Town Banker account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TownBankAccount {
    pub owner_id: String,
    pub gold: u64,
    pub items: Vec<StoredItem>,
}

impl TownBankAccount {
    pub fn new(owner_id: impl Into<String>) -> Self {
        Self {
            owner_id: owner_id.into(),
            gold: 0,
            items: Vec::new(),
        }
    }

    /// Remaining gold that can be deposited before hitting `BANKER_GOLD_CAP`.
    pub fn remaining_gold_capacity(&self) -> u64 {
        BANKER_GOLD_CAP.saturating_sub(self.gold)
    }

    /// Remaining item slots before hitting `BANKER_ITEM_SLOT_CAP`.
    pub fn remaining_item_slots(&self) -> usize {
        BANKER_ITEM_SLOT_CAP.saturating_sub(self.items.len())
    }

    /// Deposit gold into the safe-zone banker, enforcing the strict 10,000g cap.
    pub fn deposit_gold(&mut self, amount: u64) -> Result<u64, BankerError> {
        let new_total = match self.gold.checked_add(amount) {
            Some(total) if total <= BANKER_GOLD_CAP => total,
            _ => {
                return Err(BankerError::GoldCapExceeded {
                    current: self.gold,
                    attempted_add: amount,
                    cap: BANKER_GOLD_CAP,
                });
            }
        };
        self.gold = new_total;
        Ok(self.gold)
    }

    /// Withdraw gold from the safe-zone banker.
    pub fn withdraw_gold(&mut self, amount: u64) -> Result<u64, BankerError> {
        if amount > self.gold {
            return Err(BankerError::InsufficientGold {
                available: self.gold,
                requested: amount,
            });
        }
        self.gold -= amount;
        Ok(self.gold)
    }

    /// Deposit an item into the safe-zone banker, enforcing the strict 40-slot cap.
    pub fn deposit_item(&mut self, item: StoredItem) -> Result<usize, BankerError> {
        if self.items.len() >= BANKER_ITEM_SLOT_CAP {
            return Err(BankerError::ItemSlotCapExceeded {
                current: self.items.len(),
                cap: BANKER_ITEM_SLOT_CAP,
            });
        }
        self.items.push(item);
        Ok(self.items.len())
    }

    /// Withdraw an item by `item_id` from the safe-zone banker.
    pub fn withdraw_item(&mut self, item_id: &str) -> Result<StoredItem, BankerError> {
        let idx = self
            .items
            .iter()
            .position(|item| item.item_id == item_id)
            .ok_or_else(|| BankerError::ItemNotFound(item_id.to_string()))?;
        Ok(self.items.remove(idx))
    }
}
