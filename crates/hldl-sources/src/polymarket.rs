//! Polymarket large trades and trader leaderboard.
//!
//! Data API v2 (<https://docs.polymarket.com/api-reference/data-api/overview>,
//! contract at `https://data-api.polymarket.com/v2/openapi.json`); the v1
//! paths now answer HTTP 410.
//! - `GET /v2/trades?limit=..&filter_type=CASH&filter_amount=<usd>` returns
//!   `{data: [Trade], pagination}` for the global feed, taker side only by
//!   default. `price` is USDC per share, `size` shares, `timestamp` epoch
//!   seconds.
//! - `GET /v2/leaderboard?time_period=week&sort_by=PNL&limit=..` returns
//!   `{data: [{rank, user_id, user_name, pnl, volume}], pagination}`. `pnl` is
//!   USDC; `volume` is both-sides traded **shares**, not USD (stored as is).

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use hldl_core::{Millis, PolyTrade, PolyTrader, Store, TradeSide};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio::sync::watch;

use crate::{
    SourceError,
    backoff::Backoff,
    hl_poll::RecentKeys,
    info::get_json,
    parse::{Num, clean_text, finite, positive},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const FEED: &str = "polymarket";
pub(crate) const BASE: &str = "https://data-api.polymarket.com/v2";
const TRADES_EVERY: Duration = Duration::from_secs(15);
const LEADERS_EVERY: Duration = Duration::from_secs(600);
const TRADES_LIMIT: u32 = 500;
const LEADERS_LIMIT: u32 = 100;
const SEEN_MAX: usize = 20_000;
/// Longest trader name or pseudonym kept (characters).
const MAX_NAME: usize = 64;
/// Longest market title, outcome or slug kept (characters).
const MAX_TITLE: usize = 200;
/// Longest wallet or transaction hash kept (characters).
const MAX_ID: usize = 100;

#[derive(Deserialize)]
struct Page<'a> {
    #[serde(borrow)]
    data: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
struct RawTrade {
    proxy_wallet: String,
    side: String,
    #[serde(default)]
    token_id: String,
    size: Num,
    price: Num,
    timestamp: i64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    outcome: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    pseudonym: String,
    #[serde(default)]
    transaction_hash: String,
}

/// A trade and its dedupe key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyedTrade {
    pub(crate) key: String,
    pub(crate) trade: PolyTrade,
}

/// Upstream free text, cleaned of control and format characters and capped
/// (it reaches alert messages); `None` when nothing is left.
fn text(s: &str, max: usize) -> Option<Arc<str>> {
    clean_text(s, max).map(Arc::from)
}

/// Parse `/v2/trades`, keeping trades worth at least `min_usd`.
pub(crate) fn parse_trades(body: &[u8], min_usd: f64) -> Option<(Vec<KeyedTrade>, u64)> {
    let page: Page<'_> = serde_json::from_slice(body).ok()?;
    let mut out = Vec::new();
    let mut bad = 0;
    for raw in page.data {
        match serde_json::from_str::<RawTrade>(raw.get())
            .ok()
            .and_then(trade)
        {
            Some(t) if t.trade.usd >= min_usd => out.push(t),
            Some(_) => {}
            None => bad += 1,
        }
    }
    Some((out, bad))
}

fn trade(r: RawTrade) -> Option<KeyedTrade> {
    let side = match r.side.as_str() {
        "BUY" => TradeSide::Buy,
        "SELL" => TradeSide::Sell,
        _ => return None,
    };
    let price = positive(r.price.0)?;
    let size = positive(r.size.0)?;
    let usd = finite(price * size)?;
    let wallet = text(&r.proxy_wallet, MAX_ID)?;
    let tx = text(&r.transaction_hash, MAX_ID)?;
    let time: Millis = r.timestamp.checked_mul(1000)?;
    // One transaction can hold several fills; size and price separate them.
    let key = format!(
        "{}:{}:{}:{}:{}",
        r.transaction_hash, r.proxy_wallet, r.token_id, r.size.0, r.price.0
    );
    let name = text(&r.name, MAX_NAME).or_else(|| text(&r.pseudonym, MAX_NAME));
    Some(KeyedTrade {
        key,
        trade: PolyTrade {
            wallet,
            name,
            market: text(&r.title, MAX_TITLE).unwrap_or_else(|| Arc::from("")),
            slug: text(&r.slug, MAX_TITLE),
            outcome: text(&r.outcome, MAX_TITLE).unwrap_or_else(|| Arc::from("")),
            side,
            price,
            size,
            usd,
            time,
            tx,
        },
    })
}

#[derive(Deserialize)]
struct RawLeader {
    rank: u32,
    user_id: String,
    #[serde(default)]
    user_name: String,
    pnl: Num,
    volume: Num,
}

