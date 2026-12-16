//! Hyperliquidity Provider (HLP) vault positioning.
//!
//! HLP trades through several child strategy vaults. Their combined net
//! delta is a contrarian read on retail positioning: HLP is the counterparty.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;

use crate::{Address, Coin, Millis, Position};

/// One HLP strategy vault.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpStrategy {
    pub address: Address,
    /// Upstream vault name when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub account_value: f64,
    pub positions: Vec<Position>,
    pub updated: Millis,
}

/// Net HLP exposure in one coin across all strategies (positive = net long).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpNet {
    pub coin: Coin,
    pub size: f64,
    pub notional_usd: f64,
    pub strategies: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpSummary {
    pub account_value: f64,
    pub strategies: u32,
    pub positions: u32,
    /// Sum of signed notionals (positive = net long).
    pub net_delta_usd: f64,
    pub gross_usd: f64,
    pub updated: Millis,
}

/// Per-minute sample of HLP net delta.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpDeltaPoint {
    pub time: Millis,
    pub net_delta_usd: f64,
    /// The 20 largest coins by `|notional|` at that minute.
    pub coins: Vec<(Coin, f64)>,
}

/// Net delta crossed zero between two samples.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpFlip {
    pub time: Millis,
    pub from_delta_usd: f64,
    pub to_delta_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub btc_px: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eth_px: Option<f64>,
}

/// Current net delta against its own recent history.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HlpSentiment {
    pub net_delta_usd: f64,
    pub mean_usd: f64,
    pub std_usd: f64,
    /// `(net - mean) / std`; 0 when `std` is 0 or fewer than 30 samples.
    pub z_score: f64,
    /// Share of samples at or below the current delta, 0..=100.
    pub percentile: f64,
    pub samples: u32,
    pub window_hours: u32,
    /// "retail_heavily_short" (z >= 2), "retail_short" (z >= 1), "neutral",
    /// "retail_long" (z <= -1), "retail_heavily_long" (z <= -2).
    pub signal: &'static str,
}

#[derive(Debug)]
pub struct HlpState {
    retention_ms: Millis,
    strategies: HashMap<Address, HlpStrategy>,
    history: VecDeque<HlpDeltaPoint>,
    flips: VecDeque<HlpFlip>,
}

impl HlpState {
    #[must_use]
    pub fn new(_retention_ms: Millis) -> Self {
        todo!()
    }
    pub fn upsert_strategy(&mut self, _s: HlpStrategy) {
        todo!()
    }
    #[must_use]
    pub fn strategies(&self) -> Vec<HlpStrategy> {
        todo!()
    }
    /// Net exposure per coin, sorted by `|notional_usd|` descending.
    #[must_use]
    pub fn combined(&self) -> Vec<HlpNet> {
        todo!()
    }
    /// `None` until at least one strategy is known.
    #[must_use]
    pub fn summary(&self) -> Option<HlpSummary> {
        todo!()
    }
    /// Append one sample for the minute of `now` (at most one per minute),
    /// record a flip when the sign of the net delta changes (zero is not a
    /// sign), and prune history older than retention. Returns the flip, if any.
    pub fn sample(
        &mut self,
        _now: Millis,
        _btc_px: Option<f64>,
        _eth_px: Option<f64>,
    ) -> Option<HlpFlip> {
        todo!()
    }
    /// Samples with `time >= since`, oldest first.
    #[must_use]
    pub fn history(&self, _since: Millis) -> Vec<HlpDeltaPoint> {
        todo!()
    }
    /// Newest first, at most `n`.
    #[must_use]
    pub fn flips(&self, _n: usize) -> Vec<HlpFlip> {
        todo!()
    }
    /// Sentiment over the last `window_hours` of samples; `None` without a summary.
    #[must_use]
    pub fn sentiment(&self, _now: Millis, _window_hours: u32) -> Option<HlpSentiment> {
        todo!()
    }
}
