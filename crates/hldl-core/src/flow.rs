//! Order flow: per-coin, per-minute buy/sell buckets.
//!
//! Memory is O(coins x minutes in retention), independent of trade rate.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;

use crate::{Coin, Millis, Trade, Window};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Bucket {
    /// Start of the minute, epoch ms (multiple of 60_000).
    minute: Millis,
    buy_usd: f64,
    sell_usd: f64,
    buy_count: u32,
    sell_count: u32,
}

/// Aggregated flow for one coin (or the total, with `coin == "ALL"`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CoinFlow {
    pub coin: Coin,
    pub buy_usd: f64,
    pub sell_usd: f64,
    pub buy_count: u64,
    pub sell_count: u64,
    /// `buy_usd - sell_usd`.
    pub net_usd: f64,
    /// `net_usd / (buy_usd + sell_usd)`, in `[-1, 1]`; `0` when no volume.
    pub imbalance: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FlowSummary {
    pub window: Window,
    pub total: CoinFlow,
    /// Sorted by `buy_usd + sell_usd` descending.
    pub coins: Vec<CoinFlow>,
}

/// One point of a cumulative volume delta series (per minute).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CvdPoint {
    pub time: Millis,
    pub delta: f64,
    pub cvd: f64,
}

#[derive(Debug)]
pub struct FlowBuckets {
    retention_ms: Millis,
    by_coin: HashMap<Coin, VecDeque<Bucket>>,
}

impl FlowBuckets {
    #[must_use]
    pub fn new(_retention_ms: Millis) -> Self {
        todo!()
    }
    /// Add a trade to its minute bucket (out-of-order trades go to the right bucket).
    pub fn record(&mut self, _t: &Trade) {
        todo!()
    }
    /// Drop buckets older than retention; drop coins left empty.
    pub fn prune(&mut self, _now: Millis) {
        todo!()
    }
    /// Flow over `[now - window, now]`, optionally restricted to `coins`.
    #[must_use]
    pub fn summary(&self, _window: Window, _now: Millis, _coins: Option<&[&str]>) -> FlowSummary {
        todo!()
    }
    /// Per-minute CVD for one coin over the window, oldest first. Empty if unknown coin.
    #[must_use]
    pub fn cvd(&self, _coin: &str, _window: Window, _now: Millis) -> Vec<CvdPoint> {
        todo!()
    }
}
