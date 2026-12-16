//! Recent trades, large and whale trades, and the whale wallet registry.

use std::{fmt::Write as _, sync::Arc};

use axum::{
    extract::State,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use hldl_core::{Millis, RingWindow, Trade, WhaleInfo, now_ms};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use super::blocking;
use crate::{
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

/// Size of `/api/trades.json`.
pub const RECENT_TRADES: usize = 500;

#[derive(Debug, Serialize)]
struct TradeList<'a> {
    count: usize,
    /// Newest first.
    data: &'a [Trade],
    updated: Millis,
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    coin: Option<String>,
    limit: Option<i64>,
}

fn newest(ring: &RwLock<RingWindow<Trade>>, coin: Option<&str>, limit: usize) -> Vec<Trade> {
    let ring = ring.read();
    match coin {
        None => ring.newest(limit).cloned().collect(),
        Some(c) => ring
            .newest(ring.len())
            .filter(|t| *t.coin == *c)
            .take(limit)
            .cloned()
            .collect(),
    }
}

/// Largest `limit` on trade lists.
pub const MAX_LIMIT: usize = 5_000;

async fn trade_view(
    state: &AppState,
    name: &'static str,
    pick: fn(&hldl_core::Store) -> &RwLock<RingWindow<Trade>>,
    q: LimitQuery,
    default_limit: usize,
) -> ApiResult<Response> {
    let coin = validate::coin_opt(&state.store, q.coin.as_deref())?;
    let limit = validate::limit(q.limit, default_limit, MAX_LIMIT);
    // One entry per ring and coin; `limit` is applied after the cache.
    let key = format!("{name}|{}", coin.as_deref().unwrap_or(""));
    let store = Arc::clone(&state.store);
    let all = get_or_fetch(&state.caches.trades, key, async move {
        blocking(move || Arc::new(newest(pick(&store), coin.as_deref(), MAX_LIMIT))).await
    })
    .await?;
    let body = blocking(move || {
        let data = &all[..limit.min(all.len())];
        to_json(&TradeList {
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// `GET /api/trades.json`: the latest 500 trades (optional `coin`, `limit`).
pub async fn recent(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "trades", |st| &st.trades, q, RECENT_TRADES).await
}

/// `GET /api/large_trades.json`.
pub async fn large(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "large", |st| &st.large_trades, q, 500).await
}

/// `GET /api/whales.json`: whale-sized trades.
pub async fn whales(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "whales", |st| &st.whale_trades, q, 500).await
}

/// `GET /api/whale_addresses.txt`: one address per line, by volume.
pub async fn whale_addresses(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "whale_addresses".to_owned(), async move {
        let list = store.whales.read().list();
        let mut out = String::with_capacity(list.len() * 43);
        for w in &list {
            let _ = writeln!(out, "{}", w.address);
        }
        Ok(bytes::Bytes::from(out))
    })
    .await?;
    Ok((
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )],
        body,
    )
        .into_response())
}

#[derive(Debug, Serialize)]
struct WalletList {
    count: usize,
    /// By `volume_usd`, descending.
    data: Vec<WhaleInfo>,
    updated: Millis,
}

/// `GET /api/whales/wallets.json`: the whale registry.
pub async fn whale_wallets(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "whale_wallets".to_owned(), async move {
        let data = store.whales.read().list();
        to_json(&WalletList {
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await?;
    Ok(json_response(body))
}
