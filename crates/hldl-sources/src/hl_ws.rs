//! Hyperliquid WebSocket ingest: `trades` for every active perp coin of the
//! main dex and every HIP-3 dex, and `allMids` per dex.
//!
//! Facts from <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions>,
//! <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/timeouts-and-heartbeats>,
//! <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/rate-limits-and-user-limits>
//! and <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/notation>:
//! - `WsTrade.users` is `[buyer, seller]`; `side` is the aggressing side
//!   (`B` buy, `A` sell).
//! - `allMids` takes an optional `dex`; HIP-3 keys are `dex:TICKER`. The docs
//!   mark `allMids` deprecated in favour of the compressed `fastAssetCtxs`;
//!   `allMids` still works and needs no decompression.
//! - The server closes a connection that sent nothing for 60 s; we send
//!   `{"method":"ping"}` every 30 s (reply `{"channel":"pong"}`).
//! - Per IP: at most 10 connections, 30 new connections per minute, 1000
//!   subscriptions, 2000 client messages per minute.
//!
//! The coin universe comes from the market-context poller over a `watch`
//! channel, so no extra REST weight is spent here. Trades are split over
//! [`TRADE_SHARDS`] connections by a stable hash of the coin; each shard holds
//! at most [`MAX_SUBS_PER_SHARD`] subscriptions so the total stays under the
//! 1000 subscription limit together with the mids connection.

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
    time::Duration,
};

use hldl_core::Store;
use serde_json::json;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;

use crate::{
    hip3::Hip3Wallets,
    parse::{WsEnvelope, parse_ws_mids, parse_ws_trades},
    ws::{Handled, WsHandler, shard_of, snippet},
};

pub(crate) const FEED_TRADES: &str = "hyperliquid_trades";
pub(crate) const FEED_MIDS: &str = "hyperliquid_mids";

pub(crate) const TRADE_SHARDS: usize = 2;
pub(crate) const MAX_SUBS_PER_SHARD: usize = 450;
const MAX_MID_SUBS: usize = 60;
const PING_EVERY: Duration = Duration::from_secs(30);
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// Active perp coins per dex (`""` = main dex). HIP-3 coins are `dex:TICKER`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Universe {
    pub(crate) dexes: BTreeMap<String, BTreeSet<String>>,
}

impl Universe {
    pub(crate) fn coin_count(&self) -> usize {
        self.dexes.values().map(BTreeSet::len).sum()
    }

    pub(crate) fn coins(&self) -> impl Iterator<Item = &String> {
        self.dexes.values().flatten()
    }
}

pub(crate) type UniverseRx = watch::Receiver<Arc<Universe>>;

fn subscribe_msg(subscription: &serde_json::Value) -> String {
    json!({"method": "subscribe", "subscription": subscription}).to_string()
}

async fn wait_for_universe(rx: &mut UniverseRx) -> Result<(), &'static str> {
    loop {
        if rx.borrow_and_update().coin_count() > 0 {
            return Ok(());
        }
        if rx.changed().await.is_err() {
            return Err("coin universe unavailable");
        }
    }
}

/// One trades connection: the coins whose hash falls in `shard`.
#[derive(Debug)]
pub(crate) struct TradesShard {
    store: Arc<Store>,
    url: String,
    universe: UniverseRx,
    shard: usize,
    shards: usize,
    cap: usize,
    subscribed: HashSet<String>,
    dropped_warned: bool,
    /// Records which wallets trade HIP-3 coins (when HIP-3 positions are polled).
    hip3: Option<Arc<Hip3Wallets>>,
}

impl TradesShard {
    pub(crate) fn new(store: Arc<Store>, url: String, universe: UniverseRx, shard: usize) -> Self {
        Self {
            store,
            url,
            universe,
            shard,
            shards: TRADE_SHARDS,
            cap: MAX_SUBS_PER_SHARD,
            subscribed: HashSet::new(),
            dropped_warned: false,
            hip3: None,
        }
    }

