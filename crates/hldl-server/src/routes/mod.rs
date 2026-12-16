//! HTTP handlers grouped by area.

pub mod alerts;
pub mod bars;
pub mod derivs;
pub mod flow;
pub mod health;
pub mod hlp;
pub mod liquidations;
pub mod market;
pub mod poly;
pub mod positions;
pub mod smart;
pub mod stream;
pub mod trades;
pub mod wallet;

use axum::{Router, routing::get};
use serde::{Serialize, Serializer, ser::SerializeMap};

use crate::{
    app::AppState,
    error::{ApiError, ApiResult},
};

/// Every authenticated route. Auth and rate limiting are added by the caller.
pub fn api_routes() -> Router<AppState> {
    Router::new()
        // Liquidations
        .route("/api/liquidations/stats.json", get(liquidations::hl_stats))
        .route("/api/liquidations/{file}", get(liquidations::hl_list))
        .route(
            "/api/all_liquidations/stats.json",
            get(liquidations::all_stats),
        )
        .route(
            "/api/all_liquidations/totals.json",
            get(liquidations::totals),
        )
        .route("/api/all_liquidations/{file}", get(liquidations::all_list))
        .route(
            "/api/binance_liquidations/{file}",
            get(liquidations::binance_list),
        )
        .route(
            "/api/bybit_liquidations/{file}",
            get(liquidations::bybit_list),
        )
        .route("/api/okx_liquidations/{file}", get(liquidations::okx_list))
        // Trades and whales
        .route("/api/trades.json", get(trades::recent))
        .route("/api/large_trades.json", get(trades::large))
        .route("/api/whales.json", get(trades::whales))
        .route("/api/whale_addresses.txt", get(trades::whale_addresses))
        .route("/api/whales/wallets.json", get(trades::whale_wallets))
        .route("/api/buyers.json", get(trades::buyers))
        // Order flow
        .route("/api/orderflow.json", get(flow::orderflow))
        .route("/api/imbalance/{file}", get(flow::imbalance))
        .route("/api/cvd/{coin}", get(flow::cvd))
        // Tracked positions
        .route("/api/positions.json", get(positions::top))
        .route("/api/positions/all.json", get(positions::all))
        .route(
            "/api/positions/near_liquidation.json",
            get(positions::near_liquidation),
        )
        .route("/api/positions/changes.json", get(positions::changes))
        .route("/api/position_snapshots", get(positions::snapshots))
        .route(
            "/api/liquidation_levels/{coin}",
            get(derivs::liquidation_levels),
        )
        // HLP
        .route("/api/hlp/positions", get(hlp::positions))
        .route("/api/hlp/deltas", get(hlp::deltas))
        .route("/api/hlp/flips", get(hlp::flips))
        .route("/api/hlp/sentiment", get(hlp::sentiment))
        .route("/api/hlp/liquidators/status", get(hlp::liquidators_status))
        // Smart money
        .route("/api/smart_money/rankings.json", get(smart::rankings))
        .route("/api/smart_money/leaderboard.json", get(smart::leaderboard))
        .route("/api/smart_money/signals_10m.json", get(smart::signals_10m))
        .route("/api/smart_money/signals_1h.json", get(smart::signals_1h))
        .route("/api/smart_money/signals_24h.json", get(smart::signals_24h))
        // Market
        .route("/api/prices", get(market::prices))
        .route("/api/price/{coin}", get(market::price))
        .route("/api/orderbook/{coin}", get(market::orderbook))
        .route("/api/candles/{coin}", get(market::candles))
        .route("/api/hip3/meta", get(market::hip3_meta))
        .route("/api/hip3/prices", get(market::hip3_prices))
        .route("/api/bars", get(bars::bars))
        .route("/api/bars/{coin}", get(bars::coin))
        .route("/api/universe", get(bars::universe_view))
        .route("/api/ticks/latest", get(bars::ticks_latest))
        // Open interest, funding, movers
        .route("/api/open_interest/changes.json", get(derivs::oi_changes))
        .route("/api/open_interest/{coin}", get(derivs::oi_series))
        .route("/api/funding.json", get(derivs::funding))
        .route("/api/funding/{coin}", get(derivs::funding_coin))
        .route("/api/funding/history/{coin}", get(derivs::funding_history))
        .route("/api/movers.json", get(derivs::movers))
        // Wallet proxy
        .route("/api/account/{address}", get(wallet::clearinghouse))
        .route(
            "/api/hl/clearinghouse/{address}",
            get(wallet::clearinghouse),
        )
        .route("/api/hl/open_orders/{address}", get(wallet::open_orders))
        .route("/api/user/{address}/positions", get(wallet::positions))
        .route("/api/user/{address}/fills", get(wallet::fills))
        .route("/api/user/{address}/flow", get(wallet::flow))
        // Polymarket
        .route("/api/poly/whales", get(poly::whales))
        .route(
            "/api/poly/profitable-traders",
            get(poly::profitable_traders),
        )
        // Alerts
        .route("/api/alerts/rules.json", get(alerts::rules))
        .route("/api/alerts/recent.json", get(alerts::recent))
        .route("/api/alerts/stats.json", get(alerts::stats))
        // Live stream
        .route("/api/stream", get(stream::stream))
        // Server status (authenticated counterpart of /health)
        .route("/api/status.json", get(health::status))
}

