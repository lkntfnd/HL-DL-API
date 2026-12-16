//! Order flow: per-coin, per-minute buy/sell buckets.
//!
//! Memory is O(coins x minutes in retention), independent of trade rate.

use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{Coin, Millis, Trade, TradeSide, Window};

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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowSummary {
    pub window: Window,
    pub total: CoinFlow,
    /// Sorted by `buy_usd + sell_usd` descending.
    pub coins: Vec<CoinFlow>,
}

/// One point of a cumulative volume delta series (per minute).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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
    pub fn new(retention_ms: Millis) -> Self {
        Self {
            retention_ms,
            by_coin: HashMap::new(),
        }
    }
    /// Add a trade to its minute bucket (out-of-order trades go to the right bucket).
    pub fn record(&mut self, t: &Trade) {
        if !t.notional.is_finite() || t.notional <= 0.0 {
            return;
        }
        let minute = t.time.saturating_sub(t.time.rem_euclid(MINUTE_MS));
        let buckets = self.by_coin.entry(t.coin.clone()).or_default();
        let Some(bucket) = bucket_mut(buckets, minute) else {
            return;
        };
        match t.side {
            TradeSide::Buy => {
                bucket.buy_usd += t.notional;
                bucket.buy_count = bucket.buy_count.saturating_add(1);
            }
            TradeSide::Sell => {
                bucket.sell_usd += t.notional;
                bucket.sell_count = bucket.sell_count.saturating_add(1);
            }
        }
    }
    /// Drop buckets older than retention; drop coins left empty.
    pub fn prune(&mut self, now: Millis) {
        let cutoff = now.saturating_sub(self.retention_ms);
        self.by_coin.retain(|_, buckets| {
            let idx = first_overlapping(buckets, cutoff);
            buckets.drain(..idx);
            !buckets.is_empty()
        });
    }
    /// Flow over `[now - window, now]`, optionally restricted to `coins`.
    #[must_use]
    pub fn summary(&self, window: Window, now: Millis, coins: Option<&[&str]>) -> FlowSummary {
        let start = now.saturating_sub(window.as_ms());
        let mut rows: Vec<CoinFlow> = self
            .by_coin
            .iter()
            .filter(|(coin, _)| coins.is_none_or(|f| f.contains(&&***coin)))
            .filter_map(|(coin, buckets)| {
                let idx = first_overlapping(buckets, start);
                let mut acc = Totals::default();
                let mut any = false;
                for b in buckets.range(idx..) {
                    acc.add(b);
                    any = true;
                }
                any.then(|| acc.into_flow(coin.clone()))
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.buy_usd + b.sell_usd)
                .total_cmp(&(a.buy_usd + a.sell_usd))
                .then_with(|| a.coin.cmp(&b.coin))
        });
        let mut total = Totals::default();
        for r in &rows {
            total.buy_usd += r.buy_usd;
            total.sell_usd += r.sell_usd;
            total.buy_count += r.buy_count;
            total.sell_count += r.sell_count;
        }
        FlowSummary {
            window,
            total: total.into_flow(Coin::from("ALL")),
            coins: rows,
        }
    }
    /// Per-minute CVD for one coin over the window, oldest first. Empty if unknown coin.
    #[must_use]
    pub fn cvd(&self, coin: &str, window: Window, now: Millis) -> Vec<CvdPoint> {
        let Some(buckets) = self.by_coin.get(coin) else {
            return Vec::new();
        };
        let idx = first_overlapping(buckets, now.saturating_sub(window.as_ms()));
        let mut cvd = 0.0;
        buckets
            .range(idx..)
            .map(|b| {
                let delta = b.buy_usd - b.sell_usd;
                cvd += delta;
                CvdPoint {
                    time: b.minute,
                    delta,
                    cvd,
                }
            })
            .collect()
    }
}

/// One per-minute flow bucket in persisted form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FlowBucketRecord {
    pub minute: Millis,
    pub buy_usd: f64,
    pub sell_usd: f64,
    pub buy_count: u32,
    pub sell_count: u32,
}

/// All flow buckets of one coin, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinFlowBuckets {
    pub coin: Coin,
    pub buckets: Vec<FlowBucketRecord>,
}