    /// Also record the buyer and seller of every HIP-3 trade in `tracker`.
    pub(crate) fn with_hip3(mut self, tracker: Option<Arc<Hip3Wallets>>) -> Self {
        self.hip3 = tracker;
        self
    }

    /// Subscription messages for coins of this shard not yet subscribed.
    fn new_subscriptions(&mut self) -> Vec<String> {
        let u = self.universe.borrow_and_update().clone();
        let mut out = Vec::new();
        let mut dropped = 0usize;
        for coin in u.coins() {
            if shard_of(coin, self.shards) != self.shard || self.subscribed.contains(coin) {
                continue;
            }
            if self.subscribed.len() >= self.cap {
                dropped += 1;
                continue;
            }
            self.subscribed.insert(coin.clone());
            out.push(subscribe_msg(&json!({"type": "trades", "coin": coin})));
        }
        if dropped > 0 && !self.dropped_warned {
            self.dropped_warned = true;
            tracing::warn!(
                shard = self.shard,
                dropped,
                "trade subscription cap reached"
            );
            self.store.feeds.error(
                FEED_TRADES,
                "subscription cap reached; some coins not tracked",
            );
        }
        out
    }

    pub(crate) fn handle_text(&mut self, text: &str) -> Handled {
        let Ok(env) = serde_json::from_str::<WsEnvelope<'_>>(text) else {
            tracing::debug!(
                feed = FEED_TRADES,
                msg = snippet(text),
                "unparsable message"
            );
            return Handled {
                bad: 1,
                ..Handled::default()
            };
        };
        match env.channel.as_ref() {
            "trades" => {
                let Some(data) = env.data else {
                    return Handled {
                        bad: 1,
                        ..Handled::default()
                    };
                };
                let store = &self.store;
                let (trades, bad) = parse_ws_trades(data, &mut |s| store.intern(s));
                for t in trades {
                    if let Some(h) = &self.hip3 {
                        for user in [t.buyer, t.seller].into_iter().flatten() {
                            h.record(user, &t.coin);
                        }
                    }
                    store.ingest_trade(t);
                }
                Handled {
                    data: true,
                    bad,
                    upstream_error: false,
                }
            }
            "error" => {
                tracing::debug!(feed = FEED_TRADES, msg = snippet(text), "upstream error");
                Handled {
                    upstream_error: true,
                    ..Handled::default()
                }
            }
            _ => Handled::default(),
        }
    }
}

