//! HTTP handlers grouped by area.

pub mod flow;
pub mod health;
pub mod liquidations;
pub mod market;
pub mod poly;
pub mod positions;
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
        // Market
        .route("/api/prices", get(market::prices))
        .route("/api/price/{coin}", get(market::price))
        .route("/api/orderbook/{coin}", get(market::orderbook))
        .route("/api/candles/{coin}", get(market::candles))
        .route("/api/hip3/meta", get(market::hip3_meta))
        .route("/api/hip3/prices", get(market::hip3_prices))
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