impl FlowBuckets {
    /// Every bucket, by coin (sorted) and minute (oldest first).
    #[must_use]
    pub fn export(&self) -> Vec<CoinFlowBuckets> {
        let mut out: Vec<CoinFlowBuckets> = self
            .by_coin
            .iter()
            .map(|(coin, buckets)| CoinFlowBuckets {
                coin: Coin::clone(coin),
                buckets: buckets
                    .iter()
                    .filter(|b| b.buy_usd.is_finite() && b.sell_usd.is_finite())
                    .map(|b| FlowBucketRecord {
                        minute: b.minute,
                        buy_usd: b.buy_usd,
                        sell_usd: b.sell_usd,
                        buy_count: b.buy_count,
                        sell_count: b.sell_count,
                    })
                    .collect(),
            })
            .collect();
        out.sort_by(|a, b| a.coin.cmp(&b.coin));
        out
    }
    /// Merge persisted buckets: a minute already present is summed with the
    /// record. Records outside retention at `now`, stamped after `max_time`,
    /// not aligned to a minute or with negative or non-finite sums are skipped.
    /// Returns `(imported, skipped)`.
    pub fn import(
        &mut self,
        coins: Vec<CoinFlowBuckets>,
        now: Millis,
        max_time: Millis,
    ) -> (usize, usize) {
        let min_minute = now
            .saturating_sub(self.retention_ms)
            .saturating_sub(MINUTE_MS - 1);
        let (mut imported, mut skipped) = (0, 0);
        for CoinFlowBuckets { coin, mut buckets } in coins {
            buckets.sort_by_key(|b| b.minute);
            let valid = |b: &FlowBucketRecord| {
                b.minute >= min_minute
                    && b.minute <= max_time
                    && b.minute.rem_euclid(MINUTE_MS) == 0
                    && [b.buy_usd, b.sell_usd]
                        .iter()
                        .all(|x| x.is_finite() && *x >= 0.0)
            };
            let before = buckets.len();
            buckets.retain(valid);
            skipped += before - buckets.len();
            if buckets.is_empty() {
                continue;
            }
            let dest = self.by_coin.entry(coin).or_default();
            for r in buckets {
                let Some(b) = bucket_mut(dest, r.minute) else {
                    continue;
                };
                b.buy_usd += r.buy_usd;
                b.sell_usd += r.sell_usd;
                b.buy_count = b.buy_count.saturating_add(r.buy_count);
                b.sell_count = b.sell_count.saturating_add(r.sell_count);
                imported += 1;
            }
        }
        (imported, skipped)
    }
}

const MINUTE_MS: Millis = 60_000;

/// Index of the first bucket whose minute overlaps `[start, ..)`.
fn first_overlapping(buckets: &VecDeque<Bucket>, start: Millis) -> usize {
    let min_minute = start.saturating_sub(MINUTE_MS - 1);
    buckets.partition_point(|b| b.minute < min_minute)
}

/// The bucket for `minute`, inserted in order if absent.
fn bucket_mut(buckets: &mut VecDeque<Bucket>, minute: Millis) -> Option<&mut Bucket> {
    let idx = buckets.partition_point(|b| b.minute < minute);
    if buckets.get(idx).is_none_or(|b| b.minute != minute) {
        buckets.insert(
            idx,
            Bucket {
                minute,
                ..Bucket::default()
            },
        );
    }
    buckets.get_mut(idx)
}

#[derive(Default)]
struct Totals {
    buy_usd: f64,
    sell_usd: f64,
    buy_count: u64,
    sell_count: u64,
}

impl Totals {
    fn add(&mut self, b: &Bucket) {
        self.buy_usd += b.buy_usd;
        self.sell_usd += b.sell_usd;
        self.buy_count += u64::from(b.buy_count);
        self.sell_count += u64::from(b.sell_count);
    }

