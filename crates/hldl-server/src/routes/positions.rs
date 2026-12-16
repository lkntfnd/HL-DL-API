//! Positions of tracked whale wallets.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{Coin, Millis, Position, Side, now_ms};
use serde::{Deserialize, Serialize};

use super::Ordered;
use crate::{
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

/// Positions per side on `/api/positions/all.json`.
pub const PER_COIN: usize = 50;

#[derive(Debug, Deserialize)]
pub struct TopQuery {
    coin: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Sides {
    /// Largest notional first.
    longs: Vec<Position>,
    shorts: Vec<Position>,
}

#[derive(Debug, Serialize)]
struct Top {
    coin: Option<Coin>,
    #[serde(flatten)]
    sides: Sides,
    updated: Millis,
}

/// `GET /api/positions.json?coin=&limit=50`: top longs and shorts.
pub async fn top(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<TopQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin_opt(&s.store, q.coin.as_deref())?;
    let limit = validate::limit(q.limit, 50, MAX_TOP);
    let longs = top_list(&s, coin.clone(), Side::Long).await?;
    let shorts = top_list(&s, coin.clone(), Side::Short).await?;
    let sides = Sides {
        longs: longs[..limit.min(longs.len())].to_vec(),
        shorts: shorts[..limit.min(shorts.len())].to_vec(),
    };
    Ok(json_response(to_json(&Top {
        coin,
        sides,
        updated: now_ms(),
    })?))
}

/// Largest `limit` on `/api/positions.json`.
const MAX_TOP: usize = 500;

/// Cached top `MAX_TOP` positions of one side and optional coin.
async fn top_list(s: &AppState, coin: Option<Coin>, side: Side) -> ApiResult<Arc<Vec<Position>>> {
    let label = match side {
        Side::Long => "long",
        Side::Short => "short",
    };
    let key = format!("top|{label}|{}", coin.as_deref().unwrap_or(""));
    let store = Arc::clone(&s.store);
    get_or_fetch(&s.caches.positions, key, async move {
        Ok(Arc::new(store.positions.read().top(
            coin.as_deref(),
            side,
            MAX_TOP,
        )))
    })
    .await
}

#[derive(Debug, Serialize)]
struct All {
    coins: Ordered<Coin, Sides>,
    updated: Millis,
}

/// `GET /api/positions/all.json`: per coin, top 50 per side.
pub async fn all(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "pos_all".to_owned(), async move {
        let coins = {
            let book = store.positions.read();
            book.coins()
                .into_iter()
                .map(|c| {
                    let sides = Sides {
                        longs: book.top(Some(&c), Side::Long, PER_COIN),
                        shorts: book.top(Some(&c), Side::Short, PER_COIN),
                    };
                    (c, sides)
                })
                .collect()
        };
        to_json(&All {
            coins: Ordered(coins),
            updated: now_ms(),
        })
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
struct NearPosition {
    #[serde(flatten)]
    position: Position,
    distance_to_liq_pct: Option<f64>,
}

#[derive(Debug, Serialize)]
struct Near {
    max_distance_pct: f64,
    count: usize,
    /// Closest to liquidation first.
    data: Vec<NearPosition>,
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
        Ok(Arc::new(
            store.positions.read().near_liquidation(100.0, MAX_NEAR),
        ))
    })
    .await?;
    let data: Vec<NearPosition> = all
        .iter()
        .filter_map(|p| {
            let d = p.distance_to_liq_pct()?;
            (d <= max_pct).then(|| NearPosition {
                distance_to_liq_pct: Some(d),
                position: p.clone(),
            })
        })
        .take(limit)
        .collect();
    Ok(json_response(to_json(&Near {
        max_distance_pct: max_pct,
        count: data.len(),
        data,
        updated: now_ms(),
    })?))
}

/// Largest `limit` on `/api/positions/near_liquidation.json`.
const MAX_NEAR: usize = 1_000;
