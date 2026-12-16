//! Upstream data sources: each task reconnects with backoff, reports health to `Store::feeds` and exits on shutdown.

mod backoff;
mod budget;
mod cex;
mod config;
mod funding;
mod hip3;
mod hl_poll;
mod hl_ws;
mod hlp;
pub mod info;
mod leaderboard;
mod news;
mod parse;
mod polymarket;
mod shutdown;
#[cfg(test)]
mod test_http;
mod ws;
mod x;

use std::sync::Arc;

use hldl_core::{Address, Store};
use tokio::{sync::watch, task::JoinHandle};

pub use config::{
    BudgetSplit, ConfigError, HL_WEIGHT_LIMIT_PER_MIN, MARKET_CTX_SHARE, MAX_SMART_TOP_N,
};
pub use info::{InfoClient, UserFill};
pub use news::{
    DEFAULT_FEEDS, MAX_FEEDS, NewsFeedConfig, default_news_feeds, feed_name as news_feed_name,
    parse_news_feeds,
};
pub use x::{DEFAULT_QUERY as DEFAULT_X_QUERY, FEED as X_FEED, XConfig, XToken};

pub const FEED_NAMES: [&str; 11] = [
    hl_ws::FEED_TRADES,
    hl_ws::FEED_MIDS,
    hl_poll::FEED_CTX,
    hl_poll::FEED_WHALES,
    hlp::FEED,
    leaderboard::FEED,
    funding::FEED,
    cex::binance::FEED,
    cex::bybit::FEED,
    cex::okx::FEED,
    polymarket::FEED,
];

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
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

#[derive(Clone, Debug)]
pub struct SourcesConfig {
    pub hl_info_url: String,
    pub hl_ws_url: String,
    /// HL's limit is 1200 per IP; the rest is headroom for other clients on the same IP.
    pub hl_weight_per_min: u32,
    pub whale_poll_share: f64,
    pub whale_poll_min_interval_ms: i64,
    pub watchlist: Vec<Address>,
    pub binance: bool,
    pub bybit: bool,
    pub okx: bool,
    pub polymarket: bool,
    pub poly_min_usd: f64,
    pub hlp: bool,
    pub smart_money: bool,
    pub smart_top_n: usize,
    pub funding: bool,
    pub hip3_positions: bool,
    pub news: bool,
    pub news_feeds: Vec<NewsFeedConfig>,
    /// `None` leaves the X feed off.
    pub x: Option<XConfig>,
}

impl Default for SourcesConfig {
    fn default() -> Self {
        Self {
            hl_info_url: "https://api.hyperliquid.xyz/info".into(),
            hl_ws_url: "wss://api.hyperliquid.xyz/ws".into(),
            hl_weight_per_min: 800,
            whale_poll_share: 0.25,
            whale_poll_min_interval_ms: 30_000,
            watchlist: Vec::new(),
            binance: true,
            bybit: true,
            okx: true,
            polymarket: true,
            poly_min_usd: 1_000.0,
            hlp: true,
            smart_money: true,
            smart_top_n: 100,
            funding: true,
            hip3_positions: true,
            news: true,
            news_feeds: default_news_feeds(),
            x: None,
        }
    }
}

