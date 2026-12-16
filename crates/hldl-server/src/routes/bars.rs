//! Trade-derived bars, the coin universe and the latest mids.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

use axum::{extract::State, response::Response};
use hldl_core::{Bar, Coin, Millis, Store, now_ms};
use serde::{Deserialize, Serialize};

use super::{Ordered, blocking, cached_view};
use crate::{
    app::AppState,
    cache::get_or_fetch,
    error::{ApiError, ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

const MIN: Millis = 60_000;
const HOUR: Millis = 60 * MIN;

/// Largest `limit` on bar endpoints (two days of 1-minute bars).
pub const MAX_BARS: usize = 2_880;
/// Default `limit` on bar endpoints.
pub const DEFAULT_BARS: usize = 500;

#[derive(Debug, Deserialize)]
pub struct BarsQuery {
    symbols: Option<String>,
    interval: Option<String>,
    start_time: Option<i64>,
    end_time: Option<i64>,
    limit: Option<i64>,
}

/// Validated bar request parameters.
#[derive(Clone, Copy, Debug)]
struct BarParams {
    interval: &'static str,
    interval_min: u32,
    start: Millis,
    end: Millis,
    limit: usize,
}

fn bar_params(q: &BarsQuery) -> ApiResult<BarParams> {
    let (interval, interval_min) =
        validate::bar_interval(validate::non_empty(q.interval.as_deref()).unwrap_or("1m"))?;
    let step = i64::from(interval_min) * MIN;
    let (start, end) = validate::candle_range(q.start_time, q.end_time, step, now_ms())?;
    Ok(BarParams {
        interval,
        interval_min,
        start,
        end,
        limit: validate::limit(q.limit, DEFAULT_BARS, MAX_BARS),
    })
}

/// Cached bars of one coin (at most `MAX_BARS`, oldest first).
async fn coin_bars(s: &AppState, coin: Coin, p: BarParams) -> ApiResult<Arc<Vec<Bar>>> {
    let key = format!("bars|{coin}|{}|{}|{}", p.interval, p.start, p.end);
    let store = Arc::clone(&s.store);
    get_or_fetch(&s.caches.bars, key, async move {
        blocking(move || {
            Arc::new(
                store
                    .bars
                    .read()
                    .bars(&coin, p.interval_min, p.start, p.end, MAX_BARS),
            )
        })
        .await
    })
    .await
}

/// The newest `limit` bars, oldest first.
fn newest(bars: &[Bar], limit: usize) -> &[Bar] {
    &bars[bars.len().saturating_sub(limit)..]
}

#[derive(Debug, Serialize)]
struct MultiBars<'a> {
    interval: &'static str,
    start_time: Millis,
    end_time: Millis,
    /// Per symbol in request order; bars oldest first.
    data: Ordered<Coin, &'a [Bar]>,
    updated: Millis,
}

/// `GET /api/bars?symbols=BTC,ETH&interval=1m&start_time=&end_time=&limit=500`.
pub async fn bars(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<BarsQuery>,
) -> ApiResult<Response> {
    let coins = validate::coin_list(&s.store, q.symbols.as_deref(), validate::MAX_SYMBOLS)?
        .ok_or_else(|| ApiError::bad_request("invalid_param", "symbols is required"))?;
    let p = bar_params(&q)?;
    let mut lists = Vec::with_capacity(coins.len());
    for c in coins {
        let list = coin_bars(&s, Arc::clone(&c), p).await?;
        lists.push((c, list));
    }
    let body = blocking(move || {
        let data = lists
            .iter()
            .map(|(c, l)| (Arc::clone(c), newest(l, p.limit)))
            .collect();
        to_json(&MultiBars {
            interval: p.interval,
            start_time: p.start,
            end_time: p.end,
            data: Ordered(data),
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

#[derive(Debug, Serialize)]
struct OneBars<'a> {
    coin: Coin,
    interval: &'static str,
    start_time: Millis,
    end_time: Millis,
    count: usize,
    /// Oldest first.
    data: &'a [Bar],
    updated: Millis,
}

/// `GET /api/bars/{coin}?interval=1m&start_time=&end_time=&limit=500`.
pub async fn coin(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<BarsQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let p = bar_params(&q)?;
    let list = coin_bars(&s, Arc::clone(&coin), p).await?;
    let body = blocking(move || {
        let data = newest(&list, p.limit);
        to_json(&OneBars {
            coin,
            interval: p.interval,
            start_time: p.start,
            end_time: p.end,
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// One coin of the universe.
#[derive(Clone, Debug, Default, Serialize)]
pub struct UniverseRow {
    /// Perp dex; empty for the main dex.
    pub dex: Arc<str>,
    pub max_leverage: Option<u32>,
    /// Trade-derived bars exist.
    pub has_bars: bool,
    /// Open-interest samples exist for the last hour.
    pub has_oi_history: bool,
    /// Mark price from the market context, else the mid.
    pub mark: Option<f64>,
    pub mid: Option<f64>,
    /// Change of `mark` against the price 24 hours ago, in percent.
    pub change_24h_pct: Option<f64>,
}

/// Every coin known from mids or market contexts, sorted.
#[must_use]
pub fn universe(store: &Store, now: Millis) -> BTreeMap<Coin, UniverseRow> {
    let mut rows: BTreeMap<Coin, UniverseRow> = BTreeMap::new();
    {
        let mids = store.mids.read();
        for (c, mid) in mids.iter().filter(|(c, _)| validate::coin_syntax_ok(c)) {
            let row = rows.entry(Arc::clone(c)).or_default();
            row.mid = Some(*mid);
            row.mark = Some(*mid);
            row.dex = Arc::from(c.split_once(':').map_or("", |(d, _)| d));
        }
    }
    {
        let ctxs = store.asset_ctxs.read();
        for (c, ctx) in ctxs.iter().filter(|(c, _)| validate::coin_syntax_ok(c)) {
            let row = rows.entry(Arc::clone(c)).or_default();
            row.dex = Arc::clone(&ctx.dex);
            row.max_leverage = Some(ctx.max_leverage);
            if ctx.mark_px.is_finite() && ctx.mark_px > 0.0 {
                row.mark = Some(ctx.mark_px);
            }
            row.change_24h_pct = match (row.mark, ctx.prev_day_px) {
                (Some(m), Some(p)) if p.is_finite() && p > 0.0 => Some((m - p) / p * 100.0),
                _ => None,
            };
        }
    }
    let with_bars: HashSet<Coin> = store.bars.read().coins().into_iter().collect();
    {
        let oi = store.oi.read();
        for (c, row) in &mut rows {
            row.has_bars = with_bars.contains(c);
            row.has_oi_history = !oi.series(c, now - HOUR, now).is_empty();
        }
    }
    rows
}

#[derive(Debug, Serialize)]
struct Universe {
    count: usize,
    data: Ordered<Coin, UniverseRow>,
    updated: Millis,
}

/// `GET /api/universe`.
pub async fn universe_view(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, "universe".to_owned(), move || {
        let now = now_ms();
        let rows = universe(&store, now);
        to_json(&Universe {
            count: rows.len(),
            data: Ordered(rows.into_iter().collect()),
            updated: now,
        })
    })
    .await
}

#[derive(Debug, Serialize)]
struct Ticks {
    count: usize,
    /// When the mids were read.
    time: Millis,
    mids: Ordered<Coin, f64>,
}

/// `GET /api/ticks/latest`: every mid price.
pub async fn ticks_latest(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, "ticks_latest".to_owned(), move || {
        let time = now_ms();
        let mids: BTreeMap<Coin, f64> = store
            .mids
            .read()
            .iter()
            .filter(|(c, _)| validate::coin_syntax_ok(c))
            .map(|(c, p)| (Arc::clone(c), *p))
            .collect();
        to_json(&Ticks {
            count: mids.len(),
            time,
            mids: Ordered(mids.into_iter().collect()),
        })
    })
    .await
}
