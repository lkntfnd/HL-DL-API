//! Cross-venue predicted funding from Hyperliquid `predictedFundings`.
//!
//! Shape per <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals>
//! ("Retrieve predicted funding rates for different venues", main dex only),
//! checked live: a list of `[coin, [[venue, {fundingRate, nextFundingTime,
//! fundingIntervalHours?}] | [venue, null], ...]]`. Live venues are
//! `HlPerp` (interval 1 h), `BinPerp` and `BybitPerp` (1, 4 or 8 h). A venue
//! entry is `null` when the coin is not listed there, and
//! `fundingIntervalHours` is sometimes absent (live: `BinPerp` rows with rate
//! 0); then the venue's standard interval is assumed (Hyperliquid 1 h,
//! Binance and Bybit 8 h) and unknown venues are skipped.
//!
//! Polled every [`POLL_EVERY`] (weight 20) from the `market_ctx` budget.

use std::{sync::Arc, time::Duration, time::Instant};

use hldl_core::{Coin, FundingVenue, Millis, PredictedFunding, Store};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio::sync::watch;

use crate::{
    SourceError,
    backoff::Backoff,
    hl_poll::{PollHealth, TICK},
    info::InfoClient,
    parse::{Int, Num},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const FEED: &str = "hyperliquid_funding";
pub(crate) const POLL_EVERY: Duration = Duration::from_secs(60);
const BUDGET_RETRY: Duration = Duration::from_secs(2);
/// Most coins accepted from one response (235 live).
const MAX_COINS: usize = 2_000;
/// Most venues accepted per coin (3 live).
const MAX_VENUES: usize = 16;
const MAX_VENUE_LEN: usize = 32;
const MAX_COIN_LEN: usize = 64;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawVenue {
    funding_rate: Num,
    #[serde(default)]
    next_funding_time: Option<Int>,
    #[serde(default)]
    funding_interval_hours: Option<Num>,
}

/// Our venue name for an upstream one: `HlPerp` -> `hyperliquid`,
/// `BinPerp` -> `binance`, `BybitPerp` -> `bybit`, anything else lowercased
/// (only ASCII letters, digits, `_` and `-`; otherwise `None`).
pub(crate) fn venue_name(upstream: &str) -> Option<String> {
    let known = match upstream {
        "HlPerp" => Some("hyperliquid"),
        "BinPerp" => Some("binance"),
        "BybitPerp" => Some("bybit"),
        _ => None,
    };
    if let Some(k) = known {
        return Some(k.to_owned());
    }
    let ok = !upstream.is_empty()
        && upstream.len() <= MAX_VENUE_LEN
        && upstream
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    ok.then(|| upstream.to_ascii_lowercase())
}

/// Standard funding interval of a venue when upstream omits it.
fn default_interval_hours(venue: &str) -> Option<f64> {
    match venue {
        "hyperliquid" => Some(1.0),
        "binance" | "bybit" => Some(8.0),
        _ => None,
    }
}

fn venue(
    name: &str,
    raw: &RawValue,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Option<FundingVenue> {
    let v: Option<RawVenue> = serde_json::from_str(raw.get()).ok()?;
    let v = v?;
    let venue = venue_name(name)?;
    let rate = v.funding_rate.finite()?;
    let interval_hours = match v.funding_interval_hours {
        Some(h) => h.finite().filter(|h| *h > 0.0 && *h <= 24.0 * 7.0)?,
        None => default_interval_hours(&venue)?,
    };
    let rate_hourly = rate / interval_hours;
    if !rate_hourly.is_finite() {
        return None;
    }
    Some(FundingVenue {
        venue: intern(&venue),
        rate_hourly,
        rate,
        interval_hours,
        next_funding_time: v.next_funding_time.map(|t| t.0).filter(|t| *t > 0),
    })
}

/// Parse `predictedFundings`. Returns one entry per coin with at least one
/// usable venue, and the number of malformed records skipped (coins or
/// venues; `null` venues mean "not listed there" and are not counted).
/// `None` if the body is not a JSON array.
pub(crate) fn parse_predicted_fundings(
    body: &[u8],
    now: Millis,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Option<(Vec<PredictedFunding>, u64)> {
    let items: Vec<&RawValue> = serde_json::from_slice(body).ok()?;
    let mut out = Vec::new();
    let mut bad = 0u64;
    for raw in items.into_iter().take(MAX_COINS) {
        let Ok((coin, venues)) = serde_json::from_str::<(String, Vec<&RawValue>)>(raw.get()) else {
            bad += 1;
            continue;
        };
        if coin.is_empty() || coin.len() > MAX_COIN_LEN || coin.chars().any(char::is_control) {
            bad += 1;
            continue;
        }
        let mut vs: Vec<FundingVenue> = Vec::new();
        for v in venues.into_iter().take(MAX_VENUES) {
            let parsed = match serde_json::from_str::<(String, &RawValue)>(v.get()) {
                // Not listed on that venue: normal, not malformed.
                Ok((_, data)) if data.get() == "null" => continue,
                Ok((name, data)) => venue(&name, data, intern),
                Err(_) => None,
            };
            match parsed {
                Some(fv) if !vs.iter().any(|x| x.venue == fv.venue) => vs.push(fv),
                Some(_) => {}
                None => bad += 1,
            }
        }
        if vs.is_empty() {
            continue;
        }
        out.push(PredictedFunding {
            coin: intern(&coin),
            venues: vs,
            updated: now,
        });
    }
    Some((out, bad))
}

/// Poll predicted funding until shutdown.
pub(crate) async fn run(
    store: Arc<Store>,
    info: Arc<InfoClient>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut health = PollHealth::new(FEED);
    let mut backoff = Backoff::new();
    let mut healthy_since = Instant::now();
    let mut next = Instant::now();
    loop {
        if sleep_or_shutdown(TICK, &mut shutdown).await {
            return;
        }
        if Instant::now() < next {
            continue;
        }
        let result = tokio::select! {
            r = info.predicted_fundings() => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let parsed = result.and_then(|raw| {
            parse_predicted_fundings(&raw, hldl_core::now_ms(), &mut |s| store.intern(s))
                .ok_or(SourceError::Decode)
        });
        let now = Instant::now();
        match parsed {
            Ok((items, bad)) => {
                if bad > 0 {
                    tracing::debug!(feed = FEED, skipped = bad, "malformed funding records");
                }
                store.set_predicted_funding(items);
                if !health.healthy {
                    healthy_since = now;
                }
                health.ok(&store);
                backoff.reset();
                next = now + POLL_EVERY;
            }
            Err(SourceError::BudgetExhausted) => next = now + BUDGET_RETRY,
            Err(e) => {
                tracing::debug!(feed = FEED, error = %e, "predicted funding poll failed");
                health.fail(&store, &e);
                next = now + backoff.next_delay(healthy_since.elapsed());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::tests::plain_intern;

    // Live sample, trimmed to four coins; "AI" has a null Bybit entry and a
    // Binance entry without fundingIntervalHours. "BAD" and the junk venues
    // are added.
    const LIVE: &str = r#"[
      ["0G",[["BinPerp",{"fundingRate":"0.00005","nextFundingTime":1797422400000,"fundingIntervalHours":4}],["HlPerp",{"fundingRate":"0.0000125","nextFundingTime":1797418800000,"fundingIntervalHours":1}],["BybitPerp",{"fundingRate":"0.00005","nextFundingTime":1797422400000,"fundingIntervalHours":4}]]],
      ["AAVE",[["BinPerp",{"fundingRate":"0.0000884","nextFundingTime":1797436800000,"fundingIntervalHours":8}],["HlPerp",{"fundingRate":"0.0000064423","nextFundingTime":1797418800000,"fundingIntervalHours":1}],["BybitPerp",{"fundingRate":"0.00002984","nextFundingTime":1797436800000,"fundingIntervalHours":8}]]],
      ["AI",[["BinPerp",{"fundingRate":"0.0","nextFundingTime":1797422400000}],["HlPerp",{"fundingRate":"0.0","nextFundingTime":1797418800000,"fundingIntervalHours":1}],["BybitPerp",null]]],
      ["NEW",[["OkxPerp",{"fundingRate":"0.0001","nextFundingTime":1,"fundingIntervalHours":8}],["OkxPerp",{"fundingRate":"0.0002","fundingIntervalHours":8}],["Weird Venue",{"fundingRate":"0.1","fundingIntervalHours":1}],["MysteryPerp",{"fundingRate":"0.1"}],["HlPerp",{"fundingRate":"x","fundingIntervalHours":1}],["BinPerp",{"fundingRate":"0.1","fundingIntervalHours":0}]]],
      ["BAD",[["HlPerp",null]]],
      {"not":"a pair"},
      ["",[]]
    ]"#;

    #[test]
    fn parses_live_shape_and_normalises_hourly() {
        let (items, bad) =
            parse_predicted_fundings(LIVE.as_bytes(), 7, &mut plain_intern).expect("array");
        let coins: Vec<&str> = items.iter().map(|p| &*p.coin).collect();
        assert_eq!(coins, ["0G", "AAVE", "AI", "NEW"]);
        assert!(items.iter().all(|p| p.updated == 7));
        let zero_g = &items[0];
        let names: Vec<&str> = zero_g.venues.iter().map(|v| &*v.venue).collect();
        assert_eq!(names, ["binance", "hyperliquid", "bybit"]);
        let bin = &zero_g.venues[0];
        assert!((bin.rate - 0.000_05).abs() < 1e-15);
        assert!((bin.interval_hours - 4.0).abs() < 1e-12);
        assert!((bin.rate_hourly - 0.000_012_5).abs() < 1e-15);
        assert_eq!(bin.next_funding_time, Some(1_797_422_400_000));
        let aave_bin = &items[1].venues[0];
        assert!((aave_bin.rate_hourly - 0.000_088_4 / 8.0).abs() < 1e-15);
        let hl = &items[1].venues[1];
        assert!((hl.rate_hourly - hl.rate).abs() < 1e-18);
        // Missing interval: Binance standard 8 h; null Bybit entry skipped.
        let ai = &items[2];
        assert_eq!(ai.venues.len(), 2);
        assert!((ai.venues[0].interval_hours - 8.0).abs() < 1e-12);
        // Unknown venue kept lowercased once; junk skipped.
        let new = &items[3];
        let names: Vec<&str> = new.venues.iter().map(|v| &*v.venue).collect();
        assert_eq!(names, ["okxperp"]);
        assert!((new.venues[0].rate_hourly - 0.000_012_5).abs() < 1e-15);
        // NEW: Weird Venue, MysteryPerp (no interval), bad rate, zero
        // interval; the object; the empty coin. Null venues are not counted.
        assert_eq!(bad, 6);
    }

    #[test]
    fn venue_names() {
        assert_eq!(venue_name("HlPerp").as_deref(), Some("hyperliquid"));
        assert_eq!(venue_name("BinPerp").as_deref(), Some("binance"));
        assert_eq!(venue_name("BybitPerp").as_deref(), Some("bybit"));
        assert_eq!(venue_name("OKX_Perp").as_deref(), Some("okx_perp"));
        assert_eq!(venue_name(""), None);
        assert_eq!(venue_name("a/b"), None);
        assert_eq!(venue_name(&"x".repeat(33)), None);
    }

    #[test]
    fn malformed_bodies() {
        assert!(parse_predicted_fundings(b"{}", 0, &mut plain_intern).is_none());
        assert!(parse_predicted_fundings(b"null", 0, &mut plain_intern).is_none());
        let (items, bad) = parse_predicted_fundings(b"[]", 0, &mut plain_intern).expect("empty");
        assert!(items.is_empty());
        assert_eq!(bad, 0);
        let (items, bad) =
            parse_predicted_fundings(br#"[1,"x",[1,2]]"#, 0, &mut plain_intern).expect("arr");
        assert!(items.is_empty());
        assert_eq!(bad, 3);
    }
}
