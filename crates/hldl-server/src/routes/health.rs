//! Public health endpoint.

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use hldl_core::{FeedHealth, Millis, now_ms};
use serde::Serialize;

use crate::app::AppState;

/// A feed with no message for this long counts as silent.
pub const SILENT_AFTER_MS: Millis = 60_000;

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

/// Connected and heard from within the last minute. A feed that has never
/// delivered a message gets one minute of grace after startup.
#[must_use]
pub fn feed_is_healthy(f: &PublicFeed, now: Millis, started: Millis) -> bool {
    let last = f.last_message.unwrap_or(started);
    f.connected && now - last <= SILENT_AFTER_MS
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
    })
    .into_response()
}
