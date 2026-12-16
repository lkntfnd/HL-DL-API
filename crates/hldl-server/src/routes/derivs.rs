//! Open interest, funding, movers and the liquidation map.

use std::{collections::HashMap, sync::Arc};

use axum::{Extension, extract::State, response::Response};
use hldl_core::{Coin, FundingVenue, LiqLevel, Millis, OiChange, OiPoint, Store, Window, now_ms};
use hldl_sources::info::{FUNDING_ITEMS_PER_WEIGHT, W_STANDARD, items_weight};
use serde::{Deserialize, Serialize};

use super::{cached_rows, cached_view, finite, upfront_spent};
use crate::{
    app::AppState,
    auth::Identity,
    cache::proxied,
    error::{ApiError, ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

const HOUR: Millis = 3_600_000;
/// Hours per year, to annualise hourly funding.
const HOURS_PER_YEAR: f64 = 24.0 * 365.0;

// ---------------------------------------------------------------- open interest

/// Longest `hours` on `/api/open_interest/{coin}` (the retention).
pub const MAX_OI_HOURS: u32 = 48;
/// Largest `limit` on `/api/open_interest/changes.json`.
pub const MAX_OI_CHANGES: usize = 1_000;

#[derive(Debug, Deserialize)]
pub struct HoursQuery {
    hours: Option<i64>,
}

#[derive(Debug, Serialize)]
struct OiSeries {
    coin: Coin,
    hours: u32,
    count: usize,
    /// At most one point per minute, oldest first.
    points: Vec<OiPoint>,
    updated: Millis,
}

/// `GET /api/open_interest/{coin}?hours=24` (1..=48).
pub async fn oi_series(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<HoursQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let hours = validate::int_in("hours", q.hours, 24, 1, MAX_OI_HOURS)?;
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("oi|{coin}|{hours}"), move || {
        let now = now_ms();
        let points = store
            .oi
            .read()
            .series(&coin, now - i64::from(hours) * HOUR, now);
        to_json(&OiSeries {
            coin,
            hours,
            count: points.len(),
            points,
            updated: now,
        })
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct WindowLimitQuery {
    window: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct OiChanges<'a> {
    window: Window,
    count: usize,
    /// Largest `|change_usd|` first.
    data: &'a [serde_json::Value],
    updated: Millis,
}

fn window_or(raw: Option<&str>, default: Window) -> ApiResult<Window> {
    match validate::non_empty(raw) {
        Some(w) => validate::window(w, Window::IMBALANCE),
        None => Ok(default),
    }
}

/// `GET /api/open_interest/changes.json?window=1h&limit=100`.
pub async fn oi_changes(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<WindowLimitQuery>,
) -> ApiResult<Response> {
    let window = window_or(q.window.as_deref(), Window::H1)?;
    let limit = validate::limit(q.limit, 100, MAX_OI_CHANGES);
    let store = Arc::clone(&s.store);
    let rows = cached_rows(&s, format!("oi_changes|{}", window.label()), move || {
        store.oi.read().changes(window, now_ms())
    })
    .await?;
    let data = &rows[..limit.min(rows.len())];
    Ok(json_response(to_json(&OiChanges {
        window,
        count: data.len(),
        data,
        updated: now_ms(),
    })?))
}

// ---------------------------------------------------------------- funding

/// Funding of one coin.
#[derive(Clone, Debug, Serialize)]
pub struct FundingRow {
    pub coin: Coin,
    pub dex: Option<Arc<str>>,
    /// Current Hyperliquid hourly funding rate (fraction), from the market context.
    pub funding_hourly: Option<f64>,
    /// `funding_hourly` x 8760 x 100.
    pub funding_annualized_pct: Option<f64>,
    /// Predicted funding per venue, normalised to an hourly rate.
    pub predicted: Vec<FundingVenue>,
    pub predicted_updated: Option<Millis>,
    /// Time of the market context.
    pub updated: Option<Millis>,
}

fn funding_row(store: &Store, coin: &Coin) -> FundingRow {
    let ctx = store.asset_ctxs.read().get(coin).cloned();
    let pred = store.funding.read().get(coin).cloned();
    let hourly = ctx.as_ref().map(|c| c.funding).filter(|f| f.is_finite());
    FundingRow {
        coin: Arc::clone(coin),
        dex: ctx.as_ref().map(|c| Arc::clone(&c.dex)),
        funding_hourly: hourly,
        funding_annualized_pct: hourly.map(|f| f * HOURS_PER_YEAR * 100.0),
        predicted_updated: pred.as_ref().map(|p| p.updated),
        predicted: pred.map(|p| p.venues).unwrap_or_default(),
        updated: ctx.map(|c| c.updated),
    }
}

/// Every coin with a market context, with its predicted funding.
#[must_use]
pub fn funding_rows(store: &Store) -> Vec<FundingRow> {
    let ctxs: Vec<(Coin, Arc<str>, f64, Millis)> = store
        .asset_ctxs
        .read()
        .values()
        .filter(|c| validate::coin_syntax_ok(&c.coin))
        .map(|c| {
            (
                Arc::clone(&c.coin),
                Arc::clone(&c.dex),
                c.funding,
                c.updated,
            )
        })
        .collect();
    let mut predicted: HashMap<Coin, (Vec<FundingVenue>, Millis)> = {
        let f = store.funding.read();
        ctxs.iter()
            .filter_map(|(c, ..)| {
                f.get(c)
                    .map(|p| (Arc::clone(c), (p.venues.clone(), p.updated)))
            })
            .collect()
    };
    ctxs.into_iter()
        .map(|(coin, dex, funding, updated)| {
            let hourly = funding.is_finite().then_some(funding);
            let pred = predicted.remove(&coin);
            FundingRow {
                funding_hourly: hourly,
                funding_annualized_pct: hourly.map(|f| f * HOURS_PER_YEAR * 100.0),
                predicted_updated: pred.as_ref().map(|p| p.1),
                predicted: pred.map(|p| p.0).unwrap_or_default(),
                updated: Some(updated),
                dex: Some(dex),
                coin,
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FundingSort {
    Rate,
    Abs,
}

#[derive(Debug, Deserialize)]
pub struct FundingQuery {
    sort: Option<String>,
}

#[derive(Debug, Serialize)]
struct FundingList {
    sort: &'static str,
    count: usize,
    data: Vec<FundingRow>,
    updated: Millis,
}

/// `GET /api/funding.json?sort=rate|abs`.
pub async fn funding(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<FundingQuery>,
) -> ApiResult<Response> {
    let sort = validate::one_of(
        "sort",
        q.sort.as_deref(),
        FundingSort::Rate,
        &[("rate", FundingSort::Rate), ("abs", FundingSort::Abs)],
    )?;
    let label = match sort {
        FundingSort::Rate => "rate",
        FundingSort::Abs => "abs",
    };
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("funding|{label}"), move || {
        let mut data = funding_rows(&store);
        let key = |r: &FundingRow| {
            let f = r.funding_hourly.unwrap_or(0.0);
            if sort == FundingSort::Abs { f.abs() } else { f }
        };
        data.sort_by(|a, b| key(b).total_cmp(&key(a)).then_with(|| a.coin.cmp(&b.coin)));
        to_json(&FundingList {
            sort: label,
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await
}

/// `GET /api/funding/{coin}`.
pub async fn funding_coin(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("funding_coin|{coin}"), move || {
        to_json(&funding_row(&store, &coin))
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct RangeQuery {
    start_time: Option<i64>,
    end_time: Option<i64>,
}

/// `GET /api/funding/history/{coin}?start_time=&end_time=`: upstream
/// `fundingHistory`, returned unchanged. Default the last 7 days, at most
/// 30 days; cached 60 s on the hour-rounded range.
pub async fn funding_history(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<RangeQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let (start, end) = validate::funding_range(q.start_time, q.end_time, now_ms())?;
    let info = Arc::clone(&s.info);
    let key = format!("fhist|{coin}|{start}|{end}");
    let body = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.funding_history,
        key,
        W_STANDARD,
        move || async move {
            let r = info.funding_history(&coin, start, end).await;
            let mut spent = upfront_spent(&r, W_STANDARD);
            if let Ok(raw) = &r {
                let n = serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(raw)
                    .map_or(0, |v| v.len());
                spent = spent.saturating_add(items_weight(n, FUNDING_ITEMS_PER_WEIGHT));
            }
            (r.map_err(ApiError::from), spent)
        },
    )
    .await?;
    Ok(json_response(body))
}

// ---------------------------------------------------------------- movers

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverBy {
    Change,
    Volume,
    OiChange,
    Funding,
}

impl MoverBy {
    pub const OPTIONS: &'static [(&'static str, MoverBy)] = &[
        ("change", Self::Change),
        ("volume", Self::Volume),
        ("oi_change", Self::OiChange),
        ("funding", Self::Funding),
    ];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Change => "change",
            Self::Volume => "volume",
            Self::OiChange => "oi_change",
            Self::Funding => "funding",
        }
    }
}

/// Largest `limit` on `/api/movers.json` (per side).
pub const MAX_MOVERS: usize = 100;

#[derive(Clone, Debug, Serialize)]
pub struct MoverRow {
    pub coin: Coin,
    /// The ranked quantity (see `by`).
    pub value: f64,
    pub mark: Option<f64>,
}

/// Rows for `by` over `window`, highest value first.
#[must_use]
pub fn mover_rows(store: &Store, by: MoverBy, window: Window, now: Millis) -> Vec<MoverRow> {
    let marks: HashMap<Coin, f64> = {
        let mut m: HashMap<Coin, f64> = store
            .mids
            .read()
            .iter()
            .map(|(c, p)| (Arc::clone(c), *p))
            .collect();
        for (c, ctx) in store.asset_ctxs.read().iter() {
            if ctx.mark_px.is_finite() && ctx.mark_px > 0.0 {
                m.insert(Arc::clone(c), ctx.mark_px);
            }
        }
        m
    };
    let from_ctx = |f: &dyn Fn(&hldl_core::AssetCtx) -> Option<f64>| -> Vec<(Coin, f64)> {
        store
            .asset_ctxs
            .read()
            .values()
            .filter_map(|c| f(c).map(|v| (Arc::clone(&c.coin), v)))
            .collect()
    };
    let oi = |pick: fn(&OiChange) -> f64| -> Vec<(Coin, f64)> {
        store
            .oi
            .read()
            .changes(window, now)
            .into_iter()
            .map(|c| (Arc::clone(&c.coin), pick(&c)))
            .collect()
    };
    let raw: Vec<(Coin, f64)> = match (by, window) {
        (MoverBy::Change, Window::H24) => from_ctx(&|c| match c.prev_day_px {
            Some(p) if p > 0.0 => Some((c.mark_px - p) / p * 100.0),
            _ => None,
        }),
        (MoverBy::Change, _) => oi(|c| c.price_change_pct),
        (MoverBy::Volume, Window::H24) => from_ctx(&|c| Some(c.day_volume_usd)),
        (MoverBy::Volume, w) => {
            let bars = store.bars.read();
            bars.coins()
                .into_iter()
                .map(|c| {
                    let v: f64 = bars
                        .bars(&c, 1, now - w.as_ms(), now, usize::MAX)
                        .iter()
                        .map(|b| finite(b.volume_usd))
                        .sum();
                    (c, v)
                })
                .collect()
        }
        (MoverBy::OiChange, _) => oi(|c| c.change_pct),
        (MoverBy::Funding, _) => from_ctx(&|c| Some(c.funding)),
    };
    let mut rows: Vec<MoverRow> = raw
        .into_iter()
        .filter(|(c, v)| v.is_finite() && validate::coin_syntax_ok(c))
        .map(|(coin, value)| MoverRow {
            mark: marks.get(&coin).copied(),
            coin,
            value,
        })
        .collect();
    rows.sort_by(|a, b| {
        b.value
            .total_cmp(&a.value)
            .then_with(|| a.coin.cmp(&b.coin))
    });
    rows
}

#[derive(Debug, Deserialize)]
pub struct MoversQuery {
    by: Option<String>,
    window: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Movers<'a> {
    by: &'static str,
    window: Window,
    /// Highest values first.
    gainers: Vec<&'a serde_json::Value>,
    /// Lowest values first.
    losers: Vec<&'a serde_json::Value>,
    updated: Millis,
}

fn row_value(v: &serde_json::Value) -> f64 {
    v.get("value")
        .and_then(serde_json::Value::as_f64)
        .unwrap_or(0.0)
}

/// `GET /api/movers.json?by=change&window=1h&limit=20`.
pub async fn movers(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<MoversQuery>,
) -> ApiResult<Response> {
    let by = validate::one_of("by", q.by.as_deref(), MoverBy::Change, MoverBy::OPTIONS)?;
    let window = window_or(q.window.as_deref(), Window::H1)?;
    let limit = validate::limit(q.limit, 20, MAX_MOVERS);
    let store = Arc::clone(&s.store);
    let key = format!("movers|{}|{}", by.label(), window.label());
    let rows = cached_rows(&s, key, move || mover_rows(&store, by, window, now_ms())).await?;
    // Volume is never negative: its losers are the lowest volumes.
    let signed = by != MoverBy::Volume;
    let gainers: Vec<&serde_json::Value> = rows
        .iter()
        .filter(|r| !signed || row_value(r) > 0.0)
        .take(limit)
        .collect();
    let losers: Vec<&serde_json::Value> = rows
        .iter()
        .rev()
        .filter(|r| !signed || row_value(r) < 0.0)
        .take(limit)
        .collect();
    Ok(json_response(to_json(&Movers {
        by: by.label(),
        window,
        gainers,
        losers,
        updated: now_ms(),
    })?))
}

// ---------------------------------------------------------------- liquidation map

#[derive(Debug, Deserialize)]
pub struct LevelsQuery {
    band_pct: Option<f64>,
    range_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Levels {
    coin: Coin,
    mark_px: f64,
    band_pct: f64,
    range_pct: f64,
    total_long_usd: f64,
    total_short_usd: f64,
    positions: u64,
    /// Price ascending; empty bands are left out.
    levels: Vec<LiqLevel>,
    updated: Millis,
}

/// `GET /api/liquidation_levels/{coin}?band_pct=0.5&range_pct=20`: tracked
/// liquidation prices grouped into price bands around the mark.
pub async fn liquidation_levels(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<LevelsQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let band = validate::float_in("band_pct", q.band_pct, 0.5, 0.05, 5.0)?;
    let range = validate::float_in("range_pct", q.range_pct, 20.0, 1.0, 50.0)?;
    // Normalised for the cache key: band to 0.05 steps, range to whole percent.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let band_steps = (band / 0.05).round().clamp(1.0, 100.0) as u32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let range_whole = range.round().clamp(1.0, 50.0) as u32;
    let mark = {
        let mid = s.store.mids.read().get(&coin).copied();
        let ctx = s.store.asset_ctxs.read().get(&coin).map(|c| c.mark_px);
        mid.into_iter()
            .chain(ctx)
            .find(|p| p.is_finite() && *p > 0.0)
            .ok_or_else(|| ApiError::not_found("no_price", "no price is known for this coin yet"))?
    };
    let store = Arc::clone(&s.store);
    let key = format!("liqlvl|{coin}|{band_steps}|{range_whole}");
    let band_pct = f64::from(band_steps) * 0.05;
    let range_pct = f64::from(range_whole);
    cached_view(&s, key, move || {
        let levels = store
            .positions
            .read()
            .liquidation_levels(&coin, mark, band_pct, range_pct);
        let (mut long, mut short, mut n) = (0.0, 0.0, 0u64);
        for l in &levels {
            long += finite(l.long_usd);
            short += finite(l.short_usd);
            n += u64::from(l.positions);
        }
        to_json(&Levels {
            coin,
            mark_px: mark,
            band_pct,
            range_pct,
            total_long_usd: long,
            total_short_usd: short,
            positions: n,
            levels,
            updated: now_ms(),
        })
    })
    .await
}
