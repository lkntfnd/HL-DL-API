//! HTTP handlers grouped by area.

pub mod alerts;
pub mod bars;
pub mod derivs;
pub mod flow;
pub mod health;
pub mod hlp;
pub mod liquidations;
pub mod market;
pub mod news;
pub mod notify;
pub mod poly;
pub mod positions;
pub mod profile;
pub mod smart;
pub mod stream;
pub mod terminal;
pub mod trades;
pub mod wallet;

use axum::{Router, routing::get};
use serde::{Serialize, Serializer, ser::SerializeMap};

use crate::{
    app::AppState,
    error::{ApiError, ApiResult},
};

pub fn api_routes() -> Router<AppState> {
    Router::new()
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
        .route("/api/trades.json", get(trades::recent))
        .route("/api/large_trades.json", get(trades::large))
        .route("/api/whales.json", get(trades::whales))
        .route("/api/whale_addresses.txt", get(trades::whale_addresses))
        .route("/api/whales/wallets.json", get(trades::whale_wallets))
        .route("/api/buyers.json", get(trades::buyers))
        .route("/api/orderflow.json", get(flow::orderflow))
        .route("/api/imbalance/{file}", get(flow::imbalance))
        .route("/api/cvd/{coin}", get(flow::cvd))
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
        .route("/api/hlp/positions", get(hlp::positions))
        .route("/api/hlp/deltas", get(hlp::deltas))
        .route("/api/hlp/flips", get(hlp::flips))
        .route("/api/hlp/sentiment", get(hlp::sentiment))
        .route("/api/hlp/liquidators/status", get(hlp::liquidators_status))
        .route("/api/smart_money/rankings.json", get(smart::rankings))
        .route("/api/smart_money/leaderboard.json", get(smart::leaderboard))
        .route("/api/smart_money/signals_10m.json", get(smart::signals_10m))
        .route("/api/smart_money/signals_1h.json", get(smart::signals_1h))
        .route("/api/smart_money/signals_24h.json", get(smart::signals_24h))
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
        .route("/api/open_interest/changes.json", get(derivs::oi_changes))
        .route("/api/open_interest/{coin}", get(derivs::oi_series))
        .route("/api/funding.json", get(derivs::funding))
        .route("/api/funding/{coin}", get(derivs::funding_coin))
        .route("/api/funding/history/{coin}", get(derivs::funding_history))
        .route("/api/movers.json", get(derivs::movers))
        .route("/api/account/{address}", get(wallet::clearinghouse))
        .route(
            "/api/hl/clearinghouse/{address}",
            get(wallet::clearinghouse),
        )
        .route("/api/hl/open_orders/{address}", get(wallet::open_orders))
        .route("/api/user/{address}/positions", get(wallet::positions))
        .route("/api/user/{address}/fills", get(wallet::fills))
        .route("/api/user/{address}/flow", get(wallet::flow))
        .route("/api/poly/whales", get(poly::whales))
        .route(
            "/api/poly/profitable-traders",
            get(poly::profitable_traders),
        )
        .route("/api/alerts/rules.json", get(alerts::rules))
        .route("/api/alerts/recent.json", get(alerts::recent))
        .route("/api/alerts/stats.json", get(alerts::stats))
        .route("/api/notify/config", get(notify::config))
        .route(
            "/api/notify/telegram/discover",
            axum::routing::post(notify::discover),
        )
        .route(
            "/api/notify/telegram",
            axum::routing::put(notify::put_telegram).delete(notify::delete_telegram),
        )
        .route(
            "/api/notify/discord",
            axum::routing::put(notify::put_discord).delete(notify::delete_discord),
        )
        .route("/api/notify/rules", axum::routing::put(notify::put_rules))
        .route("/api/notify/test", axum::routing::post(notify::test))
        .route(
            "/api/notify/price_alerts",
            get(notify::price_alerts).post(notify::create_price_alert),
        )
        .route(
            "/api/notify/price_alerts/{id}",
            axum::routing::patch(notify::patch_price_alert).delete(notify::delete_price_alert),
        )
        .route("/api/news", get(news::news))
        .route("/api/news/sources", get(news::sources))
        .route("/api/x/posts", get(news::x_posts))
        .route("/api/volume_profile/{coin}", get(profile::volume_profile))
        .route("/api/stream", get(stream::stream))
        .route("/api/status.json", get(health::status))
}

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

#[must_use]
pub fn finite(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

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

#[must_use]
pub fn upfront_spent<T>(r: &Result<T, hldl_sources::SourceError>, weight: u32) -> u32 {
    if matches!(r, Err(hldl_sources::SourceError::BudgetExhausted)) {
        0
    } else {
        weight
    }
}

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
