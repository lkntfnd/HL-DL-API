//! Hyperliquidity Provider (HLP) vault positioning.
//!
//! HLP trades through several child strategy vaults. Their combined net
//! delta is a contrarian read on retail positioning: HLP is the counterparty.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{Address, Coin, Millis, Position, Side};

/// One HLP strategy vault.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpNet {
    pub coin: Coin,
    pub size: f64,
    pub notional_usd: f64,
    pub strategies: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpDeltaPoint {
    pub time: Millis,
    pub net_delta_usd: f64,
    /// The 20 largest coins by `|notional|` at that minute.
    pub coins: Vec<(Coin, f64)>,
}

/// Net delta crossed zero between two samples.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

const MINUTE_MS: Millis = 60_000;
const HOUR_MS: Millis = 3_600_000;
const MAX_FLIPS: usize = 1_000;
const TOP_COINS: usize = 20;
/// Fewest samples for which a z-score is reported.
const MIN_Z_SAMPLES: usize = 30;

fn sorted_by_time<T>(mut items: Vec<T>, time: impl Fn(&T) -> Millis) -> Vec<T> {
    if !items.is_sorted_by_key(&time) {
        items.sort_by_key(&time);
    }
    items
}

fn finite_or_zero(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

/// Signed (long positive) size and notional of a position.
fn signed(p: &Position) -> (f64, f64) {
    let sign = match p.side {
        Side::Long => 1.0,
        Side::Short => -1.0,
    };
    (
        sign * finite_or_zero(p.size),
        sign * finite_or_zero(p.notional),
    )
}

impl HlpState {
    #[must_use]
    pub fn new(retention_ms: Millis) -> Self {
        Self {
            retention_ms,
            strategies: HashMap::new(),
            history: VecDeque::new(),
            flips: VecDeque::new(),
        }
    }
    pub fn upsert_strategy(&mut self, s: HlpStrategy) {
        self.strategies.insert(s.address, s);
    }
    /// Drop strategies that are no longer HLP children.
    pub fn retain_strategies(&mut self, current: &[Address]) {
        self.strategies.retain(|a, _| current.contains(a));
    }
    /// All known strategies, sorted by address.
    #[must_use]
    pub fn strategies(&self) -> Vec<HlpStrategy> {
        let mut all: Vec<HlpStrategy> = self.strategies.values().cloned().collect();
        all.sort_by_key(|a| a.address);
        all
    }
    /// Net exposure per coin, sorted by `|notional_usd|` descending.
    #[must_use]
    pub fn combined(&self) -> Vec<HlpNet> {
        let mut by_coin: HashMap<&Coin, (f64, f64, u32)> = HashMap::new();
        for strategy in self.strategies.values() {
            let mut seen: Vec<&Coin> = Vec::new();
            for p in &strategy.positions {
                let (size, notional) = signed(p);
                let entry = by_coin.entry(&p.coin).or_insert((0.0, 0.0, 0));
                entry.0 += size;
                entry.1 += notional;
                if !seen.contains(&&p.coin) {
                    seen.push(&p.coin);
                    entry.2 += 1;
                }
            }
        }
        let mut out: Vec<HlpNet> = by_coin
            .into_iter()
            .map(|(coin, (size, notional_usd, strategies))| HlpNet {
                coin: Coin::clone(coin),
                size,
                notional_usd,
                strategies,
            })
            .collect();
        out.sort_by(|a, b| {
            b.notional_usd
                .abs()
                .total_cmp(&a.notional_usd.abs())
                .then_with(|| a.coin.cmp(&b.coin))
        });
        out
    }
    /// `None` until at least one strategy is known.
    #[must_use]
    pub fn summary(&self) -> Option<HlpSummary> {
        let updated = self.strategies.values().map(|s| s.updated).max()?;
        let mut sum = HlpSummary {
            account_value: 0.0,
            strategies: u32::try_from(self.strategies.len()).unwrap_or(u32::MAX),
            positions: 0,
            net_delta_usd: 0.0,
            gross_usd: 0.0,
            updated,
        };
        for s in self.strategies.values() {
            sum.account_value += finite_or_zero(s.account_value);
            let n = u32::try_from(s.positions.len()).unwrap_or(u32::MAX);
            sum.positions = sum.positions.saturating_add(n);
            for p in &s.positions {
                let (_, notional) = signed(p);
                sum.net_delta_usd += notional;
                sum.gross_usd += notional.abs();
            }
        }
        Some(sum)
    }
    /// Append one sample for the minute of `now` (at most one per minute),
    /// record a flip when the sign of the net delta changes (zero is not a
    /// sign), and prune history older than retention. Returns the flip, if any.
    ///
    /// A second call within the same minute replaces that minute's sample (and
    /// its flip). A call for an earlier minute than the newest sample is ignored.
    pub fn sample(
        &mut self,
        now: Millis,
        btc_px: Option<f64>,
        eth_px: Option<f64>,
    ) -> Option<HlpFlip> {
        let summary = self.summary()?;
        let minute = now - now.rem_euclid(MINUTE_MS);
        if self.history.back().is_some_and(|p| p.time > minute) {
            return None;
        }
        if self.history.back().is_some_and(|p| p.time == minute) {
            self.history.pop_back();
            if self.flips.back().is_some_and(|f| f.time == minute) {
                self.flips.pop_back();
            }
        }
        let net = summary.net_delta_usd;
        let flip = self.history.back().and_then(|prev| {
            let before = prev.net_delta_usd;
            (before != 0.0 && net != 0.0 && (before > 0.0) != (net > 0.0)).then_some(HlpFlip {
                time: minute,
                from_delta_usd: before,
                to_delta_usd: net,
                btc_px,
                eth_px,
            })
        });
        let coins = self
            .combined()
            .into_iter()
            .take(TOP_COINS)
            .map(|n| (n.coin, n.notional_usd))
            .collect();
        self.history.push_back(HlpDeltaPoint {
            time: minute,
            net_delta_usd: net,
            coins,
        });
        if let Some(f) = &flip {
            self.flips.push_back(f.clone());
            while self.flips.len() > MAX_FLIPS {
                self.flips.pop_front();
            }
        }
        let cutoff = now.saturating_sub(self.retention_ms);
        while self.history.front().is_some_and(|p| p.time < cutoff) {
            self.history.pop_front();
        }
        flip
    }
    /// Samples with `time >= since`, oldest first.
    #[must_use]
    pub fn history(&self, since: Millis) -> Vec<HlpDeltaPoint> {
        let from = self.history.partition_point(|p| p.time < since);
        self.history.range(from..).cloned().collect()
    }
    /// Newest first, at most `n`.
    #[must_use]
    pub fn flips(&self, n: usize) -> Vec<HlpFlip> {
        self.flips.iter().rev().take(n).cloned().collect()
    }
    /// Delta history and flips, oldest first (strategies are re-polled, not exported).
    #[must_use]
    pub fn export(&self) -> (Vec<HlpDeltaPoint>, Vec<HlpFlip>) {
        let finite = |x: &f64| x.is_finite();
        let history = self
            .history
            .iter()
            .filter(|p| p.net_delta_usd.is_finite() && p.coins.iter().all(|(_, v)| finite(v)))
            .cloned()
            .collect();
        let flips = self
            .flips
            .iter()
            .filter(|f| f.from_delta_usd.is_finite() && f.to_delta_usd.is_finite())
            .cloned()
            .collect();
        (history, flips)
    }
    /// Merge persisted samples and flips. A minute already present keeps its
    /// current sample or flip. Samples outside retention at `now`, samples and
    /// flips stamped after `max_time` or not aligned to a minute are skipped;
    /// flips keep the newest 1,000. Returns `(samples, flips, skipped)`.
    pub fn import(
        &mut self,
        history: Vec<HlpDeltaPoint>,
        flips: Vec<HlpFlip>,
        now: Millis,
        max_time: Millis,
    ) -> (usize, usize, usize) {
        let cutoff = now.saturating_sub(self.retention_ms);
        let aligned = |t: Millis| t.rem_euclid(MINUTE_MS) == 0;
        let (mut samples, mut skipped) = (0, 0);
        for p in sorted_by_time(history, |p| p.time) {
            if p.time < cutoff || p.time > max_time || !aligned(p.time) {
                skipped += 1;
                continue;
            }
            let idx = self.history.partition_point(|x| x.time < p.time);
            if self.history.get(idx).is_some_and(|x| x.time == p.time) {
                skipped += 1;
            } else {
                self.history.insert(idx, p);
                samples += 1;
            }
        }
        let mut kept_flips: usize = 0;
        for f in sorted_by_time(flips, |f| f.time) {
            if f.time > max_time || !aligned(f.time) {
                skipped += 1;
                continue;
            }
            let idx = self.flips.partition_point(|x| x.time < f.time);
            if self.flips.get(idx).is_some_and(|x| x.time == f.time) {
                skipped += 1;
            } else {
                self.flips.insert(idx, f);
                kept_flips += 1;
            }
        }
        while self.flips.len() > MAX_FLIPS {
            self.flips.pop_front();
            kept_flips = kept_flips.saturating_sub(1);
            skipped += 1;
        }
        (samples, kept_flips, skipped)
    }
    /// Sentiment over the last `window_hours` of samples; `None` without a summary.
    ///
    /// With no samples in the window, mean, std and percentile are 0.
    #[must_use]
    pub fn sentiment(&self, now: Millis, window_hours: u32) -> Option<HlpSentiment> {
        let net = self.summary()?.net_delta_usd;
        let cutoff = now.saturating_sub(Millis::from(window_hours).saturating_mul(HOUR_MS));
        let from = self.history.partition_point(|p| p.time < cutoff);
        let values: Vec<f64> = self
            .history
            .range(from..)
            .map(|p| p.net_delta_usd)
            .collect();
        let n = values.len();
        #[allow(clippy::cast_precision_loss)]
        let count = n as f64;
        let (mean, std, percentile) = if n == 0 {
            (0.0, 0.0, 0.0)
        } else {
            let mean = values.iter().sum::<f64>() / count;
            let var = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / count;
            #[allow(clippy::cast_precision_loss)]
            let at_or_below = values.iter().filter(|v| **v <= net).count() as f64;
            (mean, var.sqrt(), 100.0 * at_or_below / count)
        };
        let z_score = if std > 0.0 && n >= MIN_Z_SAMPLES {
            (net - mean) / std
        } else {
            0.0
        };
        let signal = if z_score >= 2.0 {
            "retail_heavily_short"
        } else if z_score >= 1.0 {
            "retail_short"
        } else if z_score <= -2.0 {
            "retail_heavily_long"
        } else if z_score <= -1.0 {
            "retail_long"
        } else {
            "neutral"
        };
        Some(HlpSentiment {
            net_delta_usd: net,
            mean_usd: mean,
            std_usd: std,
            z_score,
            percentile,
            samples: u32::try_from(n).unwrap_or(u32::MAX),
            window_hours,
            signal,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const M: Millis = 60_000;

    fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    fn pos(coin: &str, side: Side, size: f64, notional: f64) -> Position {
        Position {
            address: addr(0),
            coin: Coin::from(coin),
            side,
            size,
            entry_px: 1.0,
            mark_px: Some(1.0),
            notional,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: None,
            updated: 0,
        }
    }

    fn strat(n: u8, value: f64, updated: Millis, positions: Vec<Position>) -> HlpStrategy {
        HlpStrategy {
            address: addr(n),
            name: None,
            account_value: value,
            positions,
            updated,
        }
    }

    fn state_with_delta(delta: f64) -> HlpState {
        let mut s = HlpState::new(1_000 * M);
        s.upsert_strategy(strat(1, 10.0, 5, vec![pos("BTC", Side::Long, 1.0, delta)]));
        s
    }

    fn set_delta(s: &mut HlpState, delta: f64) {
        s.upsert_strategy(strat(1, 10.0, 5, vec![pos("BTC", Side::Long, 1.0, delta)]));
    }

    #[test]
    fn export_import_round_trip_keeps_live_samples_and_caps_flips() {
        let mut s = state_with_delta(100.0);
        for (i, d) in [100.0, -50.0, 70.0, -20.0].into_iter().enumerate() {
            set_delta(&mut s, d);
            #[allow(clippy::cast_possible_wrap)]
            s.sample(10 * M + i as Millis * M, None, Some(3.0));
        }
        let (history, flips) = s.export();
        assert_eq!((history.len(), flips.len()), (4, 3));
        let mut r = HlpState::new(1_000 * M);
        assert_eq!(
            r.import(history.clone(), flips.clone(), 20 * M, 20 * M),
            (4, 3, 0)
        );
        assert_eq!(r.export(), (history.clone(), flips.clone()));
        assert!(r.summary().is_none(), "strategies are not persisted");
        // Re-import is idempotent; retention and future bounds skip samples.
        assert_eq!(
            r.import(history.clone(), flips.clone(), 20 * M, 20 * M),
            (0, 0, 7)
        );
        let mut short = HlpState::new(2 * M);
        let (n, _, skipped) = short.import(history, Vec::new(), 13 * M, 12 * M);
        assert_eq!((n, skipped), (2, 2), "10m expired, 13m in the future");
        // Flips keep the newest MAX_FLIPS.
        let many: Vec<HlpFlip> = (0..(MAX_FLIPS as Millis + 5))
            .map(|i| HlpFlip {
                time: i * M,
                ..flips[0].clone()
            })
            .collect();
        let mut capped = HlpState::new(M);
        capped.import(Vec::new(), many, 0, Millis::MAX);
        assert_eq!(capped.flips(usize::MAX).len(), MAX_FLIPS);
        assert_eq!(capped.flips(1)[0].time, (MAX_FLIPS as Millis + 4) * M);
    }

    #[test]
    fn empty_state_has_no_summary_sample_or_sentiment() {
        let mut s = HlpState::new(M);
        assert!(s.summary().is_none());
        assert!(s.combined().is_empty());
        assert!(s.strategies().is_empty());
        assert!(s.sample(0, None, None).is_none());
        assert!(s.history(0).is_empty());
        assert!(s.sentiment(0, 24).is_none());
        assert!(s.flips(10).is_empty());
    }

    #[test]
    fn combined_nets_signed_size_and_notional_per_coin() {
        let mut s = HlpState::new(M);
        s.upsert_strategy(strat(
            1,
            100.0,
            10,
            vec![
                pos("BTC", Side::Long, 2.0, 200.0),
                pos("ETH", Side::Short, 10.0, 50.0),
            ],
        ));
        s.upsert_strategy(strat(
            2,
            50.0,
            30,
            vec![
                pos("BTC", Side::Short, 0.5, 60.0),
                pos("SOL", Side::Long, 1.0, 5.0),
            ],
        ));
        let c = s.combined();
        let names: Vec<String> = c.iter().map(|n| n.coin.to_string()).collect();
        assert_eq!(names, ["BTC", "ETH", "SOL"]);
        assert!((c[0].size - 1.5).abs() < 1e-9);
        assert!((c[0].notional_usd - 140.0).abs() < 1e-9);
        assert_eq!(c[0].strategies, 2);
        assert!((c[1].size + 10.0).abs() < 1e-9);
        assert!((c[1].notional_usd + 50.0).abs() < 1e-9);
        assert_eq!(c[1].strategies, 1);
    }

    #[test]
    fn combined_counts_a_strategy_once_per_coin_and_breaks_ties_by_coin() {
        let mut s = HlpState::new(M);
        s.upsert_strategy(strat(
            1,
            0.0,
            0,
            vec![
                pos("B", Side::Long, 1.0, 10.0),
                pos("B", Side::Long, 1.0, 10.0),
                pos("A", Side::Short, 1.0, 20.0),
            ],
        ));
        let c = s.combined();
        assert_eq!(
            c[0].coin.to_string(),
            "A",
            "tie on |notional| sorts by coin"
        );
        assert_eq!((c[1].strategies, c[1].notional_usd), (1, 20.0));
    }

    #[test]
    fn upsert_replaces_by_address_and_strategies_sorted() {
        let mut s = HlpState::new(M);
        s.upsert_strategy(strat(2, 1.0, 1, vec![]));
        s.upsert_strategy(strat(1, 1.0, 1, vec![]));
        s.upsert_strategy(strat(2, 9.0, 2, vec![]));
        let all = s.strategies();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].address, addr(1));
        assert!((all[1].account_value - 9.0).abs() < 1e-9);
    }

    #[test]
    fn summary_totals() {
        let mut s = HlpState::new(M);
        s.upsert_strategy(strat(
            1,
            100.0,
            10,
            vec![
                pos("BTC", Side::Long, 2.0, 200.0),
                pos("ETH", Side::Short, 10.0, 50.0),
            ],
        ));
        s.upsert_strategy(strat(2, 50.0, 30, vec![pos("BTC", Side::Short, 0.5, 60.0)]));
        let sum = s.summary().unwrap();
        assert!((sum.account_value - 150.0).abs() < 1e-9);
        assert_eq!((sum.strategies, sum.positions, sum.updated), (2, 3, 30));
        assert!((sum.net_delta_usd - 90.0).abs() < 1e-9);
        assert!((sum.gross_usd - 310.0).abs() < 1e-9);
    }

    #[test]
    fn sample_is_one_per_minute_and_keeps_top_20_coins() {
        let mut s = HlpState::new(1_000 * M);
        let positions: Vec<Position> = (0..25_u32)
            .map(|i| pos(&format!("C{i:02}"), Side::Long, 1.0, f64::from(i) + 1.0))
            .collect();
        s.upsert_strategy(strat(1, 1.0, 0, positions));
        assert!(s.sample(M + 5, None, None).is_none());
        set_delta(&mut s, 7.0);
        assert!(s.sample(M + 9_000, None, None).is_none());
        let h = s.history(0);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].time, M);
        assert!((h[0].net_delta_usd - 7.0).abs() < 1e-9);
        set_delta(&mut s, 8.0);
        s.sample(M + 30_000, None, None);
        let h = s.history(0);
        assert_eq!(h.len(), 1, "same minute replaces");
        assert!((h[0].net_delta_usd - 8.0).abs() < 1e-9);
        s.sample(2 * M, None, None);
        assert_eq!(s.history(0).len(), 2);
        assert_eq!(s.history(2 * M).len(), 1);
        assert!(s.sample(M, None, None).is_none());
        assert_eq!(s.history(0).len(), 2, "earlier minute is ignored");

        let mut big = HlpState::new(1_000 * M);
        let positions: Vec<Position> = (0..25_u32)
            .map(|i| pos(&format!("C{i:02}"), Side::Long, 1.0, f64::from(i) + 1.0))
            .collect();
        big.upsert_strategy(strat(1, 1.0, 0, positions));
        big.sample(0, None, None);
        let coins = &big.history(0)[0].coins;
        assert_eq!(coins.len(), 20);
        assert_eq!(coins[0].0.to_string(), "C24");
        assert!((coins[19].1 - 6.0).abs() < 1e-9);
    }

    #[test]
    fn flip_requires_sign_change_and_ignores_zero() {
        let mut s = state_with_delta(100.0);
        assert!(
            s.sample(0, Some(1.0), None).is_none(),
            "first sample never flips"
        );
        set_delta(&mut s, 50.0);
        assert!(s.sample(M, None, None).is_none());
        set_delta(&mut s, -20.0);
        let f = s.sample(2 * M, Some(60_000.0), Some(3_000.0)).unwrap();
        assert_eq!(f.time, 2 * M);
        assert_eq!((f.from_delta_usd, f.to_delta_usd), (50.0, -20.0));
        assert_eq!((f.btc_px, f.eth_px), (Some(60_000.0), Some(3_000.0)));
        set_delta(&mut s, 0.0);
        assert!(s.sample(3 * M, None, None).is_none(), "zero is not a sign");
        set_delta(&mut s, 5.0);
        assert!(
            s.sample(4 * M, None, None).is_none(),
            "previous sample was zero"
        );
        set_delta(&mut s, -5.0);
        let f2 = s.sample(5 * M, None, None).unwrap();
        assert_eq!(f2.btc_px, None);
        let flips = s.flips(10);
        assert_eq!(flips.len(), 2);
        assert_eq!(flips[0].time, 5 * M, "newest first");
        assert_eq!(s.flips(1).len(), 1);
        assert!(s.flips(0).is_empty());
    }

    #[test]
    fn resampling_a_flip_minute_does_not_duplicate_it() {
        let mut s = state_with_delta(10.0);
        s.sample(0, None, None);
        set_delta(&mut s, -10.0);
        assert!(s.sample(M, None, None).is_some());
        assert!(s.sample(M + 1, None, None).is_some());
        assert_eq!(s.flips(10).len(), 1);
    }

    #[test]
    fn flips_are_capped_at_1000_dropping_oldest() {
        let mut s = state_with_delta(1.0);
        for i in 0..1_100_i64 {
            let d = if i % 2 == 0 { 1.0 } else { -1.0 };
            set_delta(&mut s, d);
            s.sample(i * M, None, None);
        }
        let flips = s.flips(usize::MAX);
        assert_eq!(flips.len(), 1_000);
        assert_eq!(flips[0].time, 1_099 * M);
        assert_eq!(flips[999].time, 100 * M);
    }

    #[test]
    fn history_pruned_relative_to_now_by_retention() {
        let mut s = HlpState::new(3 * M);
        s.upsert_strategy(strat(1, 1.0, 0, vec![pos("BTC", Side::Long, 1.0, 1.0)]));
        for i in 0..6 {
            s.sample(i * M, None, None);
        }
        let times: Vec<Millis> = s.history(0).iter().map(|p| p.time).collect();
        assert_eq!(times, [2 * M, 3 * M, 4 * M, 5 * M]);
    }

    fn fill_history(s: &mut HlpState, deltas: &[f64]) {
        for (i, d) in deltas.iter().enumerate() {
            set_delta(s, *d);
            s.sample(i64::try_from(i).unwrap() * M, None, None);
        }
    }

    #[test]
    fn sentiment_math_and_percentile() {
        // 30 samples: 29 zeros-ish baseline alternating 0/2 (mean 1, std 1), current 3.
        let mut s = HlpState::new(1_000 * M);
        let deltas: Vec<f64> = (0..30)
            .map(|i| if i % 2 == 0 { 0.0 } else { 2.0 })
            .collect();
        fill_history(&mut s, &deltas);
        set_delta(&mut s, 3.0);
        let now = 30 * M;
        let sent = s.sentiment(now, 24).unwrap();
        assert_eq!(sent.samples, 30);
        assert_eq!(sent.window_hours, 24);
        assert!((sent.mean_usd - 1.0).abs() < 1e-9);
        assert!((sent.std_usd - 1.0).abs() < 1e-9, "population std");
        assert!((sent.z_score - 2.0).abs() < 1e-9);
        assert!((sent.percentile - 100.0).abs() < 1e-9);
        assert_eq!(sent.signal, "retail_heavily_short");
        assert!((sent.net_delta_usd - 3.0).abs() < 1e-9);

        set_delta(&mut s, 1.0);
        let sent = s.sentiment(now, 24).unwrap();
        assert!(sent.z_score.abs() < 1e-9);
        assert_eq!(sent.signal, "neutral");
        assert!(
            (sent.percentile - 50.0).abs() < 1e-9,
            "15 of 30 samples <= 1"
        );
    }

    #[test]
    fn sentiment_signal_thresholds() {
        let mut s = HlpState::new(1_000 * M);
        let deltas: Vec<f64> = (0..30)
            .map(|i| if i % 2 == 0 { 0.0 } else { 2.0 })
            .collect();
        fill_history(&mut s, &deltas);
        // mean 1, std 1: the delta is the z-score plus one.
        for (delta, z, signal) in [
            (3.0, 2.0, "retail_heavily_short"),
            (2.5, 1.5, "retail_short"),
            (2.0, 1.0, "retail_short"),
            (1.9, 0.9, "neutral"),
            (0.1, -0.9, "neutral"),
            (0.0, -1.0, "retail_long"),
            (-0.5, -1.5, "retail_long"),
            (-1.0, -2.0, "retail_heavily_long"),
        ] {
            set_delta(&mut s, delta);
            let sent = s.sentiment(30 * M, 24).unwrap();
            assert!((sent.z_score - z).abs() < 1e-9, "{delta}");
            assert_eq!(sent.signal, signal, "{delta}");
        }
    }

    #[test]
    fn sentiment_needs_30_samples_and_nonzero_std() {
        let mut s = HlpState::new(1_000 * M);
        let few: Vec<f64> = (0..29).map(f64::from).collect();
        fill_history(&mut s, &few);
        set_delta(&mut s, 1_000.0);
        let sent = s.sentiment(30 * M, 24).unwrap();
        assert_eq!(sent.samples, 29);
        assert_eq!((sent.z_score, sent.signal), (0.0, "neutral"));
        assert!((sent.percentile - 100.0).abs() < 1e-9);

        let mut flat = HlpState::new(1_000 * M);
        fill_history(&mut flat, &[5.0; 40]);
        set_delta(&mut flat, 9.0);
        let sent = flat.sentiment(40 * M, 24).unwrap();
        assert_eq!((sent.std_usd, sent.z_score), (0.0, 0.0));
    }

    #[test]
    fn sentiment_window_selects_recent_samples() {
        let mut s = HlpState::new(10_000 * M);
        let h = 60 * M;
        for i in 0..4_i64 {
            set_delta(&mut s, f64::from(i32::try_from(i).unwrap()));
            s.sample(i * h, None, None);
        }
        // now = 3h: window 1h keeps samples at 2h and 3h.
        let sent = s.sentiment(3 * h, 1).unwrap();
        assert_eq!(sent.samples, 2);
        assert!((sent.mean_usd - 2.5).abs() < 1e-9);
        let none = s.sentiment(100 * h, 1).unwrap();
        assert_eq!(
            (none.samples, none.mean_usd, none.percentile),
            (0, 0.0, 0.0)
        );
    }
}

#[cfg(test)]
mod retain_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn strategy(n: u8) -> HlpStrategy {
        HlpStrategy {
            address: Address([n; 20]),
            name: None,
            account_value: 1.0,
            positions: Vec::new(),
            updated: 0,
        }
    }

    #[test]
    fn retain_drops_former_children() {
        let mut h = HlpState::new(60_000);
        h.upsert_strategy(strategy(1));
        h.upsert_strategy(strategy(2));
        h.retain_strategies(&[Address([2; 20])]);
        let left: Vec<Address> = h.strategies().into_iter().map(|s| s.address).collect();
        assert_eq!(left, vec![Address([2; 20])]);
    }
}