    fn into_flow(self, coin: Coin) -> CoinFlow {
        let net_usd = self.buy_usd - self.sell_usd;
        let volume = self.buy_usd + self.sell_usd;
        let imbalance = if volume > 0.0 {
            (net_usd / volume).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        CoinFlow {
            coin,
            buy_usd: self.buy_usd,
            sell_usd: self.sell_usd,
            buy_count: self.buy_count,
            sell_count: self.sell_count,
            net_usd,
            imbalance,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const M: Millis = 60_000;

    fn trade(coin: &str, side: TradeSide, notional: f64, time: Millis) -> Trade {
        Trade {
            coin: Coin::from(coin),
            side,
            px: 1.0,
            sz: notional,
            notional,
            time,
            tid: 0,
            hash: None,
            buyer: None,
            seller: None,
        }
    }

    fn flow() -> FlowBuckets {
        FlowBuckets::new(24 * 60 * M)
    }

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn summary_math_and_sorting() {
        let mut f = flow();
        let now = 100 * M;
        f.record(&trade("BTC", TradeSide::Buy, 300.0, now - M));
        f.record(&trade("BTC", TradeSide::Sell, 100.0, now - M));
        f.record(&trade("ETH", TradeSide::Sell, 1_000.0, now - 2 * M));
        let s = f.summary(Window::M5, now, None);
        assert_eq!(s.window, Window::M5);
        assert_eq!(&*s.total.coin, "ALL");
        assert!(approx(s.total.buy_usd, 300.0));
        assert!(approx(s.total.sell_usd, 1_100.0));
        assert_eq!((s.total.buy_count, s.total.sell_count), (1, 2));
        assert!(approx(s.total.net_usd, -800.0));
        assert!(approx(s.total.imbalance, -800.0 / 1_400.0));
        let names: Vec<&str> = s.coins.iter().map(|c| &*c.coin).collect();
        assert_eq!(names, ["ETH", "BTC"]);
        let btc = &s.coins[1];
        assert!(approx(btc.imbalance, 0.5));
        assert!(s.coins.iter().all(|c| (-1.0..=1.0).contains(&c.imbalance)));
    }

    #[test]
    fn imbalance_extremes_and_empty() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 50.0, 10 * M));
        let s = f.summary(Window::M5, 10 * M, None);
        assert!(approx(s.total.imbalance, 1.0));
        let empty = f.summary(Window::M5, 1_000 * M, None);
        assert!(empty.coins.is_empty());
        assert!(approx(empty.total.imbalance, 0.0));
        assert!(approx(empty.total.buy_usd, 0.0));
    }