impl WsHandler for TradesShard {
    fn feed(&self) -> &'static str {
        FEED_TRADES
    }
    fn url(&self) -> &str {
        &self.url
    }
    async fn prepare(&mut self) -> Result<(), &'static str> {
        wait_for_universe(&mut self.universe).await
    }
    fn subscriptions(&mut self) -> Vec<String> {
        self.subscribed.clear();
        self.dropped_warned = false;
        self.new_subscriptions()
    }
    async fn on_tick(&mut self) -> Vec<String> {
        if self.universe.has_changed().unwrap_or(false) {
            self.new_subscriptions()
        } else {
            Vec::new()
        }
    }
    fn ping(&self) -> Option<(Message, Duration)> {
        Some((Message::text(r#"{"method":"ping"}"#), PING_EVERY))
    }
    fn idle_timeout(&self) -> Duration {
        IDLE_TIMEOUT
    }
    fn on_text(&mut self, text: &str) -> Handled {
        self.handle_text(text)
    }
}

/// `allMids` for the main dex and every HIP-3 dex.
#[derive(Debug)]
pub(crate) struct MidsFeed {
    store: Arc<Store>,
    url: String,
    universe: UniverseRx,
    subscribed: HashSet<String>,
}

impl MidsFeed {
    pub(crate) fn new(store: Arc<Store>, url: String, universe: UniverseRx) -> Self {
        Self {
            store,
            url,
            universe,
            subscribed: HashSet::new(),
        }
    }

    fn new_subscriptions(&mut self) -> Vec<String> {
        let u = self.universe.borrow_and_update().clone();
        let mut out = Vec::new();
        for dex in u.dexes.keys() {
            if self.subscribed.contains(dex) || self.subscribed.len() >= MAX_MID_SUBS {
                continue;
            }
            self.subscribed.insert(dex.clone());
            let sub = if dex.is_empty() {
                json!({"type": "allMids"})
            } else {
                json!({"type": "allMids", "dex": dex})
            };
            out.push(subscribe_msg(&sub));
        }
        out
    }

    pub(crate) fn handle_text(&mut self, text: &str) -> Handled {
        let Ok(env) = serde_json::from_str::<WsEnvelope<'_>>(text) else {
            return Handled {
                bad: 1,
                ..Handled::default()
            };
        };
        match env.channel.as_ref() {
            "allMids" => {
                let Some(mids) = env.data.and_then(parse_ws_mids) else {
                    return Handled {
                        bad: 1,
                        ..Handled::default()
                    };
                };
                let store = &self.store;
                store.set_mids(mids.into_iter().map(|(k, v)| (store.intern(&k), v)));
                Handled {
                    data: true,
                    ..Handled::default()
                }
            }
            "error" => {
                tracing::debug!(feed = FEED_MIDS, msg = snippet(text), "upstream error");
                Handled {
                    upstream_error: true,
                    ..Handled::default()
                }
            }
            _ => Handled::default(),
        }
    }
}

impl WsHandler for MidsFeed {
    fn feed(&self) -> &'static str {
        FEED_MIDS
    }
    fn url(&self) -> &str {
        &self.url
    }
    async fn prepare(&mut self) -> Result<(), &'static str> {
        wait_for_universe(&mut self.universe).await
    }
    fn subscriptions(&mut self) -> Vec<String> {
        self.subscribed.clear();
        self.new_subscriptions()
    }
    async fn on_tick(&mut self) -> Vec<String> {
        if self.universe.has_changed().unwrap_or(false) {
            self.new_subscriptions()
        } else {
            Vec::new()
        }
    }
    fn ping(&self) -> Option<(Message, Duration)> {
        Some((Message::text(r#"{"method":"ping"}"#), PING_EVERY))
    }
    fn idle_timeout(&self) -> Duration {
        IDLE_TIMEOUT
    }
    fn on_text(&mut self, text: &str) -> Handled {
        self.handle_text(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hldl_core::StoreConfig;

    fn universe(main: &[&str], xyz: &[&str]) -> Arc<Universe> {
        let mut u = Universe::default();
        u.dexes.insert(
            String::new(),
            main.iter().map(|s| (*s).to_owned()).collect(),
        );
        u.dexes
            .insert("xyz".into(), xyz.iter().map(|s| (*s).to_owned()).collect());
        Arc::new(u)
    }

    #[test]
    fn shards_partition_coins_and_add_new_ones() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let (tx, rx) = watch::channel(universe(&["BTC", "ETH", "SOL"], &["xyz:TSLA"]));
        let mut a = TradesShard::new(store.clone(), "wss://x".into(), rx.clone(), 0);
        let mut b = TradesShard::new(store, "wss://x".into(), rx, 1);
        let sa = a.subscriptions();
        let sb = b.subscriptions();
        assert_eq!(sa.len() + sb.len(), 4);
        assert!(
            sa.iter()
                .chain(&sb)
                .any(|m| m.contains(r#""coin":"xyz:TSLA""#))
        );
        assert!(sa.iter().all(|m| m.contains(r#""method":"subscribe""#)));
        tx.send(universe(&["BTC", "ETH", "SOL", "HYPE"], &["xyz:TSLA"]))
            .expect("send");
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("rt");
        let na = rt.block_on(a.on_tick());
        let nb = rt.block_on(b.on_tick());
        assert_eq!(na.len() + nb.len(), 1);
        assert!(na.iter().chain(&nb).all(|m| m.contains("HYPE")));
        // Nothing changed: nothing new.
        assert!(rt.block_on(a.on_tick()).is_empty());
    }

    #[test]
    fn hip3_traders_are_recorded() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let (_tx, rx) = watch::channel(universe(&["BTC"], &["xyz:TSLA"]));
        let tracker = Arc::new(Hip3Wallets::new(10, 4));
        let mut t =
            TradesShard::new(store, "wss://x".into(), rx, 0).with_hip3(Some(tracker.clone()));
        t.handle_text(
            r#"{"channel":"trades","data":[
                {"coin":"BTC","side":"A","px":"1","sz":"1","time":1,"hash":"0x1","tid":1,"users":["0x0000000000000000000000000000000000000003","0x0000000000000000000000000000000000000004"]},
                {"coin":"xyz:TSLA","side":"B","px":"1","sz":"1","time":1,"hash":"0x2","tid":2,"users":["0x0000000000000000000000000000000000000001","0x0000000000000000000000000000000000000002"]}
            ]}"#,
        );
        assert_eq!(tracker.len(), 2);
        let buyer: hldl_core::Address = "0x0000000000000000000000000000000000000001"
            .parse()
            .expect("addr");
        assert_eq!(tracker.dexes_of(&buyer).len(), 1);
    }

    #[test]
    fn shard_respects_cap() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let coins: Vec<String> = (0..50).map(|i| format!("C{i}")).collect();
        let refs: Vec<&str> = coins.iter().map(String::as_str).collect();
        let (_tx, rx) = watch::channel(universe(&refs, &[]));
        let mut s = TradesShard::new(store, "wss://x".into(), rx, 0);
        s.shards = 1;
        s.cap = 10;
        assert_eq!(s.subscriptions().len(), 10);
    }

    #[test]
    fn mids_subscribe_per_dex() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let (_tx, rx) = watch::channel(universe(&["BTC"], &["xyz:TSLA"]));
        let mut m = MidsFeed::new(store, "wss://x".into(), rx);
        let subs = m.subscriptions();
        assert_eq!(subs.len(), 2);
        assert!(
            subs.iter()
                .any(|s| s == r#"{"method":"subscribe","subscription":{"type":"allMids"}}"#)
        );
        assert!(subs.iter().any(|s| s.contains(r#""dex":"xyz""#)));
    }

    #[test]
    fn trades_and_mids_reach_the_store() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let (_tx, rx) = watch::channel(universe(&["BTC"], &[]));
        let mut t = TradesShard::new(store.clone(), "wss://x".into(), rx.clone(), 0);
        let h = t.handle_text(
            r#"{"channel":"trades","data":[{"coin":"BTC","side":"A","px":"100","sz":"2","time":1,"hash":"0xab","tid":9,"users":["0xdc1a74c1bc64032ce9c347171268ac497f3d19ff","0xc926ddba8b7617dbc65712f20cf8e1b58b8598d3"]}]}"#,
        );
        assert_eq!(
            h,
            Handled {
                data: true,
                bad: 0,
                upstream_error: false
            }
        );
        assert_eq!(store.trades.read().len(), 1);
        assert_eq!(t.handle_text(r#"{"channel":"pong"}"#), Handled::default());
        assert_eq!(t.handle_text("garbage").bad, 1);
        assert!(
            t.handle_text(r#"{"channel":"error","data":"Invalid subscription"}"#)
                .upstream_error
        );
        let mut m = MidsFeed::new(store.clone(), "wss://x".into(), rx);
        let h = m.handle_text(r#"{"channel":"allMids","data":{"mids":{"BTC":"100.5","@1":"2"}}}"#);
        assert!(h.data);
        let mids = store.mids.read();
        assert_eq!(mids.get("BTC").copied(), Some(100.5));
        assert!(!mids.contains_key("@1"));
    }
}
