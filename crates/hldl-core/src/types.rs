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
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let digits = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .ok_or(AddressError)?;
        if digits.len() != 40 {
            return Err(AddressError);
        }
        let mut bytes = [0u8; 20];
        hex::decode_to_slice(digits, &mut bytes).map_err(|_| AddressError)?;
        Ok(Self(bytes))
    }
}
impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{}", hex::encode(self.0))
    }
}
impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
// Serialize as the Display string; Deserialize via FromStr.
impl Serialize for Address {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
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
        let mark = self.mark_px.filter(|p| p.is_finite() && *p > 0.0)?;
        let liq = self.liquidation_px.filter(|p| p.is_finite() && *p > 0.0)?;
        Some((mark - liq).abs() / mark * 100.0)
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
    /// Price 24 hours ago (Hyperliquid `prevDayPx`), if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prev_day_px: Option<f64>,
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
    pub const LIQUIDATIONS: &'static [Window] = &[
        Self::M10,
        Self::H1,
        Self::H4,
        Self::H12,
        Self::H24,
        Self::D2,
        Self::D7,
    ];
    /// Windows offered on order-flow imbalance endpoints.
    pub const IMBALANCE: &'static [Window] = &[Self::M5, Self::M15, Self::H1, Self::H4, Self::H24];
    /// Windows offered on rolling liquidation totals.
    pub const TOTALS: &'static [Window] =
        &[Self::M5, Self::M15, Self::H1, Self::H2, Self::H3, Self::H4];

    #[must_use]
    pub const fn as_ms(self) -> Millis {
        const MIN: Millis = 60_000;
        const HOUR: Millis = 60 * MIN;
        match self {
            Self::M5 => 5 * MIN,
            Self::M10 => 10 * MIN,
            Self::M15 => 15 * MIN,
            Self::H1 => HOUR,
            Self::H2 => 2 * HOUR,
            Self::H3 => 3 * HOUR,
            Self::H4 => 4 * HOUR,
            Self::H12 => 12 * HOUR,
            Self::H24 => 24 * HOUR,
            Self::D2 => 48 * HOUR,
            Self::D7 => 168 * HOUR,
        }
    }
    /// Canonical label, e.g. `"10m"`, `"24h"`, `"7d"`.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::M5 => "5m",
            Self::M10 => "10m",
            Self::M15 => "15m",
            Self::H1 => "1h",
            Self::H2 => "2h",
            Self::H3 => "3h",
            Self::H4 => "4h",
            Self::H12 => "12h",
            Self::H24 => "24h",
            Self::D2 => "2d",
            Self::D7 => "7d",
        }
    }
}

/// Parses the labels returned by [`Window::label`].
impl FromStr for Window {
    type Err = WindowError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "5m" => Self::M5,
            "10m" => Self::M10,
            "15m" => Self::M15,
            "1h" => Self::H1,
            "2h" => Self::H2,
            "3h" => Self::H3,
            "4h" => Self::H4,
            "12h" => Self::H12,
            "24h" | "1d" => Self::H24,
            "2d" => Self::D2,
            "7d" => Self::D7,
            _ => return Err(WindowError),
        })
    }
}

impl Serialize for Window {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

impl<'de> Deserialize<'de> for Window {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const ALL: [Window; 11] = [
        Window::M5,
        Window::M10,
        Window::M15,
        Window::H1,
        Window::H2,
        Window::H3,
        Window::H4,
        Window::H12,
        Window::H24,
        Window::D2,
        Window::D7,
    ];

    #[test]
    fn address_parses_any_case_and_displays_lowercase() {
        let a: Address = "0xABCDEFabcdef0123456789ABCDEFabcdef012345"
            .parse()
            .unwrap();
        assert_eq!(a.to_string(), "0xabcdefabcdef0123456789abcdefabcdef012345");
        let b: Address = "0Xabcdefabcdef0123456789abcdefabcdef012345"
            .parse()
            .unwrap();
        assert_eq!(a, b);
        assert_eq!(format!("{a:?}"), a.to_string());
    }

