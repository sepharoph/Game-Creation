//! Patron-Paid City Trade Taxes & Weekly Guild Hall Town Protection Tax.
//!
//! Every sale in a castle's adjacent city — across NPC shops, player crafter stalls,
//! and the city's Auctioneer NPC — adds a patron-paid surcharge based on that
//! castle's `tax_rate_percent` (0..=15%). The seller keeps 100% of `sale_price`,
//! the patron pays `sale_price + tax_gold`, and the castle treasury receives `tax_gold`.
//! In-town purchasable Guild Halls also owe weekly town protection tax to the
//! castle-owning guild, whereas monthly Conquerable Guild Halls are tax-exempt.

use crate::castle::{CastleState, MAX_CASTLE_TAX_RATE_PERCENT};
use crate::SiegeError;
use serde::{Deserialize, Serialize};

/// Economic venue inside a castle's adjacent city subject to patron-paid taxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TradeVenue {
    /// Town NPC vendor/merchant located inside the castle's city.
    NpcShop,
    /// Player crafter shop or stall operating inside the castle's city.
    PlayerCrafterShop,
    /// Auction House trade billed by the city where the Auctioneer NPC is located.
    AuctionHouse,
}

/// Exact patron-paid tax breakdown for a single transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatronTaxBreakdown {
    pub sale_price: u64,
    pub tax_rate_percent: u8,
    pub tax_gold: u64,
    /// Total charged to the buyer/patron: `sale_price + tax_gold`.
    pub total_patron_paid: u64,
    /// Net received by the merchant/crafter/seller: always `sale_price`.
    pub seller_receives: u64,
    /// Tax deposited into the governing castle's treasury: `tax_gold`.
    pub castle_treasury_receives: u64,
}

/// Compute exact patron-paid tax for `sale_price` at `tax_rate_percent` (clamped `0..=15`%).
///
/// Uses `u128` intermediate math with half-up integer rounding so sellers always keep
/// 100% of `sale_price` and buyers pay `sale_price + tax_gold`.
pub fn compute_patron_tax(sale_price: u64, tax_rate_percent: u8) -> PatronTaxBreakdown {
    let clamped_rate = tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);
    let tax_u128 = (sale_price as u128 * clamped_rate as u128 + 50) / 100;
    let tax_gold = u64::try_from(tax_u128).unwrap_or(u64::MAX);
    let total_patron_paid = sale_price.saturating_add(tax_gold);

    PatronTaxBreakdown {
        sale_price,
        tax_rate_percent: clamped_rate,
        tax_gold,
        total_patron_paid,
        seller_receives: sale_price,
        castle_treasury_receives: tax_gold,
    }
}

/// Settled receipt after depositing patron-paid trade tax into the controlling castle's treasury.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CityTradeTaxReceipt {
    pub castle_id: String,
    pub city_name: String,
    pub venue: TradeVenue,
    pub breakdown: PatronTaxBreakdown,
    pub new_treasury_gold: u64,
}

/// Settle a city trade (NPC shop, player crafter shop, or Auctioneer NPC location)
/// and credit the patron-paid tax into `castle.treasury_gold`.
pub fn settle_city_trade_tax(
    castle: &mut CastleState,
    venue: TradeVenue,
    sale_price: u64,
) -> Result<CityTradeTaxReceipt, SiegeError> {
    castle.ensure_active()?;
    let breakdown = compute_patron_tax(sale_price, castle.tax_rate_percent);
    let new_treasury_gold = castle.deposit_tax(breakdown.castle_treasury_receives)?;

    Ok(CityTradeTaxReceipt {
        castle_id: castle.castle_id.clone(),
        city_name: castle.adjacent_city_name.clone(),
        venue,
        breakdown,
        new_treasury_gold,
    })
}

/// Classification determining whether a Guild Hall owes weekly town protection tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GuildHallKind {
    /// Safe-zone purchasable Guild Hall inside a city; owes weekly protection tax.
    InTownPurchasable,
    /// Monthly-conquered stronghold Guild Hall; sovereign and exempt from protection tax.
    ConquerableStronghold,
}