    #[test]
    fn coin_filter_is_exact() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 10.0, 10 * M));
        f.record(&trade("ETH", TradeSide::Buy, 20.0, 10 * M));
        f.record(&trade("xyz:BTC", TradeSide::Buy, 40.0, 10 * M));
        let s = f.summary(Window::H1, 10 * M, Some(&["BTC", "SOL"]));
        assert_eq!(s.coins.len(), 1);
        assert_eq!(&*s.coins[0].coin, "BTC");
        assert!(approx(s.total.buy_usd, 10.0));
        let none = f.summary(Window::H1, 10 * M, Some(&[]));
        assert!(none.coins.is_empty());
    }

    #[test]
    fn window_includes_overlapping_minute() {
        let mut f = flow();
        let now = 10 * M;
        // Window start is now - 5m = 5m; the minute at 4m ends at 5m and does not overlap.
        f.record(&trade("BTC", TradeSide::Buy, 1.0, 4 * M));
        f.record(&trade("BTC", TradeSide::Buy, 2.0, 4 * M + 59_999));
        assert!(approx(f.summary(Window::M5, now, None).total.buy_usd, 0.0));
        // A window starting at 5m - 1 ms overlaps the minute that began at 4m.
        let s = f.summary(Window::M5, now - 1, None);
        assert!(approx(s.total.buy_usd, 3.0));
        f.record(&trade("BTC", TradeSide::Buy, 4.0, 5 * M));
        assert!(approx(f.summary(Window::M5, now, None).total.buy_usd, 4.0));
    }

    #[test]
    fn invalid_notional_is_ignored() {
        let mut f = flow();
        for n in [0.0, -5.0, f64::NAN, f64::INFINITY] {
            f.record(&trade("BTC", TradeSide::Buy, n, 10 * M));
        }
        assert!(f.summary(Window::H24, 10 * M, None).coins.is_empty());
        assert!(f.cvd("BTC", Window::H24, 10 * M).is_empty());
    }

    #[test]
    fn late_trades_land_in_the_right_bucket() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 1.0, 10 * M + 5));
        f.record(&trade("BTC", TradeSide::Buy, 2.0, 12 * M));
        f.record(&trade("BTC", TradeSide::Sell, 4.0, 11 * M + 10));
        f.record(&trade("BTC", TradeSide::Buy, 8.0, 10 * M + 59_000));
        f.record(&trade("BTC", TradeSide::Buy, 16.0, 9 * M));
        let pts = f.cvd("BTC", Window::H1, 12 * M);
        let got: Vec<(Millis, f64)> = pts.iter().map(|p| (p.time, p.delta)).collect();
        assert_eq!(
            got,
            [(9 * M, 16.0), (10 * M, 9.0), (11 * M, -4.0), (12 * M, 2.0)]
        );
    }

    #[test]
    fn negative_time_buckets_use_euclid_minute() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 1.0, -1));
        let pts = f.cvd("BTC", Window::H1, 0);
        assert_eq!(pts.len(), 1);
        assert_eq!(pts[0].time, -M);
    }

    #[test]
    fn cvd_is_running_sum_oldest_first() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 10.0, 8 * M));
        f.record(&trade("BTC", TradeSide::Sell, 25.0, 9 * M));
        f.record(&trade("BTC", TradeSide::Buy, 5.0, 10 * M));
        f.record(&trade("ETH", TradeSide::Buy, 99.0, 10 * M));
        let pts = f.cvd("BTC", Window::M5, 10 * M);
        let cvds: Vec<f64> = pts.iter().map(|p| p.cvd).collect();
        assert_eq!(cvds, [10.0, -15.0, -10.0]);
        let times: Vec<Millis> = pts.iter().map(|p| p.time).collect();
        assert_eq!(times, [8 * M, 9 * M, 10 * M]);
        assert!(f.cvd("DOGE", Window::M5, 10 * M).is_empty());
    }

    #[test]
    fn cvd_respects_window() {
        let mut f = flow();
        f.record(&trade("BTC", TradeSide::Buy, 10.0, 0));
        f.record(&trade("BTC", TradeSide::Buy, 5.0, 20 * M));
        let pts = f.cvd("BTC", Window::M5, 20 * M);
        assert_eq!(pts.len(), 1);
        assert!(approx(pts[0].cvd, 5.0));
    }

    #[test]
    fn export_import_round_trip_merges_and_skips_invalid() {
        let mut f = FlowBuckets::new(60 * M);
        f.record(&trade("BTC", TradeSide::Buy, 10.0, 100 * M));
        f.record(&trade("BTC", TradeSide::Sell, 4.0, 101 * M));
        f.record(&trade("ETH", TradeSide::Buy, 7.0, 101 * M));
        let exported = f.export();
        assert_eq!(
            exported.iter().map(|c| &*c.coin).collect::<Vec<_>>(),
            ["BTC", "ETH"]
        );
        let mut g = FlowBuckets::new(60 * M);
        assert_eq!(g.import(exported.clone(), 101 * M, 101 * M), (3, 0));
        assert_eq!(g.export(), exported);
        // Same minute again: summed.
        g.import(exported, 101 * M, 101 * M);
        assert!(approx(
            g.summary(Window::H1, 101 * M, Some(&["BTC"])).total.buy_usd,
            20.0
        ));
        let bad = vec![CoinFlowBuckets {
            coin: Coin::from("SOL"),
            buckets: vec![
                FlowBucketRecord {
                    minute: 10 * M, // expired
                    buy_usd: 1.0,
                    ..FlowBucketRecord::default()
                },
                FlowBucketRecord {
                    minute: 100 * M + 1, // not aligned
                    ..FlowBucketRecord::default()
                },
                FlowBucketRecord {
                    minute: 100 * M,
                    buy_usd: -1.0,
                    ..FlowBucketRecord::default()
                },
                FlowBucketRecord {
                    minute: 200 * M, // future
                    ..FlowBucketRecord::default()
                },
            ],
        }];
        assert_eq!(g.import(bad, 101 * M, 101 * M), (0, 4));
        assert!(g.cvd("SOL", Window::H24, 101 * M).is_empty());
    }

    #[test]
    fn prune_drops_old_buckets_and_empty_coins() {
        let mut f = FlowBuckets::new(10 * M);
        f.record(&trade("OLD", TradeSide::Buy, 1.0, 0));
        f.record(&trade("BTC", TradeSide::Buy, 1.0, 0));
        f.record(&trade("BTC", TradeSide::Buy, 1.0, 20 * M));
        f.prune(20 * M);
        assert_eq!(f.by_coin.len(), 1);
        assert_eq!(f.by_coin.get("BTC").map(VecDeque::len), Some(1));
        f.prune(100 * M);
        assert!(f.by_coin.is_empty());
    }
}
