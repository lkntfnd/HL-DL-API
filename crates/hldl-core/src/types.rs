//! Wire-level domain types. Field names serialize in snake_case.

use std::{fmt, str::FromStr, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::Millis;

/// Interned coin symbol, e.g. `BTC` or `xyz:TSLA`.
pub type Coin = Arc<str>;

/// 20-byte EVM address. Parses `0x` + 40 hex chars (any case); displays and
/// serializes as lowercase `0x…`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Address(pub [u8; 20]);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid address: expected 0x followed by 40 hex characters")]
pub struct AddressError;

impl FromStr for Address {
    type Err = AddressError;
    fn from_str(_s: &str) -> Result<Self, Self::Err> {
        todo!()
    }
}
impl fmt::Display for Address {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        todo!()
    }
}
impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
// Serialize as the Display string; Deserialize via FromStr.
impl Serialize for Address {
    fn serialize<S: serde::Serializer>(&self, _s: S) -> Result<S::Ok, S::Error> {
        todo!()
    }
}
impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: serde::Deserializer<'de>>(_d: D) -> Result<Self, D::Error> {
        todo!()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Exchange {
    Hyperliquid,
    Binance,
    Bybit,
    Okx,
}

/// Direction of a position (also: side of the position that was liquidated).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Long,
    Short,
}

/// Aggressor side of a trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TradeSide {
    Buy,
    Sell,
}

/// A public Hyperliquid trade.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub coin: Coin,
    pub side: TradeSide,
    pub px: f64,
    pub sz: f64,
    /// `px * sz` in USD.
    pub notional: f64,
    pub time: Millis,
    pub tid: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<Arc<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub buyer: Option<Address>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seller: Option<Address>,
}

/// A forced liquidation on any venue. `side` is the side of the position
/// that was closed (a long liquidation is a forced sell).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Liquidation {
    pub exchange: Exchange,
    pub coin: Coin,
    pub side: Side,
    pub px: f64,
    pub sz: f64,
    pub notional: f64,
    pub time: Millis,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<Address>,
}

/// One open perp position of a tracked wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub address: Address,
    pub coin: Coin,
    pub side: Side,
    /// Absolute size in coin units.
    pub size: f64,
    pub entry_px: f64,
    /// Latest mid at the time of the snapshot, if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark_px: Option<f64>,
    /// Position value in USD.
    pub notional: f64,
    pub unrealized_pnl: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leverage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liquidation_px: Option<f64>,
    pub updated: Millis,
}

impl Position {
    /// Distance from `mark_px` to `liquidation_px` as a positive percentage
    /// of `mark_px`. `None` if either price is unknown or non-positive.
    #[must_use]
    pub fn distance_to_liq_pct(&self) -> Option<f64> {
        todo!()
    }
}

/// Full snapshot of one wallet's perp account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountSnapshot {
    pub address: Address,
    pub account_value: f64,
    pub total_notional: f64,
    pub positions: Vec<Position>,
    pub updated: Millis,
}

/// Per-asset market context (from Hyperliquid `metaAndAssetCtxs`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssetCtx {
    pub coin: Coin,
    /// Perp dex name; empty string for the main dex.
    pub dex: Arc<str>,
    pub mark_px: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mid_px: Option<f64>,
    pub oracle_px: f64,
    /// Hourly funding rate as a fraction.
    pub funding: f64,
    /// Open interest in coin units.
    pub open_interest: f64,
    pub open_interest_usd: f64,
    pub day_volume_usd: f64,
    pub max_leverage: u32,
    pub updated: Millis,
}

/// A large Polymarket fill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyTrade {
    pub wallet: Arc<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<Arc<str>>,
    pub market: Arc<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<Arc<str>>,
    pub outcome: Arc<str>,
    pub side: TradeSide,
    pub price: f64,
    pub size: f64,
    pub usd: f64,
    pub time: Millis,
    pub tx: Arc<str>,
}

/// A Polymarket leaderboard entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyTrader {
    pub wallet: Arc<str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<Arc<str>>,
    pub pnl: f64,
    pub volume: f64,
    pub rank: u32,
}

/// Look-back window accepted by the API.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Window {
    M5,
    M10,
    M15,
    H1,
    H2,
    H3,
    H4,
    H12,
    H24,
    D2,
    D7,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("unsupported window")]
pub struct WindowError;

impl Window {
    /// Windows offered on liquidation endpoints.
    pub const LIQUIDATIONS: &'static [Window] =
        &[Self::M10, Self::H1, Self::H4, Self::H12, Self::H24, Self::D2, Self::D7];
    /// Windows offered on order-flow imbalance endpoints.
    pub const IMBALANCE: &'static [Window] = &[Self::M5, Self::M15, Self::H1, Self::H4, Self::H24];
    /// Windows offered on rolling liquidation totals.
    pub const TOTALS: &'static [Window] = &[Self::M5, Self::M15, Self::H1, Self::H2, Self::H3, Self::H4];

    #[must_use]
    pub const fn as_ms(self) -> Millis {
        todo!()
    }
    /// Canonical label, e.g. `"10m"`, `"24h"`, `"7d"`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        todo!()
    }
}

/// Parses the labels returned by [`Window::label`].
impl FromStr for Window {
    type Err = WindowError;
    fn from_str(_s: &str) -> Result<Self, Self::Err> {
        todo!()
    }
}

impl Serialize for Window {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}