/// An invalid configuration starts nothing.
pub fn spawn_all(
    store: Arc<Store>,
    info: Arc<InfoClient>,
    cfg: SourcesConfig,
    shutdown: watch::Receiver<bool>,
) -> Vec<JoinHandle<()>> {
    if let Err(e) = cfg.validate() {
        tracing::error!(error = %e, "sources not started: invalid configuration");
        return Vec::new();
    }
    let split = BudgetSplit::from_config(&cfg);
    tracing::info!(
        whale_poll = split.whale_poll,
        market_ctx = split.market_ctx,
        proxy = split.proxy,
        "hyperliquid weight budget per minute"
    );
    let ctx_client = Arc::new(info.sibling(split.market_ctx));
    let whale_client = Arc::new(info.sibling(split.whale_poll));
    let http = info.http().clone();
    let (universe_tx, universe_rx) = watch::channel(Arc::new(hl_ws::Universe::default()));
    let hip3 = cfg.hip3_positions.then(|| {
        Arc::new(hip3::Hip3Wallets::new(
            hip3::MAX_WALLETS,
            hip3::MAX_DEXES_PER_WALLET,
        ))
    });
    let mut handles = Vec::new();

    handles.push(tokio::spawn(hl_poll::run_market_ctx(
        store.clone(),
        ctx_client.clone(),
        universe_tx,
        shutdown.clone(),
    )));
    handles.push(tokio::spawn(hl_poll::run_whales(
        store.clone(),
        whale_client,
        hl_poll::WhaleOptions {
            watchlist: cfg.watchlist.clone(),
            min_interval_ms: cfg.whale_poll_min_interval_ms,
            hip3: hip3.clone(),
            universe: universe_rx.clone(),
        },
        shutdown.clone(),
    )));
    if cfg.hlp {
        handles.push(tokio::spawn(hlp::run(
            store.clone(),
            ctx_client.clone(),
            shutdown.clone(),
        )));
    }
    if cfg.funding {
        handles.push(tokio::spawn(funding::run(
            store.clone(),
            ctx_client,
            shutdown.clone(),
        )));
    }
    if cfg.smart_money {
        handles.push(tokio::spawn(leaderboard::run(
            store.clone(),
            http.clone(),
            leaderboard::URL.into(),
            cfg.smart_top_n,
            shutdown.clone(),
        )));
    }
    for shard in 0..hl_ws::TRADE_SHARDS {
        let h = hl_ws::TradesShard::new(
            store.clone(),
            cfg.hl_ws_url.clone(),
            universe_rx.clone(),
            shard,
        )
        .with_hip3(hip3.clone());
        handles.push(tokio::spawn(ws::run(store.clone(), h, shutdown.clone())));
    }
    let mids = hl_ws::MidsFeed::new(store.clone(), cfg.hl_ws_url.clone(), universe_rx);
    handles.push(tokio::spawn(ws::run(store.clone(), mids, shutdown.clone())));

    if cfg.binance {
        let h = cex::binance::BinanceFeed::new(store.clone(), cex::binance::URL.into());
        handles.push(tokio::spawn(ws::run(store.clone(), h, shutdown.clone())));
    }
    if cfg.bybit {
        for shard in 0..cex::bybit::SHARDS {
            let h = cex::bybit::BybitShard::new(store.clone(), http.clone(), shard);
            handles.push(tokio::spawn(ws::run(store.clone(), h, shutdown.clone())));
        }
    }
    if cfg.okx {
        let h = cex::okx::OkxFeed::new(store.clone(), http.clone());
        handles.push(tokio::spawn(ws::run(store.clone(), h, shutdown.clone())));
    }
    if cfg.polymarket {
        handles.push(tokio::spawn(polymarket::run(
            store.clone(),
            http.clone(),
            polymarket::BASE.into(),
            cfg.poly_min_usd,
            shutdown.clone(),
        )));
    }
    if cfg.news {
        for (i, feed) in cfg.news_feeds.iter().take(news::MAX_FEEDS).enumerate() {
            store
                .news
                .write()
                .register_source(&feed.name, feed.category);
            // Bounded by MAX_FEEDS and done once at startup; feed health names must be 'static.
            let health: &'static str = Box::leak(news::feed_name(&feed.name).into_boxed_str());
            let stagger = std::time::Duration::from_secs(5 * u64::try_from(i).unwrap_or(0));
            handles.push(tokio::spawn(news::run(
                store.clone(),
                http.clone(),
                feed.clone(),
                health,
                stagger,
                shutdown.clone(),
            )));
        }
    }
    if let Some(x_cfg) = cfg.x {
        handles.push(tokio::spawn(x::run(
            store,
            http,
            x_cfg,
            x::BASE.into(),
            shutdown,
        )));
    }
    handles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feed_names_are_unique_and_include_new_feeds() {
        let set: std::collections::HashSet<&str> = FEED_NAMES.iter().copied().collect();
        assert_eq!(set.len(), FEED_NAMES.len());
        for f in [
            "hyperliquid_hlp",
            "hyperliquid_leaderboard",
            "hyperliquid_funding",
        ] {
            assert!(set.contains(f), "{f}");
        }
    }

    fn market_ctx_load(active_hip3: u32, idle_hip3: u32, hlp_children: u32) -> f64 {
        use std::time::Duration;
        let per_min = |every: Duration| 60.0 / every.as_secs_f64();
        let std = f64::from(info::W_STANDARD);
        let light = f64::from(info::W_LIGHT);
        per_min(hl_poll::MAIN_EVERY) * std
            + per_min(hl_poll::DEXES_EVERY) * std
            + f64::from(active_hip3) * per_min(hl_poll::HIP3_EVERY) * std
            + f64::from(idle_hip3) * per_min(hl_poll::IDLE_DEX_EVERY) * std
            + f64::from(hlp_children) * per_min(hlp::POLL_EVERY) * light
            + per_min(hlp::CHILDREN_EVERY) * std
            + per_min(funding::POLL_EVERY) * std
    }

    #[test]
    fn market_ctx_budget_fits_measured_load() {
        let budget = f64::from(BudgetSplit::from_config(&SourcesConfig::default()).market_ctx);
        assert!((budget - 200.0).abs() < 1e-9);
        // Live counts: 4 active and 6 idle HIP-3 dexes, 7 HLP child vaults.
        let load = market_ctx_load(4, 6, 7);
        assert!((load - 182.666).abs() < 0.01, "{load}");
        assert!(load <= budget);
        let names = 60.0 / hlp::NAME_EVERY.as_secs_f64() * f64::from(info::W_STANDARD);
        assert!(load + names <= budget, "{}", load + names);
        assert!(7.0 * f64::from(info::W_LIGHT) <= budget / 2.0);
    }
}
