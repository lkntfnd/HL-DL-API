//! Public health endpoint.

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use hldl_core::{FeedHealth, Millis, now_ms};
use serde::Serialize;

use crate::{
    app::AppState,
    persist::{PersistReport, PersistStatus},
};

/// The OpenAPI 3.1 description of this API, compiled in.
pub const OPENAPI_JSON: &str = include_str!("../../../../docs/openapi.json");

/// `GET /api/openapi.json` (public): the OpenAPI description.
pub async fn openapi() -> Response {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static("application/json"),
        )],
        OPENAPI_JSON,
    )
        .into_response()
}

/// Default silence limit for feeds not listed in [`silent_after_ms`].
pub const SILENT_AFTER_MS: Millis = 60_000;

/// How long a feed may go without a message before it counts as silent,
/// sized to its cadence. `None`: silence is normal (liquidation streams in a
/// quiet market), so only the connection state counts.
#[must_use]
pub fn silent_after_ms(feed: &str) -> Option<Millis> {
    const MIN: Millis = 60_000;
    match feed {
        "binance_liquidations" | "bybit_liquidations" | "okx_liquidations" => None,
        "hyperliquid_leaderboard" => Some(45 * MIN),
        "hyperliquid_ctx"
        | "hyperliquid_whales"
        | "hyperliquid_hlp"
        | "hyperliquid_funding"
        | "polymarket" => Some(5 * MIN),
        _ => Some(SILENT_AFTER_MS),
    }
}

/// Feed health without `last_error`: this endpoint is public and upstream
/// error text stays in the server logs.
#[derive(Clone, Debug, Serialize)]
pub struct PublicFeed {
    pub name: &'static str,
    pub connected: bool,
    pub last_message: Option<Millis>,
    pub messages: u64,
    pub reconnects: u64,
    pub errors: u64,
}

impl From<FeedHealth> for PublicFeed {
    fn from(f: FeedHealth) -> Self {
        Self {
            name: f.name,
            connected: f.connected,
            last_message: f.last_message,
            messages: f.messages,
            reconnects: f.reconnects,
            errors: f.errors,
        }
    }
}

/// Connected and heard from within the feed's silence limit. A feed that has
/// never delivered a message gets that limit as grace after startup.
#[must_use]
pub fn feed_is_healthy(f: &PublicFeed, now: Millis, started: Millis) -> bool {
    let last = f.last_message.unwrap_or(started);
    f.connected && silent_after_ms(f.name).is_none_or(|limit| now - last <= limit)
}

#[derive(Debug, Serialize)]
struct Health {
    status: &'static str,
    uptime_secs: i64,
    feeds: Vec<PublicFeed>,
}

fn overall(feeds: &[PublicFeed], now: Millis, started: Millis) -> &'static str {
    if feeds.iter().all(|f| feed_is_healthy(f, now, started)) {
        "ok"
    } else {
        "degraded"
    }
}

/// `GET /health` (public): liveness and feed health only.
pub async fn health(State(s): State<AppState>) -> Response {
    let now = now_ms();
    let feeds: Vec<PublicFeed> = s
        .store
        .feeds
        .snapshot()
        .into_iter()
        .map(PublicFeed::from)
        .collect();
    Json(Health {
        status: overall(&feeds, now, s.store.started),
        uptime_secs: (now - s.store.started).max(0) / 1_000,
        feeds,
    })
    .into_response()
}

/// State snapshot counters on `/api/status.json`.
#[derive(Debug, Serialize)]
pub struct Persistence {
    /// True when `HLDL_DATA_DIR` is set.
    pub enabled: bool,
    #[serde(flatten)]
    pub report: PersistReport,
}

impl Persistence {
    #[must_use]
    pub fn of(status: Option<&PersistStatus>) -> Self {
        Self {
            enabled: status.is_some(),
            report: status.map_or(
                PersistReport {
                    last_snapshot: None,
                    snapshots: 0,
                    failures: 0,
                    last_error: None,
                },
                PersistStatus::report,
            ),
        }
    }
}

#[derive(Debug, Serialize)]
struct Status {
    status: &'static str,
    version: &'static str,
    uptime_secs: i64,
    /// Includes the sanitized `last_error` of each feed.
    feeds: Vec<FeedHealth>,
    hl_budget_remaining: u32,
    hl_budget_per_min: u32,
    open_streams: usize,
    persistence: Persistence,
}

/// `GET /api/status.json` (authenticated): build and budget details.
pub async fn status(State(s): State<AppState>) -> Response {
    let now = now_ms();
    let feeds = s.store.feeds.snapshot();
    let public: Vec<PublicFeed> = feeds.iter().cloned().map(PublicFeed::from).collect();
    Json(Status {
        status: overall(&public, now, s.store.started),
        version: env!("CARGO_PKG_VERSION"),
        uptime_secs: (now - s.store.started).max(0) / 1_000,
        feeds,
        hl_budget_remaining: s.info.budget_remaining(),
        hl_budget_per_min: s.info.budget_per_min(),
        open_streams: s.limits.streams.open(),
        persistence: Persistence::of(s.persist.as_ref()),
    })
    .into_response()
}

#[cfg(test)]
mod cadence_tests {
    use super::*;

    fn feed(name: &'static str, last: Option<Millis>) -> PublicFeed {
        PublicFeed {
            name,
            connected: true,
            last_message: last,
            messages: 1,
            reconnects: 0,
            errors: 0,
        }
    }

    #[test]
    fn silence_limit_follows_feed_cadence() {
        let now = 100 * 60_000;
        let ten_min_ago = Some(now - 10 * 60_000);
        assert!(!feed_is_healthy(
            &feed("hyperliquid_trades", ten_min_ago),
            now,
            0
        ));
        assert!(feed_is_healthy(
            &feed("hyperliquid_leaderboard", ten_min_ago),
            now,
            0
        ));
        assert!(feed_is_healthy(&feed("okx_liquidations", Some(0)), now, 0));
        assert!(!feed_is_healthy(
            &feed("hyperliquid_hlp", ten_min_ago),
            now,
            0
        ));
        let mut down = feed("okx_liquidations", Some(now));
        down.connected = false;
        assert!(!feed_is_healthy(&down, now, 0));
    }
}
