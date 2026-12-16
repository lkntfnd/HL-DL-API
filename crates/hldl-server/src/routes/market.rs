//! Prices, market contexts, order books and candles.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::{Extension, extract::State, response::Response};
use hldl_core::{AssetCtx, Coin, Millis, Store, now_ms};
use serde::{Deserialize, Serialize};

use hldl_sources::info::{CANDLES_ITEMS_PER_WEIGHT, W_LIGHT, W_STANDARD, items_weight};

use super::{Ordered, upfront_spent};
use crate::{
    app::AppState,
    auth::Identity,
    cache::{get_or_fetch, proxied},
    error::{ApiError, ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

/// Market data for one coin.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PriceRow {
    pub dex: Option<Arc<str>>,
    pub mid: Option<f64>,
    pub mark: Option<f64>,
    pub oracle: Option<f64>,
    /// Hourly funding rate as a fraction.
    pub funding: Option<f64>,
    /// In coin units.
    pub open_interest: Option<f64>,
    pub open_interest_usd: Option<f64>,
    pub volume_24h_usd: Option<f64>,
    pub max_leverage: Option<u32>,
    pub updated: Option<Millis>,
}

impl PriceRow {
    fn apply_ctx(&mut self, c: &AssetCtx) {
        self.dex = Some(Arc::clone(&c.dex));
        self.mark = Some(c.mark_px);
        self.oracle = Some(c.oracle_px);
        self.funding = Some(c.funding);
        self.open_interest = Some(c.open_interest);
        self.open_interest_usd = Some(c.open_interest_usd);
        self.volume_24h_usd = Some(c.day_volume_usd);
        self.max_leverage = Some(c.max_leverage);
        self.updated = Some(c.updated);
        if self.mid.is_none() {
            self.mid = c.mid_px;
        }
    }
}

/// Every coin known to the store (mids and contexts), sorted.
fn price_table(store: &Store, filter: impl Fn(&str) -> bool) -> BTreeMap<Coin, PriceRow> {
    let mut rows: BTreeMap<Coin, PriceRow> = BTreeMap::new();
    {
        let mids = store.mids.read();
        for (coin, mid) in mids.iter() {
            if validate::coin_syntax_ok(coin) && filter(coin) {
                rows.entry(Arc::clone(coin)).or_default().mid = Some(*mid);
            }
        }
    }
    {
        let ctxs = store.asset_ctxs.read();
        for (coin, ctx) in ctxs.iter() {
            if validate::coin_syntax_ok(coin) && filter(coin) {
                rows.entry(Arc::clone(coin)).or_default().apply_ctx(ctx);
            }
        }
    }
    rows
}

#[derive(Debug, Serialize)]
struct Prices {
    count: usize,
    data: Ordered<Coin, PriceRow>,
    updated: Millis,
}

async fn price_view(state: &AppState, key: &'static str, hip3_only: bool) -> ApiResult<Response> {
    let store = Arc::clone(&state.store);
    let body = get_or_fetch(&state.caches.views, key.to_owned(), async move {
        let rows = price_table(&store, |c| !hip3_only || c.contains(':'));
        to_json(&Prices {
            count: rows.len(),
            data: Ordered(rows.into_iter().collect()),
            updated: now_ms(),
        })
    })
    .await?;
    Ok(json_response(body))
}

/// `GET /api/prices`.
pub async fn prices(State(s): State<AppState>) -> ApiResult<Response> {
    price_view(&s, "prices", false).await
}

/// `GET /api/hip3/prices`: coins with a `dex:` prefix.
pub async fn hip3_prices(State(s): State<AppState>) -> ApiResult<Response> {
    price_view(&s, "hip3_prices", true).await
}

#[derive(Debug, Serialize)]
struct OnePrice {
    coin: Coin,
    #[serde(flatten)]
    row: PriceRow,
    updated_at: Millis,
}

/// `GET /api/price/{coin}`.
pub async fn price(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let mut row = PriceRow {
        mid: s.store.mids.read().get(&coin).copied(),
        ..PriceRow::default()
    };
    let ctx = s.store.asset_ctxs.read().get(&coin).cloned();
    if let Some(c) = ctx {
        row.apply_ctx(&c);
    }
    Ok(json_response(to_json(&OnePrice {
        coin,
        row,
        updated_at: now_ms(),
    })?))
}

#[derive(Debug, Serialize)]
struct Hip3Meta {
    total_symbols: usize,
    dexes: Vec<Arc<str>>,
    dex_summary: Ordered<Arc<str>, usize>,
    /// Sorted by coin.
    symbols: Vec<AssetCtx>,
    updated: Millis,
}

/// `GET /api/hip3/meta`: every HIP-3 (non-main dex) market.
pub async fn hip3_meta(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "hip3_meta".to_owned(), async move {
        let mut symbols: Vec<AssetCtx> = store
            .asset_ctxs
            .read()
            .values()
            .filter(|c| !c.dex.is_empty())
            .cloned()
            .collect();
        symbols.sort_by(|a, b| a.coin.cmp(&b.coin));
        let mut summary: BTreeMap<Arc<str>, usize> = BTreeMap::new();
        for c in &symbols {
            *summary.entry(Arc::clone(&c.dex)).or_default() += 1;
        }
        let dexes: BTreeSet<Arc<str>> = summary.keys().cloned().collect();
        to_json(&Hip3Meta {
            total_symbols: symbols.len(),
            dexes: dexes.into_iter().collect(),
            dex_summary: Ordered(summary.into_iter().collect()),
            symbols,
            updated: now_ms(),
        })
    })
    .await?;
    Ok(json_response(body))
}

/// `GET /api/orderbook/{coin}`: upstream `l2Book`, cached 1 s.
pub async fn orderbook(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(coin): ApiPath<String>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let info = Arc::clone(&s.info);
    let key = format!("ob|{coin}");
    let body = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.orderbook,
        key,
        W_LIGHT,
        move || async move {
            let r = info.l2_book(&coin).await;
            let spent = upfront_spent(&r, W_LIGHT);
            (r.map_err(ApiError::from), spent)
        },
    )
    .await?;
    Ok(json_response(body))
}

#[derive(Debug, Deserialize)]
pub struct CandleQuery {
    interval: Option<String>,
    start_time: Option<i64>,
    end_time: Option<i64>,
}

/// `GET /api/candles/{coin}?interval=1h&start_time=&end_time=`: upstream
/// `candleSnapshot`, cached 10 s. Defaults to the last 24 h; at most 5000 candles.
pub async fn candles(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<CandleQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let (interval, interval_ms) =
        validate::interval(validate::non_empty(q.interval.as_deref()).unwrap_or("1h"))?;
    let (start, end) = validate::candle_range(q.start_time, q.end_time, interval_ms, now_ms())?;
    let info = Arc::clone(&s.info);
    let key = candle_key(&coin, interval, start, end);
    let body = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.candles,
        key,
        W_STANDARD,
        move || async move {
            let r = info.candle_snapshot(&coin, interval, start, end).await;
            let mut spent = upfront_spent(&r, W_STANDARD);
            if let Ok(raw) = &r {
                let n = serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(raw)
                    .map_or(0, |v| v.len());
                spent = spent.saturating_add(items_weight(n, CANDLES_ITEMS_PER_WEIGHT));
            }
            (r.map_err(ApiError::from), spent)
        },
    )
    .await?;
    Ok(json_response(body))
}

/// Cache key of a candle request; `start`/`end` are already interval-aligned.
#[must_use]
pub fn candle_key(coin: &str, interval: &str, start: Millis, end: Millis) -> String {
    format!("candles|{coin}|{interval}|{start}|{end}")
}