/// Parse `/v2/leaderboard` (page form).
pub(crate) fn parse_leaders(body: &[u8]) -> Option<Vec<PolyTrader>> {
    let page: Page<'_> = serde_json::from_slice(body).ok()?;
    Some(
        page.data
            .iter()
            .filter_map(|raw| serde_json::from_str::<RawLeader>(raw.get()).ok())
            .filter_map(|l| {
                Some(PolyTrader {
                    wallet: text(&l.user_id, MAX_ID)?,
                    name: text(&l.user_name, MAX_NAME),
                    pnl: finite(l.pnl.0)?,
                    volume: finite(l.volume.0)?,
                    rank: l.rank,
                })
            })
            .collect(),
    )
}

fn trades_url(base: &str, min_usd: f64) -> String {
    format!(
        "{base}/trades?limit={TRADES_LIMIT}&taker_only=true&filter_type=CASH&filter_amount={min_usd}"
    )
}

fn leaders_url(base: &str) -> String {
    format!("{base}/leaderboard?time_period=week&sort_by=PNL&limit={LEADERS_LIMIT}")
}

/// Poll trades every 15 s and the leaderboard every 10 min.
pub(crate) async fn run(
    store: Arc<Store>,
    http: reqwest::Client,
    base: String,
    min_usd: f64,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut seen: RecentKeys<String> = RecentKeys::new(SEEN_MAX);
    let mut next_leaders = Instant::now();
    let mut backoff = Backoff::new();
    let mut healthy = false;
    let mut healthy_since = Instant::now();
    loop {
        let round = tokio::select! {
            r = poll_once(&store, &http, &base, min_usd, &mut seen, &mut next_leaders) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let wait = match round {
            Ok(()) => {
                if !healthy {
                    healthy = true;
                    healthy_since = Instant::now();
                    store.feeds.connected(FEED);
                }
                store.feeds.message(FEED, hldl_core::now_ms());
                backoff.reset();
                TRADES_EVERY
            }
            Err(e) => {
                tracing::debug!(feed = FEED, error = %e, "poll failed");
                store.feeds.error(FEED, &e.to_string());
                if healthy {
                    healthy = false;
                    store.feeds.disconnected(FEED);
                }
                backoff
                    .next_delay(healthy_since.elapsed())
                    .max(TRADES_EVERY)
            }
        };
        if sleep_or_shutdown(wait, &mut shutdown).await {
            return;
        }
    }
}

async fn poll_once(
    store: &Store,
    http: &reqwest::Client,
    base: &str,
    min_usd: f64,
    seen: &mut RecentKeys<String>,
    next_leaders: &mut Instant,
) -> Result<(), SourceError> {
    let body = get_json(http, &trades_url(base, min_usd)).await?;
    let (mut trades, bad) = parse_trades(&body, min_usd).ok_or(SourceError::Decode)?;
    if bad > 0 {
        tracing::debug!(feed = FEED, skipped = bad, "malformed trades skipped");
    }
    // Oldest first so the store receives them in time order.
    trades.sort_by_key(|t| t.trade.time);
    for t in trades {
        if seen.insert(t.key) {
            store.ingest_poly_trade(t.trade);
        }
    }
    if Instant::now() >= *next_leaders {
        let body = get_json(http, &leaders_url(base)).await?;
        let leaders = parse_leaders(&body).ok_or(SourceError::Decode)?;
        if !leaders.is_empty() {
            store.set_poly_leaders(leaders);
        }
        *next_leaders = Instant::now() + LEADERS_EVERY;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Live /v2/trades sample (trimmed fields).
    const TRADES: &str = r#"{"data":[
      {"proxy_wallet":"0x441909510a0b18a7df9f5ea588314a53d5bcfcf4","side":"BUY","token_id":"7482","condition_id":"0x01a7","size":2831.52,"price":0.6251589252,"timestamp":1797414453,"title":"M25 Monastir: Shah vs Manuel","slug":"itf-shah2-manuel1-2026-12-16","icon":"","event_slug":"itf","outcome":"Shah","outcome_index":0,"name":"trader1","pseudonym":"Virtuous-Lye","bio":"","profile_image":"","profile_image_optimized":"","transaction_hash":"0x11a4"},
      {"proxy_wallet":"0x4419","side":"SELL","token_id":"7482","size":10,"price":0.5,"timestamp":1797414430,"title":"Small","slug":"","outcome":"No","name":"","pseudonym":"Anon-Name","transaction_hash":"0x22"},
      {"proxy_wallet":"0x4419","side":"SELL","token_id":"7482","size":5000,"price":0.5,"timestamp":1797414431,"title":"Big","slug":"","outcome":"No","name":"","pseudonym":"Anon-Name","transaction_hash":"0x23"},
      {"proxy_wallet":"0x4419","side":"HOLD","size":5000,"price":0.5,"timestamp":1,"transaction_hash":"0x24"},
      {"proxy_wallet":"0x4419","side":"BUY","size":"x","price":0.5,"timestamp":1,"transaction_hash":"0x25"}
    ],"pagination":{"limit":5,"offset":0,"has_more":true,"next_cursor":"abc"}}"#;

    #[test]
    fn trades_filter_and_map() {
        let (t, bad) = parse_trades(TRADES.as_bytes(), 1_000.0).expect("parse");
        assert_eq!(bad, 2);
        assert_eq!(t.len(), 2);
        let a = &t[0].trade;
        assert_eq!(a.side, TradeSide::Buy);
        assert!((a.usd - 2831.52 * 0.625_158_925_2).abs() < 1e-6);
        assert_eq!(a.time, 1_797_414_453_000);
        assert_eq!(a.name.as_deref(), Some("trader1"));
        assert_eq!(a.slug.as_deref(), Some("itf-shah2-manuel1-2026-12-16"));
        let b = &t[1].trade;
        assert_eq!(b.side, TradeSide::Sell);
        assert_eq!(b.name.as_deref(), Some("Anon-Name"));
        assert_eq!(b.slug, None);
        assert_ne!(t[0].key, t[1].key);
        assert!(parse_trades(b"[]", 0.0).is_none());
    }

    #[test]
    fn dedupe_keys_repeat_for_same_fill() {
        let (a, _) = parse_trades(TRADES.as_bytes(), 0.0).expect("a");
        let (b, _) = parse_trades(TRADES.as_bytes(), 0.0).expect("b");
        let mut seen = RecentKeys::new(100);
        let new_a = a.into_iter().filter(|t| seen.insert(t.key.clone())).count();
        let new_b = b.into_iter().filter(|t| seen.insert(t.key.clone())).count();
        assert_eq!((new_a, new_b), (3, 0));
    }

    #[test]
    fn leaderboard_maps_entries() {
        let body = br#"{"data":[
          {"rank":1,"user_id":"0x6ac5bb06a9eb05641fd5e82640268b92f3ab4b6e","pnl":1815553.92,"volume":15131533.43,"user_name":"Robloxlegend2008","profile_image":"","x_username":"","verified":false},
          {"rank":2,"user_id":"0xf031","pnl":1279737.29,"volume":13164148.37,"user_name":"","profile_image":"","x_username":"","verified":false},
          {"rank":3,"user_id":"","pnl":1,"volume":1,"user_name":"x"}
        ],"pagination":{"limit":3,"offset":0,"has_more":true,"next_cursor":"x"}}"#;
        let l = parse_leaders(body).expect("parse");
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].rank, 1);
        assert_eq!(l[0].name.as_deref(), Some("Robloxlegend2008"));
        assert_eq!(l[1].name, None);
        assert!((l[1].pnl - 1_279_737.29).abs() < 1e-6);
    }

    #[test]
    fn free_text_is_cleaned_and_capped() {
        let long = "t".repeat(500);
        let body = format!(
            r#"{{"data":[{{"proxy_wallet":"0x44\u202e19","side":"BUY","size":10,"price":0.5,"timestamp":1,
              "title":"Will it rain?\n<b>FAKE</b> {long}","slug":"rain\u200b-2026\r\n","outcome":"Yes\u2066\u2069",
              "name":"evil\nname\u202e moc.live https://e.vil/x","pseudonym":"P","transaction_hash":"0x1\ufeff"}},
              {{"proxy_wallet":"0x45","side":"BUY","size":10,"price":0.5,"timestamp":1,"title":"T",
              "name":"\u200b\n","pseudonym":"Fallback\u202eName","transaction_hash":"0x2"}}]}}"#
        );
        let (t, bad) = parse_trades(body.as_bytes(), 0.0).expect("parse");
        assert_eq!((t.len(), bad), (2, 0));
        let a = &t[0].trade;
        assert_eq!(a.name.as_deref(), Some("evilname moc.live https://e.vil/x"));
        assert_eq!(&*a.wallet, "0x4419");
        assert_eq!(&*a.tx, "0x1");
        assert_eq!(a.slug.as_deref(), Some("rain-2026"));
        assert_eq!(&*a.outcome, "Yes");
        assert!(a.market.starts_with("Will it rain?<b>FAKE</b> "));
        assert_eq!(a.market.chars().count(), MAX_TITLE);
        for s in [&*a.market, a.name.as_deref().unwrap_or("")] {
            assert!(
                !s.chars().any(|c| c.is_control() || c == '\u{202e}'),
                "{s:?}"
            );
        }
        assert_eq!(t[1].trade.name.as_deref(), Some("FallbackName"));

        let long_name = "n".repeat(100);
        let body = format!(
            r#"{{"data":[{{"rank":1,"user_id":"0xabc","pnl":1,"volume":1,"user_name":"{long_name}\u202e"}},
              {{"rank":2,"user_id":"\u200b","pnl":1,"volume":1,"user_name":"x"}}]}}"#
        );
        let l = parse_leaders(body.as_bytes()).expect("parse");
        assert_eq!(l.len(), 1);
        assert_eq!(
            l[0].name.as_deref().map(|n| n.chars().count()),
            Some(MAX_NAME)
        );
    }

    #[test]
    fn urls_use_v2_params() {
        assert_eq!(
            trades_url(BASE, 1000.0),
            "https://data-api.polymarket.com/v2/trades?limit=500&taker_only=true&filter_type=CASH&filter_amount=1000"
        );
        assert!(leaders_url(BASE).ends_with("/leaderboard?time_period=week&sort_by=PNL&limit=100"));
    }
}
