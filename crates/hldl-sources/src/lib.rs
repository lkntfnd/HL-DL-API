//! Upstream data sources. Every task reconnects with capped exponential
//! backoff plus jitter, reports health to `Store::feeds`, and exits when
//! the shutdown signal flips to `true`.

pub mod info;

use std::sync::Arc;

use hldl_core::{Address, Store};
use tokio::{sync::watch, task::JoinHandle};

pub use info::{InfoClient, UserFill};

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// Our own Hyperliquid request-weight budget is spent; fail fast.
    #[error("upstream request budget exhausted")]
    BudgetExhausted,
    #[error("upstream returned HTTP {0}")]
    Status(u16),
    #[error("upstream timed out")]
    Timeout,
    #[error("upstream response could not be decoded")]
    Decode,
    #[error("upstream request failed")]
    Transport,
}

/// Settings for all sources. Built by the server from env/CLI.
#[derive(Clone, Debug)]
pub struct SourcesConfig {
    /// Default `https://api.hyperliquid.xyz/info`.
    pub hl_info_url: String,
    /// Default `wss://api.hyperliquid.xyz/ws`.
    pub hl_ws_url: String,
    /// Hyperliquid REST weight we allow ourselves per minute (HL limit is 1200/IP).
    /// Default 800; the rest is headroom for other clients on the same IP.
    pub hl_weight_per_min: u32,
    /// Share of `hl_weight_per_min` reserved for whale position polling. Default 0.5.
    pub whale_poll_share: f64,
    /// Minimum interval between refreshes of one wallet. Default 30_000 ms.
    pub whale_poll_min_interval_ms: i64,
    /// Pinned wallets that are always tracked.
    pub watchlist: Vec<Address>,
    pub binance: bool,
    pub bybit: bool,
    pub okx: bool,
    pub polymarket: bool,
    /// Polymarket whale fill threshold in USD. Default 1_000.
    pub poly_min_usd: f64,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            hl_info_url: "https://api.hyperliquid.xyz/info".into(),
            hl_ws_url: "wss://api.hyperliquid.xyz/ws".into(),
            hl_weight_per_min: 800,
            whale_poll_share: 0.5,
            whale_poll_min_interval_ms: 30_000,
            watchlist: Vec::new(),
            binance: true,
            bybit: true,
            okx: true,
            polymarket: true,
            poly_min_usd: 1_000.0,
        }
    }
}

/// Start every enabled source. Returns their handles; each ends after
/// `shutdown` becomes `true`.
pub fn spawn_all(
    _store: Arc<Store>,
    _info: Arc<InfoClient>,
    _cfg: SourcesConfig,
    _shutdown: watch::Receiver<bool>,
) -> Vec<JoinHandle<()>> {
    todo!()
}
