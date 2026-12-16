//! Smart and dumb money: leaderboard rankings and the aggregated positioning
//! of the ranked wallets over time.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;

use crate::{Address, Coin, Millis, PositionBook, Window};

/// Leaderboard statistics of one wallet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TraderStats {
    pub address: Address,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub account_value: f64,
    pub pnl_day: f64,
    pub pnl_week: f64,
    pub pnl_month: f64,
    pub pnl_all_time: f64,
    pub roi_day: f64,
    pub roi_week: f64,
    pub roi_month: f64,
    pub roi_all_time: f64,
    pub volume_month: f64,
}

/// Top and bottom wallets by 30-day PnL.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SmartRankings {
    pub smart: Vec<TraderStats>,
    pub dumb: Vec<TraderStats>,
    pub updated: Millis,
}

/// Net positioning of one cohort in one coin at one minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct CohortNet {
    pub long_usd: f64,
    pub short_usd: f64,
    pub long_wallets: u32,
    pub short_wallets: u32,
}

/// Change of smart-money positioning in one coin over a window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SmartSignal {
    pub coin: Coin,
    pub smart_net_usd: f64,
    pub smart_net_change_usd: f64,
    pub dumb_net_usd: f64,
    pub dumb_net_change_usd: f64,
    pub smart_long_wallets: u32,
    pub smart_short_wallets: u32,
    /// "accumulating" when smart net change > 0 and dumb net change <= 0,
    /// "distributing" when the reverse, else "mixed".
    pub signal: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
struct Sample {
    time: Millis,
    smart: HashMap<Coin, CohortNet>,
    dumb: HashMap<Coin, CohortNet>,
}

/// Rankings plus per-minute cohort positioning history.
#[derive(Debug)]
pub struct SmartMoney {
    retention_ms: Millis,
    rankings: SmartRankings,
    history: VecDeque<Sample>,
}

impl SmartMoney {
    #[must_use]
    pub fn new(_retention_ms: Millis) -> Self {
        todo!()
    }
    pub fn set_rankings(&mut self, _r: SmartRankings) {
        todo!()
    }
    #[must_use]
    pub fn rankings(&self) -> &SmartRankings {
        &self.rankings
    }
    /// Aggregate the current positions of ranked wallets found in `book` into
    /// one sample for the minute of `now` (at most one per minute; prune).
    pub fn sample(&mut self, _now: Millis, _book: &PositionBook) {
        todo!()
    }
    /// Per coin: current cohort nets (latest sample) and their change since the
    /// newest sample at or before `now - window`. Sorted by
    /// `|smart_net_change_usd|` descending. Empty with fewer than 2 samples.
    #[must_use]
    pub fn signals(&self, _window: Window, _now: Millis) -> Vec<SmartSignal> {
        todo!()
    }
    #[must_use]
    pub fn is_smart(&self, addr: &Address) -> bool {
        self.rankings.smart.iter().any(|t| &t.address == addr)
    }
    #[must_use]
    pub fn is_dumb(&self, addr: &Address) -> bool {
        self.rankings.dumb.iter().any(|t| &t.address == addr)
    }
}