/// A JSON object that keeps insertion order.
#[derive(Debug)]
pub struct Ordered<K, V>(pub Vec<(K, V)>);

impl<K: Serialize, V: Serialize> Serialize for Ordered<K, V> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(self.0.len()))?;
        for (k, v) in &self.0 {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

/// `x` if finite, else 0. Keeps one bad upstream value out of every sum.
#[must_use]
pub fn finite(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

/// Runs CPU-bound work (store scans, aggregation, serialization) on the
/// blocking pool so it never stalls the async workers.
pub async fn blocking<T, F>(f: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| {
        tracing::error!(error = %e, "blocking task failed");
        ApiError::internal()
    })
}

/// Weight spent by one upstream call that costs `weight` up front: nothing
/// if the local budget refused it, otherwise the full weight.
#[must_use]
pub fn upfront_spent<T>(r: &Result<T, hldl_sources::SourceError>, weight: u32) -> u32 {
    if matches!(r, Err(hldl_sources::SourceError::BudgetExhausted)) {
        0
    } else {
        weight
    }
}

/// Cached rows of a list view whose only free parameter is `limit`: `build`
/// runs on the blocking pool at most once per key and second, and each
/// request slices the cached rows.
pub async fn cached_rows<T, F>(
    state: &AppState,
    key: String,
    build: F,
) -> ApiResult<std::sync::Arc<Vec<serde_json::Value>>>
where
    T: Serialize,
    F: FnOnce() -> Vec<T> + Send + 'static,
{
    crate::cache::get_or_fetch(&state.caches.rows, key, async move {
        blocking(move || {
            build()
                .iter()
                .map(serde_json::to_value)
                .collect::<Result<Vec<_>, _>>()
                .map(std::sync::Arc::new)
                .map_err(|e| {
                    tracing::error!(error = %e, "row serialization failed");
                    ApiError::internal()
                })
        })
        .await?
    })
    .await
}

/// A cached view built on the blocking pool.
pub async fn cached_view<F>(
    state: &AppState,
    key: String,
    build: F,
) -> ApiResult<axum::response::Response>
where
    F: FnOnce() -> ApiResult<bytes::Bytes> + Send + 'static,
{
    let body =
        crate::cache::get_or_fetch(
            &state.caches.views,
            key,
            async move { blocking(build).await? },
        )
        .await?;
    Ok(crate::error::json_response(body))
}

/// `{"count", "data", "updated"}` over the first `limit` cached rows.
#[derive(Debug, Serialize)]
pub struct RowList<'a> {
    pub count: usize,
    pub data: &'a [serde_json::Value],
    pub updated: hldl_core::Millis,
}

impl<'a> RowList<'a> {
    #[must_use]
    pub fn new(rows: &'a [serde_json::Value], limit: usize) -> Self {
        let data = &rows[..limit.min(rows.len())];
        Self {
            count: data.len(),
            data,
            updated: hldl_core::now_ms(),
        }
    }
}