/// Guild Hall tax-assessment record for weekly protection tax collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InTownGuildHall {
    pub hall_id: String,
    pub owner_guild_id: String,
    pub city_name: String,
    pub castle_id: String,
    pub kind: GuildHallKind,
    /// Assessed weekly valuation or guild-hall revenue subject to town protection tax.
    pub weekly_assessed_value: u64,
}

impl InTownGuildHall {
    pub fn new(
        hall_id: impl Into<String>,
        owner_guild_id: impl Into<String>,
        city_name: impl Into<String>,
        castle_id: impl Into<String>,
        kind: GuildHallKind,
        weekly_assessed_value: u64,
    ) -> Self {
        Self {
            hall_id: hall_id.into(),
            owner_guild_id: owner_guild_id.into(),
            city_name: city_name.into(),
            castle_id: castle_id.into(),
            kind,
            weekly_assessed_value,
        }
    }
}

/// Receipt returned when collecting weekly town protection tax from a Guild Hall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectionTaxReceipt {
    pub hall_id: String,
    pub payer_guild_id: String,
    pub recipient_guild_id: Option<String>,
    pub castle_id: String,
    pub tax_rate_percent: u8,
    pub tax_gold: u64,
    pub new_castle_treasury_gold: u64,
}

/// Compute weekly town protection tax owed for `weekly_assessed_value` at `tax_rate_percent`.
/// Returns `0` for `GuildHallKind::ConquerableStronghold`.
pub fn compute_guild_hall_protection_tax(
    weekly_assessed_value: u64,
    tax_rate_percent: u8,
    kind: GuildHallKind,
) -> u64 {
    match kind {
        GuildHallKind::ConquerableStronghold => 0,
        GuildHallKind::InTownPurchasable => {
            let clamped_rate = tax_rate_percent.min(MAX_CASTLE_TAX_RATE_PERCENT);
            let tax_u128 = (weekly_assessed_value as u128 * clamped_rate as u128 + 50) / 100;
            u64::try_from(tax_u128).unwrap_or(u64::MAX)
        }
    }
}

/// Collect weekly town protection tax from an in-town purchasable Guild Hall into
/// the governing `castle`'s treasury on behalf of the castle-owning guild.
pub fn collect_guild_hall_protection_tax(
    hall: &InTownGuildHall,
    castle: &mut CastleState,
) -> Result<ProtectionTaxReceipt, SiegeError> {
    if hall.castle_id != castle.castle_id {
        return Err(SiegeError::GuildHallCastleMismatch {
            hall_id: hall.hall_id.clone(),
            hall_castle_id: hall.castle_id.clone(),
            castle_id: castle.castle_id.clone(),
        });
    }
    castle.ensure_active()?;

    if hall.kind == GuildHallKind::ConquerableStronghold {
        return Ok(ProtectionTaxReceipt {
            hall_id: hall.hall_id.clone(),
            payer_guild_id: hall.owner_guild_id.clone(),
            recipient_guild_id: None,
            castle_id: castle.castle_id.clone(),
            tax_rate_percent: 0,
            tax_gold: 0,
            new_castle_treasury_gold: castle.treasury_gold,
        });
    }

    let owner_guild_id = castle
        .owner_guild_id
        .clone()
        .ok_or_else(|| SiegeError::CastleUnowned {
            castle_id: castle.castle_id.clone(),
        })?;

    let clamped_rate = CastleState::clamp_tax_rate(castle.tax_rate_percent);
    let tax_gold =
        compute_guild_hall_protection_tax(hall.weekly_assessed_value, clamped_rate, hall.kind);
    let new_castle_treasury_gold = castle.deposit_tax(tax_gold)?;

    Ok(ProtectionTaxReceipt {
        hall_id: hall.hall_id.clone(),
        payer_guild_id: hall.owner_guild_id.clone(),
        recipient_guild_id: Some(owner_guild_id),
        castle_id: castle.castle_id.clone(),
        tax_rate_percent: clamped_rate,
        tax_gold,
        new_castle_treasury_gold,
    })
}
