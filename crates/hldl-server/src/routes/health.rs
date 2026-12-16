//! Public health endpoint.

use std::{io::Write as _, sync::OnceLock};

use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use flate2::{Compression, write::GzEncoder};
use hldl_core::{FeedHealth, Millis, now_ms};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{
    app::{AppState, SkipCompression},
    persist::{PersistReport, PersistStatus},
};

/// The OpenAPI 3.1 description of this API, compiled in.
pub const OPENAPI_JSON: &str = include_str!("../../../../docs/openapi.json");
/// `Cache-Control` of `/api/openapi.json`: it changes only with the binary.
pub const OPENAPI_CACHE_CONTROL: &str = "public, max-age=3600";

/// The document gzipped once, and the strong ETags of both encodings.
struct OpenApi {
    gzip: Bytes,
    /// `"<sha256 of the JSON, 32 hex>"`.
    etag: HeaderValue,
    /// `"<same>-gzip"`: a different encoding is a different representation.
    etag_gzip: HeaderValue,
}

fn openapi_doc() -> &'static OpenApi {
    static DOC: OnceLock<OpenApi> = OnceLock::new();
    DOC.get_or_init(|| {
        let hash = Sha256::digest(OPENAPI_JSON.as_bytes());
        let hex = hex::encode(&hash[..16]);
        let mut gz = GzEncoder::new(Vec::new(), Compression::best());
        // Writing to a Vec cannot fail.
        let gzip = gz
            .write_all(OPENAPI_JSON.as_bytes())
            .and_then(|()| gz.finish())
            .unwrap_or_default();
        let tag = |s: String| {
            HeaderValue::from_str(&s).unwrap_or_else(|_| HeaderValue::from_static("\"openapi\""))
        };
        OpenApi {
            gzip: Bytes::from(gzip),
            etag: tag(format!("\"{hex}\"")),
            etag_gzip: tag(format!("\"{hex}-gzip\"")),
        }
    })
}

/// True when `Accept-Encoding` allows gzip (listed, or `*`, with q above 0).
fn accepts_gzip(headers: &HeaderMap) -> bool {
    let mut gzip = None;
    let mut star = None;
    for v in headers.get_all(header::ACCEPT_ENCODING) {
        let Ok(v) = v.to_str() else { continue };
        for item in v.split(',') {
            let mut parts = item.split(';');
            let coding = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let q_ok = parts
                .filter_map(|p| p.trim().strip_prefix("q="))
                .all(|q| q.trim().parse::<f32>().is_ok_and(|q| q > 0.0));
            match coding.as_str() {
                "gzip" | "x-gzip" => gzip = Some(q_ok),
                "*" => star = Some(q_ok),
                _ => {}
            }
        }
    }
    gzip.or(star).unwrap_or(false)
}

/// `If-None-Match` lists `etag` (weak comparison, as RFC 9110 requires) or is `*`.
fn not_modified(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let want = etag.as_bytes();
    headers
        .get_all(header::IF_NONE_MATCH)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .any(|t| t == "*" || t.strip_prefix("W/").unwrap_or(t).as_bytes() == want)
}

/// `GET /api/openapi.json` (public): the OpenAPI description. Gzipped once
/// and served as is to clients that accept gzip; strong `ETag`, `304` on a
/// matching `If-None-Match`, cacheable for an hour. The global compression
/// layer leaves it alone ([`SkipCompression`]).
pub async fn openapi(headers: HeaderMap) -> Response {
    let doc = openapi_doc();
    let gzip = accepts_gzip(&headers) && !doc.gzip.is_empty();
    let etag = if gzip { &doc.etag_gzip } else { &doc.etag };
    let mut res = if not_modified(&headers, etag) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let mut r = if gzip {
            let mut r = doc.gzip.clone().into_response();
            r.headers_mut()
                .insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            r
        } else {
            Bytes::from_static(OPENAPI_JSON.as_bytes()).into_response()
        };
        r.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        r
    };
    let h = res.headers_mut();
    h.insert(header::ETAG, etag.clone());
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(OPENAPI_CACHE_CONTROL),
    );
    h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    res.extensions_mut().insert(SkipCompression);
    res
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
    /// True when `HLDL_DATA_DIR` is set and snapshots run (false when the
    /// state file could not be read at startup; `last_error` says so).
    pub enabled: bool,
    #[serde(flatten)]
    pub report: PersistReport,
}

impl Persistence {
    #[must_use]
    pub fn of(status: Option<&PersistStatus>) -> Self {
        Self {
            enabled: status.is_some_and(PersistStatus::is_enabled),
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
