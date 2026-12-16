//! Trade-derived 1-minute bars, open-interest history and cross-venue funding.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use serde::Serialize;

use crate::{AssetCtx, Coin, Millis, Trade, Window};

/// One OHLCV bar. `time` is the bar start (epoch ms, aligned to the interval).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Bar {
    pub time: Millis,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// Base-asset volume.
    pub volume: f64,
    pub volume_usd: f64,
    pub trades: u32,
}

/// Per-coin 1-minute bars built from the public trade tape.
#[derive(Debug)]
pub struct BarStore {
    retention_ms: Millis,
    by_coin: HashMap<Coin, VecDeque<Bar>>,
}

impl BarStore {
    #[must_use]
    pub fn new(_retention_ms: Millis) -> Self {
        todo!()
    }
    /// Fold a trade into its minute bar (late trades update the right bar; open
    /// and close follow trade time within the minute).
    pub fn record(&mut self, _t: &Trade) {
        todo!()
    }
    pub fn prune(&mut self, _now: Millis) {
        todo!()
    }
    /// Bars of `interval_min` minutes (1, 5, 15, 60, 240, 1440) aggregated from
    /// 1-minute bars with `start <= time <= end`, oldest first, at most `limit`
    /// (the newest `limit` when capped). Unknown coin or interval 0 → empty.
    #[must_use]
    pub fn bars(
        &self,
        _coin: &str,
        _interval_min: u32,
        _start: Millis,
        _end: Millis,
        _limit: usize,
    ) -> Vec<Bar> {
        todo!()
    }
    /// Coins with at least one bar, sorted.
    #[must_use]
    pub fn coins(&self) -> Vec<Coin> {
        todo!()
    }
}

/// Open interest, funding and mark price sampled at most once per minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct OiPoint {
    pub time: Millis,
    pub open_interest: f64,
    pub open_interest_usd: f64,
    pub funding: f64,
    pub mark_px: f64,
}

/// Change of open interest over a window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OiChange {
    pub coin: Coin,
    pub from_usd: f64,
    pub to_usd: f64,
    pub change_usd: f64,
    /// Percent of `from_usd`; 0 when `from_usd` is 0.
    pub change_pct: f64,
    pub price_change_pct: f64,
}

#[derive(Debug)]
pub struct OiHistory {
    retention_ms: Millis,
    by_coin: HashMap<Coin, VecDeque<OiPoint>>,
}

impl OiHistory {
    #[must_use]
    pub fn new(_retention_ms: Millis) -> Self {
        todo!()
    }
    /// Append a point for `ctx.coin` if the last point is in an earlier minute
    /// (otherwise overwrite the last point of the same minute).
    pub fn record(&mut self, _ctx: &AssetCtx) {
        todo!()
    }
    pub fn prune(&mut self, _now: Millis) {
        todo!()
    }
    /// Points with `start <= time <= end`, oldest first.
    #[must_use]
    pub fn series(&self, _coin: &str, _start: Millis, _end: Millis) -> Vec<OiPoint> {
        todo!()
    }
    /// For every coin with a point at or before `now - window` and a latest
    /// point: the change between the newest point at or before the window start
    /// and the latest point. Sorted by `|change_usd|` descending.
    #[must_use]
    pub fn changes(&self, _window: Window, _now: Millis) -> Vec<OiChange> {
        todo!()
    }
}

/// Funding of one coin on one venue, normalised to an hourly rate.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FundingVenue {
    /// e.g. "hyperliquid", "binance", "bybit".
    pub venue: Arc<str>,
    pub rate_hourly: f64,
    /// Upstream rate as published for its own interval.
    pub rate: f64,
    pub interval_hours: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_funding_time: Option<Millis>,
}

/// Predicted funding across venues for one coin.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PredictedFunding {
    pub coin: Coin,
    pub venues: Vec<FundingVenue>,
    pub updated: Millis,
}
