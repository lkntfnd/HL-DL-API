//! HLP vault positioning, its history and Hyperliquid liquidation status.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{
    Exchange, FeedHealth, HlpDeltaPoint, HlpNet, HlpSentiment, HlpStrategy, HlpSummary, Millis,
    Store, now_ms,
};
use serde::{Deserialize, Serialize};

use super::{Ordered, RowList, cached_rows, cached_view, finite, health};
use crate::{
    annotate::{Labeled, label_all},
    app::AppState,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

const HOUR: Millis = 3_600_000;
/// Longest look-back of `hours` on HLP history endpoints (7 days).
pub const MAX_HOURS: u32 = 168;
/// Look-backs `/api/hlp/deltas` serves; a requested `hours` is rounded up
/// to the next of these, so at most six large views are cached.
pub const DELTA_HOURS: [u32; 6] = [1, 6, 12, 24, 72, 168];

/// The smallest of [`DELTA_HOURS`] at or above `hours`.
#[must_use]
pub fn snap_delta_hours(hours: u32) -> u32 {
    DELTA_HOURS
        .iter()
        .copied()
        .find(|h| *h >= hours)
        .unwrap_or(MAX_HOURS)
}

/// Most flips `/api/hlp/flips` returns.
pub const MAX_FLIPS: usize = 500;

#[derive(Debug, Deserialize)]
pub struct PositionsQuery {
    include_strategies: Option<bool>,
}

#[derive(Debug, Serialize)]
struct Positions {
    /// `null` until a strategy vault has been read.
    summary: Option<HlpSummary>,
    /// Net exposure per coin, largest `|notional_usd|` first.
    combined: Vec<HlpNet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    strategies: Option<Vec<Labeled<HlpStrategy>>>,
    updated: Millis,
}

/// `GET /api/hlp/positions?include_strategies=false`.
pub async fn positions(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<PositionsQuery>,
) -> ApiResult<Response> {
    let with = q.include_strategies.unwrap_or(false);
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("hlp_pos|{with}"), move || {
        let (summary, combined, strategies) = {
            let hlp = store.hlp.read();
            (
                hlp.summary(),
                hlp.combined(),
                with.then(|| hlp.strategies()),
            )
        };
        let strategies = strategies.map(|v| label_all(&store, v, |x| x.address));
        to_json(&Positions {
            summary,
            combined,
            strategies,
            updated: now_ms(),
        })
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct HoursQuery {
    hours: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Deltas {
    /// The look-back served: the request's `hours` rounded up to 1, 6, 12, 24, 72 or 168.
    hours: u32,
    count: usize,
    /// One sample per minute, oldest first.
    points: Vec<HlpDeltaPoint>,
    updated: Millis,
}

/// `GET /api/hlp/deltas?hours=24` (1..=168, rounded up to 1, 6, 12, 24, 72 or 168).
pub async fn deltas(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<HoursQuery>,
) -> ApiResult<Response> {
    let hours = snap_delta_hours(validate::int_in("hours", q.hours, 24, 1, MAX_HOURS)?);
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("hlp_deltas|{hours}"), move || {
        let now = now_ms();
        let points = store.hlp.read().history(now - i64::from(hours) * HOUR);
        to_json(&Deltas {
            hours,
            count: points.len(),
            points,
            updated: now,
        })
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    limit: Option<i64>,
}

/// `GET /api/hlp/flips?limit=50`: sign changes of HLP net delta, newest first.
pub async fn flips(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    let limit = validate::limit(q.limit, 50, MAX_FLIPS);
    let store = Arc::clone(&s.store);
    let rows = cached_rows(&s, "hlp_flips".to_owned(), move || {
        store.hlp.read().flips(MAX_FLIPS)
    })
    .await?;
    Ok(json_response(to_json(&RowList::new(&rows, limit))?))
}

#[derive(Debug, Serialize)]
struct Sentiment {
    hours: u32,
    /// `null` until a strategy vault has been read.
    sentiment: Option<HlpSentiment>,
    updated: Millis,
}

/// `GET /api/hlp/sentiment?hours=24` (1..=168).
pub async fn sentiment(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<HoursQuery>,
) -> ApiResult<Response> {
    let hours = validate::int_in("hours", q.hours, 24, 1, MAX_HOURS)?;
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("hlp_sentiment|{hours}"), move || {
        let now = now_ms();
        let sentiment = store.hlp.read().sentiment(now, hours);
        to_json(&Sentiment {
            hours,
            sentiment,
            updated: now,
        })
    })
    .await
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct CountUsd {
    pub count: u64,
    pub usd: f64,
}

#[derive(Debug, Serialize)]
pub struct FeedStatus {
    #[serde(flatten)]
    pub feed: FeedHealth,
    /// Connected and heard from within the last minute.
    pub healthy: bool,
}

#[derive(Debug, Serialize)]
pub struct LiquidatorStatus {
    /// Time of the newest Hyperliquid liquidation seen since the server started.
    pub last_liquidation: Option<Millis>,
    pub windows: Ordered<&'static str, CountUsd>,
    /// Health of the source that detects Hyperliquid liquidations.
    pub feed: Option<FeedStatus>,
    pub updated: Millis,
}

/// Name of the feed that reports Hyperliquid liquidations: a dedicated
/// `hyperliquid_*liquidat*` feed when one is registered, else the wallet
/// poller that detects them.
fn liquidation_feed(feeds: Vec<FeedHealth>) -> Option<FeedHealth> {
    let mut fallback = None;
    for f in feeds {
        if f.name.starts_with("hyperliquid") && f.name.contains("liquidat") {
            return Some(f);
        }
        if f.name == "hyperliquid_whales" {
            fallback = Some(f);
        }
    }
    fallback
}

#[must_use]
pub fn liquidator_status(store: &Store, now: Millis) -> LiquidatorStatus {
    let (h1, h24) = {
        let ring = store.liquidations.read();
        let mut h1 = CountUsd::default();
        let mut h24 = CountUsd::default();
        for l in ring
            .since(now - 24 * HOUR)
            .filter(|l| l.exchange == Exchange::Hyperliquid)
        {
            h24.count += 1;
            h24.usd += finite(l.notional);
            if l.time >= now - HOUR {
                h1.count += 1;
                h1.usd += finite(l.notional);
            }
        }
        (h1, h24)
    };
    let last = store.last_hl_liquidation.read().as_ref().map(|l| l.time);
    let feed = liquidation_feed(store.feeds.snapshot()).map(|f| {
        let public = health::PublicFeed::from(f.clone());
        FeedStatus {
            healthy: health::feed_is_healthy(&public, now, store.started),
            feed: f,
        }
    });
    LiquidatorStatus {
        last_liquidation: last,
        windows: Ordered(vec![("1h", h1), ("24h", h24)]),
        feed,
        updated: now,
    }
}

/// `GET /api/hlp/liquidators/status`.
pub async fn liquidators_status(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, "hlp_liquidators".to_owned(), move || {
        to_json(&liquidator_status(&store, now_ms()))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_hours_snap_up() {
        let got: Vec<u32> = [1, 2, 6, 7, 12, 13, 24, 25, 72, 73, 168]
            .into_iter()
            .map(snap_delta_hours)
            .collect();
        assert_eq!(got, [1, 6, 6, 12, 12, 24, 24, 72, 72, 168, 168]);
    }
}
