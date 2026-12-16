//! Polymarket whale fills and leaderboard.

use std::sync::Arc;

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use hldl_core::{Millis, PolyTrade, PolyTrader, now_ms};
use serde::{Deserialize, Serialize};

use super::{
    blocking,
    health::{PublicFeed, feed_is_healthy},
};
use crate::{
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

#[derive(Debug, Deserialize)]
pub struct WhalesQuery {
    min_usd: Option<f64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Whales<'a> {
    min_usd: f64,
    count: usize,
    /// Newest first.
    data: Vec<&'a PolyTrade>,
    updated: Millis,
}

/// `GET /api/poly/whales?min_usd=1000&limit=200`.
pub async fn whales(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<WhalesQuery>,
) -> ApiResult<Response> {
    let min_usd = validate::usd("min_usd", q.min_usd, 1_000.0)?;
    let limit = validate::limit(q.limit, 200, 1_000);
    let store = Arc::clone(&s.store);
    // One cached copy; `min_usd` and `limit` are applied after the cache.
    let all = get_or_fetch(&s.caches.poly, "poly".to_owned(), async move {
        blocking(move || {
            let ring = store.poly_trades.read();
            Arc::new(ring.newest(ring.len()).cloned().collect::<Vec<_>>())
        })
        .await
    })
    .await?;
    let body = blocking(move || {
        let data: Vec<&PolyTrade> = all
            .iter()
            .filter(|t| t.usd >= min_usd)
            .take(limit)
            .collect();
        to_json(&Whales {
            min_usd,
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

#[derive(Debug, Serialize)]
struct Leaders {
    count: usize,
    data: Vec<PolyTrader>,
    updated: Millis,
}

/// `GET /api/poly/profitable-traders`.
pub async fn profitable_traders(State(s): State<AppState>) -> ApiResult<Response> {
    let data = s.store.poly_leaders.read().clone();
    Ok(json_response(to_json(&Leaders {
        count: data.len(),
        data,
        updated: now_ms(),
    })?))
}

#[derive(Debug, Serialize)]
struct PolyHealth {
    status: &'static str,
    feeds: Vec<PublicFeed>,
    whale_trades: usize,
    leaders: usize,
}

/// `GET /api/poly/health` (public).
pub async fn health(State(s): State<AppState>) -> Response {
    let now = now_ms();
    let feeds: Vec<PublicFeed> = s
        .store
        .feeds
        .snapshot()
        .into_iter()
        .filter(|f| f.name.starts_with("poly"))
        .map(PublicFeed::from)
        .collect();
    let healthy = feeds
        .iter()
        .all(|f| feed_is_healthy(f, now, s.store.started));
    let status = if !s.cfg.sources.polymarket {
        "disabled"
    } else if healthy {
        "ok"
    } else {
        "degraded"
    };
    let whale_trades = s.store.poly_trades.read().len();
    let leaders = s.store.poly_leaders.read().len();
    Json(PolyHealth {
        status,
        feeds,
        whale_trades,
        leaders,
    })
    .into_response()
}
