//! Shared in-memory state. Feeds call `ingest_*`/`set_*`; HTTP handlers read
//! the public fields under short read locks (never hold a lock across `.await`).

use std::collections::{HashMap, HashSet};

use parking_lot::RwLock;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::{
    AccountSnapshot, AssetCtx, Coin, FlowBuckets, Liquidation, Millis, PolyTrade, PolyTrader,
    PositionBook, RingWindow, Trade, WhaleRegistry,
};

const MIN: Millis = 60_000;
const HOUR: Millis = 60 * MIN;
const DAY: Millis = 24 * HOUR;

/// Retention and threshold settings. All bounds are hard caps on memory.
#[derive(Clone, Debug, PartialEq)]
pub struct StoreConfig {
    /// Trades at or above this notional are whale trades. Default 25_000.
    pub whale_trade_usd: f64,
    /// Trades at or above this notional are large trades. Default 100_000.
    pub large_trade_usd: f64,
    pub liquidation_retention_ms: Millis, // 7d
    pub liquidation_max: usize,           // 1_000_000
    pub trade_retention_ms: Millis,       // 15m
    pub trade_max: usize,                 // 200_000
    pub whale_trade_retention_ms: Millis, // 24h
    pub whale_trade_max: usize,           // 100_000
    pub large_trade_retention_ms: Millis, // 24h
    pub large_trade_max: usize,           // 50_000
    pub flow_retention_ms: Millis,        // 24h
    pub whale_registry_max: usize,        // 5_000
    pub position_max_age_ms: Millis,      // 1h
    pub poly_retention_ms: Millis,        // 7d
    pub poly_max: usize,                  // 100_000
    pub stream_capacity: usize,           // 4_096
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            whale_trade_usd: 25_000.0,
            large_trade_usd: 100_000.0,
            liquidation_retention_ms: 7 * DAY,
            liquidation_max: 1_000_000,
            trade_retention_ms: 15 * MIN,
            trade_max: 200_000,
            whale_trade_retention_ms: DAY,
            whale_trade_max: 100_000,
            large_trade_retention_ms: DAY,
            large_trade_max: 50_000,
            flow_retention_ms: DAY,
            whale_registry_max: 5_000,
            position_max_age_ms: HOUR,
            poly_retention_ms: 7 * DAY,
            poly_max: 100_000,
            stream_capacity: 4_096,
        }
    }
}

/// Event pushed to live subscribers (server-sent events).
/// Serializes as `{"type":"liquidation","data":{...}}`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum StreamEvent {
    Liquidation(Liquidation),
    WhaleTrade(Trade),
    PolyWhale(PolyTrade),
}

/// Health of one upstream feed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FeedHealth {
    pub name: &'static str,
    pub connected: bool,
    pub last_message: Option<Millis>,
    pub messages: u64,
    pub reconnects: u64,
    pub errors: u64,
    /// Short, sanitized error text (never contains secrets or URLs with keys).
    pub last_error: Option<String>,
}

#[derive(Debug, Default)]
pub struct FeedStatusBoard {
    feeds: RwLock<HashMap<&'static str, FeedHealth>>,
}

impl FeedStatusBoard {
    pub fn connected(&self, _name: &'static str) {
        todo!()
    }
    /// Sets `connected = false` and increments `reconnects`.
    pub fn disconnected(&self, _name: &'static str) {
        todo!()
    }
    pub fn message(&self, _name: &'static str, _now: Millis) {
        todo!()
    }
    /// Records an error; `err` is truncated to 200 chars.
    pub fn error(&self, _name: &'static str, _err: &str) {
        todo!()
    }
    /// All feeds sorted by name.
    #[must_use]
    pub fn snapshot(&self) -> Vec<FeedHealth> {
        todo!()
    }
}

#[derive(Debug)]
pub struct Store {
    pub cfg: StoreConfig,
    pub started: Millis,
    pub liquidations: RwLock<RingWindow<Liquidation>>,
    /// Recent raw HL trades (short retention).
    pub trades: RwLock<RingWindow<Trade>>,
    pub whale_trades: RwLock<RingWindow<Trade>>,
    pub large_trades: RwLock<RingWindow<Trade>>,
    pub flow: RwLock<FlowBuckets>,
    /// Latest mid price per coin (all dexes; HIP-3 coins are `dex:TICKER`).
    pub mids: RwLock<HashMap<Coin, f64>>,
    pub asset_ctxs: RwLock<HashMap<Coin, AssetCtx>>,
    pub positions: RwLock<PositionBook>,
    pub whales: RwLock<WhaleRegistry>,
    pub poly_trades: RwLock<RingWindow<PolyTrade>>,
    pub poly_leaders: RwLock<Vec<PolyTrader>>,
    pub feeds: FeedStatusBoard,
    events: broadcast::Sender<StreamEvent>,
    symbols: RwLock<HashSet<Coin>>,
}

impl Store {
    #[must_use]
    pub fn new(_cfg: StoreConfig) -> Self {
        todo!()
    }
    /// Return the shared `Arc<str>` for `s`, inserting it once.
    pub fn intern(&self, _s: &str) -> Coin {
        todo!()
    }
    /// Route a trade: recent trades, flow buckets, large trades, and if whale-sized:
    /// whale trades, whale registry (buyer and seller) and a `WhaleTrade` event.
    pub fn ingest_trade(&self, _t: Trade) {
        todo!()
    }
    /// Store a liquidation and publish a `Liquidation` event.
    pub fn ingest_liquidation(&self, _l: Liquidation) {
        todo!()
    }
    /// Store a Polymarket whale fill and publish a `PolyWhale` event.
    /// The caller deduplicates.
    pub fn ingest_poly_trade(&self, _p: PolyTrade) {
        todo!()
    }
    /// Merge mids into the map (does not remove absent coins).
    pub fn set_mids<I: IntoIterator<Item = (Coin, f64)>>(&self, _mids: I) {
        todo!()
    }
    /// Upsert contexts by coin.
    pub fn set_asset_ctxs<I: IntoIterator<Item = AssetCtx>>(&self, _ctxs: I) {
        todo!()
    }
    pub fn set_poly_leaders(&self, _leaders: Vec<PolyTrader>) {
        todo!()
    }
    /// Store a polled wallet snapshot (fills `mark_px` from mids when absent).
    pub fn upsert_account(&self, _snapshot: AccountSnapshot) {
        todo!()
    }
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<StreamEvent> {
        self.events.subscribe()
    }
    /// Apply every retention bound. Call about once per second.
    pub fn prune(&self, _now: Millis) {
        todo!()
    }
}
