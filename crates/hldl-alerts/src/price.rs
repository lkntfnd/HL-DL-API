//! One-shot price alerts on Hyperliquid mids: the stored shape, direction, validation and message text.

use std::{collections::HashSet, time::Duration};

use hldl_core::Millis;
use serde::{Deserialize, Serialize};

use crate::{
    format::{clean, level},
    ui::{FieldError, UiChannel},
};

pub const MAX_PRICE_ALERTS: usize = 200;
pub const MAX_NOTE_CHARS: usize = 80;
pub const PRICE_INTERVAL: Duration = Duration::from_secs(1);
/// The rule name channels show for a price alert.
pub const PRICE_RULE: &str = "price-alert";
const ID_LEN: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Above,
    Below,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DirectionError {
    #[error("no live price for the coin")]
    NoPrice,
    #[error("the price equals the current price")]
    AtPrice,
}

impl Direction {
    /// `Above` when `price` is over `mid`, `Below` when under.
    pub fn infer(price: f64, mid: Option<f64>) -> Result<Self, DirectionError> {
        let mid = mid
            .filter(|m| m.is_finite() && *m > 0.0)
            .ok_or(DirectionError::NoPrice)?;
        if price > mid {
            Ok(Self::Above)
        } else if price < mid {
            Ok(Self::Below)
        } else {
            Err(DirectionError::AtPrice)
        }
    }

    #[must_use]
    pub fn reached(self, price: f64, mid: f64) -> bool {
        match self {
            Self::Above => mid >= price,
            Self::Below => mid <= price,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Above => "above",
            Self::Below => "below",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PriceAlertState {
    Armed,
    Triggered,
}

/// The API and `notify.json` shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceAlert {
    pub id: String,
    pub coin: String,
    pub price: f64,
    pub direction: Direction,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub channels: Vec<UiChannel>,
    pub state: PriceAlertState,
    pub created_ms: Millis,
    pub armed_ms: Millis,
    #[serde(default)]
    pub triggered_ms: Option<Millis>,
    #[serde(default)]
    pub triggered_px: Option<f64>,
}

impl PriceAlert {
    /// Armed, with the direction read from `mid`. `armed_ms` always moves forward, so a re-armed
    /// alert is a new generation for the engine.
    pub fn arm(&mut self, mid: Option<f64>, now: Millis) -> Result<(), DirectionError> {
        self.direction = Direction::infer(self.price, mid)?;
        self.state = PriceAlertState::Armed;
        self.armed_ms = now.max(self.armed_ms.saturating_add(1));
        self.triggered_ms = None;
        self.triggered_px = None;
        Ok(())
    }

    #[must_use]
    pub fn is_armed(&self) -> bool {
        self.state == PriceAlertState::Armed
    }

    /// `BTC crossed above 45,000 (now 45,012.5)`, then ` · note` when set.
    #[must_use]
    pub fn text(&self, px: f64) -> String {
        let mut out = format!(
            "{} crossed {} {} (now {})",
            self.coin,
            self.direction.as_str(),
            level(self.price),
            level(px)
        );
        if let Some(n) = self.note.as_deref().filter(|n| !n.is_empty()) {
            out.push_str(" · ");
            out.push_str(n);
        }
        out
    }
}

/// What the engine reports when an alert fires; also the `price_alert` stream event.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PriceFire {
    /// Already marked triggered.
    pub alert: PriceAlert,
    pub px: f64,
    pub time: Millis,
}

fn field_err(field: impl Into<String>, reason: &'static str) -> FieldError {
    FieldError {
        field: field.into(),
        reason,
    }
}

pub fn check_price(x: f64) -> Result<(), FieldError> {
    (x.is_finite() && x > 0.0)
        .then_some(())
        .ok_or_else(|| field_err("price", "must be a number above 0"))
}

/// Cleaned like every message line; empty becomes `None`.
pub fn clean_note(raw: &str) -> Result<Option<String>, FieldError> {
    let note = clean(raw);
    let note = note.trim();
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(field_err("note", "must be at most 80 characters"));
    }
    Ok((!note.is_empty()).then(|| note.to_owned()))
}

pub fn check_channels(channels: &[UiChannel]) -> Result<(), FieldError> {
    let mut seen = HashSet::new();
    channels
        .iter()
        .all(|c| seen.insert(*c))
        .then_some(())
        .ok_or_else(|| field_err("channels", "names a channel twice"))
}