    #[test]
    fn address_rejects_malformed() {
        let ok = "0xabcdefabcdef0123456789abcdefabcdef012345";
        assert!(ok.parse::<Address>().is_ok());
        for bad in [
            "",
            "0x",
            &ok[..ok.len() - 1],
            &format!("{ok}0"),
            &ok[2..],
            &format!("1x{}", &ok[2..]),
            "0xzzcdefabcdef0123456789abcdefabcdef012345",
            "0xabcdefabcdef0123456789abcdefabcdef01234é",
        ] {
            assert_eq!(bad.parse::<Address>(), Err(AddressError), "{bad}");
        }
    }

    #[test]
    fn address_serde_round_trip() {
        let a: Address = "0xabcdefabcdef0123456789abcdefabcdef012345"
            .parse()
            .unwrap();
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, "\"0xabcdefabcdef0123456789abcdefabcdef012345\"");
        assert_eq!(serde_json::from_str::<Address>(&json).unwrap(), a);
        assert!(serde_json::from_str::<Address>("\"0x12\"").is_err());
        assert!(serde_json::from_str::<Address>("42").is_err());
    }

    #[test]
    fn window_label_round_trip() {
        for w in ALL {
            assert_eq!(w.label().parse::<Window>(), Ok(w));
            assert_eq!(
                serde_json::to_string(&w).unwrap(),
                format!("\"{}\"", w.label())
            );
        }
        assert_eq!("1d".parse::<Window>(), Ok(Window::H24));
    }

    #[test]
    fn window_rejects_unknown() {
        for bad in ["", "1m", "5M", "24", "h", "30d", " 5m", "7d "] {
            assert_eq!(bad.parse::<Window>(), Err(WindowError), "{bad:?}");
        }
    }

    #[test]
    fn window_durations() {
        assert_eq!(Window::M5.as_ms(), 300_000);
        assert_eq!(Window::H1.as_ms(), 3_600_000);
        assert_eq!(Window::D2.as_ms(), 2 * Window::H24.as_ms());
        assert_eq!(Window::D7.as_ms(), 604_800_000);
        assert!(ALL.windows(2).all(|p| p[0].as_ms() < p[1].as_ms()));
    }

    fn position(side: Side, mark: Option<f64>, liq: Option<f64>) -> Position {
        Position {
            address: Address([1; 20]),
            coin: Coin::from("BTC"),
            side,
            size: 1.0,
            entry_px: 100.0,
            mark_px: mark,
            notional: 100.0,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: liq,
            updated: 0,
        }
    }

    #[test]
    fn distance_to_liq_long_and_short() {
        let long = position(Side::Long, Some(100.0), Some(90.0));
        assert!((long.distance_to_liq_pct().unwrap() - 10.0).abs() < 1e-9);
        let short = position(Side::Short, Some(100.0), Some(125.0));
        assert!((short.distance_to_liq_pct().unwrap() - 25.0).abs() < 1e-9);
    }

    #[test]
    fn distance_to_liq_none_for_missing_or_invalid() {
        assert!(
            position(Side::Long, None, Some(90.0))
                .distance_to_liq_pct()
                .is_none()
        );
        assert!(
            position(Side::Long, Some(100.0), None)
                .distance_to_liq_pct()
                .is_none()
        );
        assert!(
            position(Side::Long, Some(0.0), Some(90.0))
                .distance_to_liq_pct()
                .is_none()
        );
        assert!(
            position(Side::Long, Some(100.0), Some(-1.0))
                .distance_to_liq_pct()
                .is_none()
        );
        assert!(
            position(Side::Long, Some(f64::NAN), Some(90.0))
                .distance_to_liq_pct()
                .is_none()
        );
        assert!(
            position(Side::Long, Some(100.0), Some(f64::INFINITY))
                .distance_to_liq_pct()
                .is_none()
        );
    }
}
