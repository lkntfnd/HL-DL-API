//! Positions of tracked whale wallets, their changes and near-liquidation
//! history.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{
    ChangeKind, Coin, Millis, NearLiqSnapshot, Position, PositionChange, Side, Tags, now_ms,
};
use serde::{Deserialize, Serialize};

use super::{Ordered, blocking, finite};
use crate::{
    annotate::{Labeled, label_all},
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery, Market},
};

const HOUR: Millis = 3_600_000;

/// Positions per side on `/api/positions/all.json`.
pub const PER_COIN: usize = 50;

#[derive(Debug, Deserialize)]
pub struct TopQuery {
    coin: Option<String>,
    limit: Option<i64>,
    market: Option<String>,
}

#[derive(Debug, Serialize)]
struct Sides<'a> {
    /// Largest notional first.
    longs: &'a [Labeled<Position>],
    shorts: &'a [Labeled<Position>],
}

#[derive(Debug, Serialize)]
struct Top<'a> {
    coin: Option<Coin>,
    market: &'static str,
    #[serde(flatten)]
    sides: Sides<'a>,
    updated: Millis,
}

/// `GET /api/positions.json?coin=&limit=50&market=all`: top longs and shorts.
pub async fn top(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<TopQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin_opt(&s.store, q.coin.as_deref())?;
    let market = validate::market(q.market.as_deref())?;
    let limit = validate::limit(q.limit, 50, MAX_TOP);
    let longs = top_list(&s, coin.clone(), market, Side::Long).await?;
    let shorts = top_list(&s, coin.clone(), market, Side::Short).await?;
    let body = blocking(move || {
        to_json(&Top {
            coin,
            market: market.label(),
            sides: Sides {
                longs: &longs[..limit.min(longs.len())],
                shorts: &shorts[..limit.min(shorts.len())],
            },
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// Largest `limit` on `/api/positions.json`.
const MAX_TOP: usize = 500;

/// The largest `n` positions of one side in `market`, optionally one coin.
fn top_in_market(
    book: &hldl_core::PositionBook,
    coin: Option<&str>,
    market: Market,
    side: Side,
    n: usize,
) -> Vec<Position> {
    match (coin, market) {
        (Some(c), m) if !m.matches(c) => Vec::new(),
        (Some(_), _) | (None, Market::All) => book.top(coin, side, n),
        (None, m) => {
            let mut all = book.top(None, side, usize::MAX);
            all.retain(|p| m.matches(&p.coin));
            all.truncate(n);
            all
        }
    }
}

/// Cached top `MAX_TOP` positions of one side, market and optional coin.
async fn top_list(
    s: &AppState,
    coin: Option<Coin>,
    market: Market,
    side: Side,
) -> ApiResult<Arc<Vec<Labeled<Position>>>> {
    let label = match side {
        Side::Long => "long",
        Side::Short => "short",
    };
    let key = format!(
        "top|{label}|{}|{}",
        market.label(),
        coin.as_deref().unwrap_or("")
    );
    let store = Arc::clone(&s.store);
    get_or_fetch(&s.caches.positions, key, async move {
        blocking(move || {
            let list = top_in_market(
                &store.positions.read(),
                coin.as_deref(),
                market,
                side,
                MAX_TOP,
            );
            Arc::new(label_all(&store, list, |p| p.address))
        })
        .await
    })
    .await
}

#[derive(Debug, Serialize)]
struct OwnedSides {
    longs: Vec<Labeled<Position>>,
    shorts: Vec<Labeled<Position>>,
}

#[derive(Debug, Serialize)]
struct All {
    market: &'static str,
    coins: Ordered<Coin, OwnedSides>,
    updated: Millis,
}

#[derive(Debug, Deserialize)]
pub struct AllQuery {
    market: Option<String>,
}

/// `GET /api/positions/all.json?market=all`: per coin, top 50 per side.
pub async fn all(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<AllQuery>,
) -> ApiResult<Response> {
    let market = validate::market(q.market.as_deref())?;
    let store = Arc::clone(&s.store);
    let key = format!("pos_all|{}", market.label());
    let body = get_or_fetch(&s.caches.views, key, async move {
        blocking(move || {
            let raw: Vec<(Coin, Vec<Position>, Vec<Position>)> = {
                let book = store.positions.read();
                book.coins()
                    .into_iter()
                    .filter(|c| market.matches(c))
                    .map(|c| {
                        let longs = book.top(Some(&c), Side::Long, PER_COIN);
                        let shorts = book.top(Some(&c), Side::Short, PER_COIN);
                        (c, longs, shorts)
                    })
                    .collect()
            };
            let meta = crate::annotate::wallet_meta(
                &store,
                raw.iter()
                    .flat_map(|(_, l, s)| l.iter().chain(s.iter()).map(|p| p.address)),
            );
            let label = |v: Vec<Position>| -> Vec<Labeled<Position>> {
                v.into_iter()
                    .map(|p| {
                        let m = meta.get(&p.address);
                        Labeled::new(p, m)
                    })
                    .collect()
            };
            let coins = raw
                .into_iter()
                .map(|(c, l, s)| {
                    (
                        c,
                        OwnedSides {
                            longs: label(l),
                            shorts: label(s),
                        },
                    )
                })
                .collect();
            to_json(&All {
                market: market.label(),
                coins: Ordered(coins),
                updated: now_ms(),
            })
        })
        .await?
    })
    .await?;
    Ok(json_response(body))
}

#[derive(Debug, Deserialize)]
pub struct NearQuery {
    max_distance_pct: Option<f64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct NearPosition<'a> {
    #[serde(flatten)]
    position: &'a Labeled<Position>,
    distance_to_liq_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Near<'a> {
    max_distance_pct: f64,
    count: usize,
    /// Closest to liquidation first.
    data: Vec<NearPosition<'a>>,
    updated: Millis,
}

/// `GET /api/positions/near_liquidation.json?max_distance_pct=5&limit=100`.
pub async fn near_liquidation(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<NearQuery>,
) -> ApiResult<Response> {
    let max_pct = validate::pct("max_distance_pct", q.max_distance_pct, 5.0, 100.0)?;
    let limit = validate::limit(q.limit, 100, MAX_NEAR);
    let store = Arc::clone(&s.store);
    // One cached list (closest first, up to the largest limit and distance);
    // `max_distance_pct` and `limit` are applied after the cache.
    let all = get_or_fetch(&s.caches.positions, "near".to_owned(), async move {
        blocking(move || {
            let list = store.positions.read().near_liquidation(100.0, MAX_NEAR);
            Arc::new(label_all(&store, list, |p| p.address))
        })
        .await
    })
    .await?;
    let body = blocking(move || {
        let data: Vec<NearPosition<'_>> = all
            .iter()
            .filter_map(|p| {
                let d = p.item.distance_to_liq_pct()?;
                (d <= max_pct).then_some(NearPosition {
                    distance_to_liq_pct: Some(d),
                    position: p,
                })
            })
            .take(limit)
            .collect();
        to_json(&Near {
            max_distance_pct: max_pct,
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// Largest `limit` on `/api/positions/near_liquidation.json`.
const MAX_NEAR: usize = 1_000;

const KINDS: &[(&str, ChangeKind)] = &[
    ("opened", ChangeKind::Opened),
    ("increased", ChangeKind::Increased),
    ("reduced", ChangeKind::Reduced),
    ("closed", ChangeKind::Closed),
    ("flipped", ChangeKind::Flipped),
];

/// Tag names accepted by `tag=`.
pub const TAGS: &[(&str, Tags)] = &[
    ("whale", Tags::WHALE),
    ("watchlist", Tags::WATCHLIST),
    ("smart", Tags::SMART),
    ("dumb", Tags::DUMB),
    ("hlp", Tags::HLP),
    ("liquidator", Tags::LIQUIDATOR),
];

/// Largest `limit` on `/api/positions/changes.json`.
pub const MAX_CHANGES: usize = 5_000;

#[derive(Debug, Deserialize)]
pub struct ChangesQuery {
    coin: Option<String>,
    kind: Option<String>,
    min_usd: Option<f64>,
    tag: Option<String>,
    hours: Option<i64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Changes<'a> {
    hours: u32,
    /// Matches (before `limit`).
    count: usize,
    truncated: bool,
    /// Newest first.
    data: Vec<&'a Labeled<PositionChange>>,
    updated: Millis,
}

/// `GET /api/positions/changes.json?coin=&kind=&min_usd=&tag=&hours=24&limit=200`.
pub async fn changes(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<ChangesQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin_opt(&s.store, q.coin.as_deref())?;
    let kind: Option<ChangeKind> = match validate::non_empty(q.kind.as_deref()) {
        Some(k) => Some(validate::one_of(
            "kind",
            Some(k),
            ChangeKind::Opened,
            KINDS,
        )?),
        None => None,
    };
    let tag: Option<Tags> = match validate::non_empty(q.tag.as_deref()) {
        Some(t) => Some(validate::one_of("tag", Some(t), Tags::WHALE, TAGS)?),
        None => None,
    };
    let min_usd = validate::usd("min_usd", q.min_usd, 0.0)?;
    let hours = validate::int_in("hours", q.hours, 24, 1, 24)?;
    let limit = validate::limit(q.limit, 200, MAX_CHANGES);
    let store = Arc::clone(&s.store);
    // One cached copy of the whole ring; every parameter applies after it.
    let all = get_or_fetch(&s.caches.changes, "changes".to_owned(), async move {
        blocking(move || {
            let list: Vec<PositionChange> = {
                let ring = store.position_changes.read();
                ring.newest(ring.len()).cloned().collect()
            };
            Arc::new(label_all(&store, list, |c| c.address))
        })
        .await
    })
    .await?;
    let body = blocking(move || {
        let cutoff = now_ms() - i64::from(hours) * HOUR;
        let mut data = Vec::with_capacity(limit.min(1_024));
        let mut count = 0usize;
        for c in all.iter().filter(|c| {
            c.item.time >= cutoff
                && coin.as_ref().is_none_or(|x| *c.item.coin == **x)
                && kind.is_none_or(|k| c.item.kind == k)
                && tag.is_none_or(|t| c.tags.contains(t))
                && finite(c.item.delta_usd) >= min_usd
        }) {
            count += 1;
            if data.len() < limit {
                data.push(c);
            }
        }
        to_json(&Changes {
            hours,
            count,
            truncated: data.len() < count,
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// The whole retained (24 h) snapshot history of one symbol (or of every
/// symbol), labelled, newest first. One cache entry per symbol: `hours` and
/// the other filters apply after the cache.
async fn snapshot_list(
    s: &AppState,
    symbol: Option<Coin>,
) -> ApiResult<Arc<Vec<Labeled<NearLiqSnapshot>>>> {
    let key = format!("nearliq|{}", symbol.as_deref().unwrap_or(""));
    let store = Arc::clone(&s.store);
    get_or_fetch(&s.caches.snapshots, key, async move {
        blocking(move || {
            let list: Vec<NearLiqSnapshot> = {
                let ring = store.near_liq.read();
                ring.since(Millis::MIN)
                    .rev()
                    .filter(|x| symbol.as_ref().is_none_or(|c| *x.coin == **c))
                    .cloned()
                    .collect()
            };
            Arc::new(label_all(&store, list, |x| x.address))
        })
        .await
    })
    .await
}

/// Largest `limit` on `/api/position_snapshots`.
pub const MAX_SNAPSHOTS: usize = 5_000;

#[derive(Debug, Deserialize)]
pub struct SnapshotsQuery {
    symbol: Option<String>,
    hours: Option<i64>,
    side: Option<String>,
    min_distance_pct: Option<f64>,
    max_distance_pct: Option<f64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Snapshots<'a> {
    symbol: Option<Coin>,
    hours: u32,
    count: usize,
    truncated: bool,
    /// Newest first.
    data: Vec<&'a Labeled<NearLiqSnapshot>>,
    updated: Millis,
}

/// `GET /api/position_snapshots?symbol=&hours=24&side=&min_distance_pct=&max_distance_pct=&limit=1000`:
/// per-minute snapshots of tracked positions close to liquidation.
pub async fn snapshots(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<SnapshotsQuery>,
) -> ApiResult<Response> {
    let symbol = validate::coin_opt(&s.store, q.symbol.as_deref())?;
    let hours = validate::int_in("hours", q.hours, 24, 1, 24)?;
    let side: Option<Side> = match validate::non_empty(q.side.as_deref()) {
        Some(x) => Some(validate::one_of(
            "side",
            Some(x),
            Side::Long,
            &[("long", Side::Long), ("short", Side::Short)],
        )?),
        None => None,
    };
    let min_d = validate::float_in("min_distance_pct", q.min_distance_pct, 0.0, 0.0, 100.0)?;
    let max_d = validate::float_in("max_distance_pct", q.max_distance_pct, 100.0, 0.0, 100.0)?;
    if min_d > max_d {
        return Err(crate::error::ApiError::bad_request(
            "invalid_param",
            "min_distance_pct must not exceed max_distance_pct",
        ));
    }
    let limit = validate::limit(q.limit, 1_000, MAX_SNAPSHOTS);
    let all = snapshot_list(&s, symbol.clone()).await?;
    let body = blocking(move || {
        let cutoff = now_ms() - i64::from(hours) * HOUR;
        let mut data = Vec::with_capacity(limit.min(1_024));
        let mut count = 0usize;
        // Newest first, so the look-back ends the scan.
        for x in all
            .iter()
            .take_while(|x| x.item.time >= cutoff)
            .filter(|x| {
                side.is_none_or(|s| x.item.side == s)
                    && x.item.distance_pct >= min_d
                    && x.item.distance_pct <= max_d
            })
        {
            count += 1;
            if data.len() < limit {
                data.push(x);
            }
        }
        to_json(&Snapshots {
            symbol,
            hours,
            count,
            truncated: data.len() < count,
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}