fn alnum_1_20(s: &str) -> bool {
    (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The server's coin syntax: `^[A-Za-z0-9]{1,20}(:[A-Za-z0-9]{1,20})?$`.
#[must_use]
pub fn coin_ok(s: &str) -> bool {
    match s.split_once(':') {
        Some((dex, ticker)) => alnum_1_20(dex) && alnum_1_20(ticker),
        None => alnum_1_20(s),
    }
}

#[must_use]
pub fn id_ok(s: &str) -> bool {
    s.len() == ID_LEN && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The `price_alerts` list of `notify.json`.
pub fn check_price_alerts(list: &[PriceAlert]) -> Result<(), FieldError> {
    if list.len() > MAX_PRICE_ALERTS {
        return Err(field_err("price_alerts", "at most 200 price alerts"));
    }
    let mut ids = HashSet::new();
    for (i, a) in list.iter().enumerate() {
        let f = |name: &str| format!("price_alerts[{i}].{name}");
        if !id_ok(&a.id) {
            return Err(field_err(f("id"), "must be 16 lowercase hex characters"));
        }
        if !ids.insert(a.id.as_str()) {
            return Err(field_err(f("id"), "appears twice"));
        }
        if !coin_ok(&a.coin) {
            return Err(field_err(
                f("coin"),
                "must be 1-20 letters or digits, optionally after a dex and ':'",
            ));
        }
        check_price(a.price).map_err(|e| field_err(f("price"), e.reason))?;
        if let Some(n) = &a.note {
            if clean_note(n).ok().flatten().as_deref() != Some(n.as_str()) {
                return Err(field_err(
                    f("note"),
                    "must be cleaned text of 1-80 characters",
                ));
            }
        }
        check_channels(&a.channels).map_err(|e| field_err(f("channels"), e.reason))?;
        let triggered = a.state == PriceAlertState::Triggered;
        let px_ok = a.triggered_px.is_none_or(|p| p.is_finite() && p > 0.0);
        if triggered != a.triggered_ms.is_some() || triggered != a.triggered_px.is_some() || !px_ok
        {
            return Err(field_err(
                f("state"),
                "triggered alerts need triggered_ms and triggered_px; armed alerts have neither",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn alert(id: &str, coin: &str, price: f64, direction: Direction) -> PriceAlert {
        PriceAlert {
            id: id.to_owned(),
            coin: coin.to_owned(),
            price,
            direction,
            note: None,
            channels: vec![UiChannel::Telegram, UiChannel::Discord],
            state: PriceAlertState::Armed,
            created_ms: 1_000,
            armed_ms: 1_000,
            triggered_ms: None,
            triggered_px: None,
        }
    }

    #[test]
    fn direction_is_inferred_from_the_mid() {
        assert_eq!(
            Direction::infer(45_000.0, Some(44_000.0)),
            Ok(Direction::Above)
        );
        assert_eq!(
            Direction::infer(43_000.0, Some(44_000.0)),
            Ok(Direction::Below)
        );
        assert_eq!(
            Direction::infer(44_000.0, Some(44_000.0)),
            Err(DirectionError::AtPrice)
        );
        assert_eq!(
            Direction::infer(45_000.0, None),
            Err(DirectionError::NoPrice)
        );
        assert_eq!(
            Direction::infer(45_000.0, Some(f64::NAN)),
            Err(DirectionError::NoPrice)
        );
        assert_eq!(
            Direction::infer(45_000.0, Some(0.0)),
            Err(DirectionError::NoPrice)
        );
    }

    #[test]
    fn reached_at_the_level_and_not_before() {
        assert!(!Direction::Above.reached(45_000.0, 44_999.5));
        assert!(Direction::Above.reached(45_000.0, 45_000.0));
        assert!(Direction::Above.reached(45_000.0, 45_012.5));
        assert!(!Direction::Below.reached(43_000.0, 43_000.5));
        assert!(Direction::Below.reached(43_000.0, 43_000.0));
        assert!(Direction::Below.reached(43_000.0, 42_000.0));
    }

    #[test]
    fn message_text() {
        let mut a = alert("0123456789abcdef", "BTC", 45_000.0, Direction::Above);
        assert_eq!(a.text(45_012.5), "BTC crossed above 45,000 (now 45,012.5)");
        a.note = Some("breakout".to_owned());
        assert_eq!(
            a.text(45_012.5),
            "BTC crossed above 45,000 (now 45,012.5) · breakout"
        );
        let b = alert("0123456789abcdef", "xyz:TSLA", 250.5, Direction::Below);
        assert_eq!(b.text(250.25), "xyz:TSLA crossed below 250.5 (now 250.25)");
    }

    #[test]
    fn rearm_recomputes_direction_and_clears_the_trigger() {
        let mut a = alert("0123456789abcdef", "BTC", 45_000.0, Direction::Above);
        a.state = PriceAlertState::Triggered;
        a.triggered_ms = Some(2_000);
        a.triggered_px = Some(45_012.5);
        a.arm(Some(46_000.0), 1_000).unwrap();
        assert_eq!(a.direction, Direction::Below);
        assert_eq!(a.state, PriceAlertState::Armed);
        assert_eq!((a.triggered_ms, a.triggered_px), (None, None));
        assert_eq!(
            a.armed_ms, 1_001,
            "armed_ms moves forward even on a slow clock"
        );
        a.arm(Some(44_000.0), 5_000).unwrap();
        assert_eq!((a.direction, a.armed_ms), (Direction::Above, 5_000));
        let before = a.clone();
        assert_eq!(a.arm(Some(45_000.0), 6_000), Err(DirectionError::AtPrice));
        assert_eq!(a, before, "a refused re-arm changes nothing");
    }

    #[test]
    fn notes_prices_and_channels_are_checked() {
        assert_eq!(
            clean_note("  breakout\n\u{202e}retest "),
            Ok(Some("breakout retest".to_owned()))
        );
        assert_eq!(clean_note("\u{200b} \n"), Ok(None));
        assert!(clean_note(&"x".repeat(80)).is_ok());
        assert_eq!(clean_note(&"x".repeat(81)).unwrap_err().field, "note");
        assert!(check_price(0.000_1).is_ok());
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(check_price(bad).unwrap_err().field, "price");
        }
        assert!(check_channels(&[UiChannel::Discord]).is_ok());
        assert!(check_channels(&[UiChannel::Discord, UiChannel::Discord]).is_err());
        assert!(id_ok("0123456789abcdef"));
        assert!(!id_ok("0123456789ABCDEF") && !id_ok("0123456789abcde"));
    }

    #[test]
    fn stored_lists_are_validated() {
        let ok = alert("0123456789abcdef", "BTC", 45_000.0, Direction::Above);
        assert!(check_price_alerts(std::slice::from_ref(&ok)).is_ok());
        let cases = [
            (
                PriceAlert {
                    id: "nothex".to_owned(),
                    ..ok.clone()
                },
                "price_alerts[0].id",
            ),
            (
                PriceAlert {
                    coin: "B TC".to_owned(),
                    ..ok.clone()
                },
                "price_alerts[0].coin",
            ),
            (
                PriceAlert {
                    price: -1.0,
                    ..ok.clone()
                },
                "price_alerts[0].price",
            ),
            (
                PriceAlert {
                    note: Some(" x".to_owned()),
                    ..ok.clone()
                },
                "price_alerts[0].note",
            ),
            (
                PriceAlert {
                    triggered_ms: Some(5),
                    ..ok.clone()
                },
                "price_alerts[0].state",
            ),
            (
                PriceAlert {
                    state: PriceAlertState::Triggered,
                    triggered_ms: Some(5),
                    ..ok.clone()
                },
                "price_alerts[0].state",
            ),
        ];
        for (a, field) in cases {
            assert_eq!(check_price_alerts(&[a]).unwrap_err().field, field);
        }
        assert_eq!(
            check_price_alerts(&[ok.clone(), ok.clone()])
                .unwrap_err()
                .field,
            "price_alerts[1].id"
        );
        let many: Vec<PriceAlert> = (0..=MAX_PRICE_ALERTS)
            .map(|i| PriceAlert {
                id: format!("{i:016x}"),
                ..ok.clone()
            })
            .collect();
        assert_eq!(check_price_alerts(&many).unwrap_err().field, "price_alerts");
        assert!(check_price_alerts(&many[..MAX_PRICE_ALERTS]).is_ok());
    }
}
