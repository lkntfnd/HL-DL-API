//! Trade-derived 1-minute bars, open-interest history and cross-venue funding.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use serde::{Deserialize, Serialize};

use crate::{AssetCtx, Coin, Millis, Trade, Window};

/// One OHLCV bar. `time` is the bar start (epoch ms, aligned to the interval).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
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

const MINUTE_MS: Millis = 60_000;

/// Start of the minute containing `t`.
fn minute_of(t: Millis) -> Millis {
    t - t.rem_euclid(MINUTE_MS)
}

/// A 1-minute bar plus the trade times that decided its open and close.
#[derive(Clone, Copy, Debug)]
struct Slot {
    bar: Bar,
    first_t: Millis,
    last_t: Millis,
}

/// Per-coin 1-minute bars built from the public trade tape.
#[derive(Debug)]
pub struct BarStore {
    retention_ms: Millis,
    by_coin: HashMap<Coin, VecDeque<Slot>>,
}

impl BarStore {
    #[must_use]
    pub fn new(retention_ms: Millis) -> Self {
        Self {
            retention_ms,
            by_coin: HashMap::new(),
        }
    }
    /// Fold a trade into its minute bar (late trades update the right bar; open
    /// and close follow trade time within the minute).
    pub fn record(&mut self, t: &Trade) {
        let valid = |x: f64| x.is_finite() && x > 0.0;
        if !valid(t.px) || !valid(t.sz) {
            return;
        }
        let minute = minute_of(t.time);
        let slots = self.by_coin.entry(Arc::clone(&t.coin)).or_default();
        let idx = match slots.back() {
            Some(last) if last.bar.time < minute => slots.len(),
            _ => slots.partition_point(|s| s.bar.time < minute),
        };
        if let Some(slot) = slots.get_mut(idx).filter(|s| s.bar.time == minute) {
            if t.time < slot.first_t {
                slot.first_t = t.time;
                slot.bar.open = t.px;
            }
            if t.time >= slot.last_t {
                slot.last_t = t.time;
                slot.bar.close = t.px;
            }
            slot.bar.high = slot.bar.high.max(t.px);
            slot.bar.low = slot.bar.low.min(t.px);
            slot.bar.volume += t.sz;
            slot.bar.volume_usd += t.px * t.sz;
            slot.bar.trades = slot.bar.trades.saturating_add(1);
        } else {
            slots.insert(
                idx,
                Slot {
                    bar: Bar {
                        time: minute,
                        open: t.px,
                        high: t.px,
                        low: t.px,
                        close: t.px,
                        volume: t.sz,
                        volume_usd: t.px * t.sz,
                        trades: 1,
                    },
                    first_t: t.time,
                    last_t: t.time,
                },
            );
        }
    }
    /// Drop bars older than the retention window.
    pub fn prune(&mut self, now: Millis) {
        let cutoff = now.saturating_sub(self.retention_ms);
        self.by_coin.retain(|_, slots| {
            let n = slots.partition_point(|s| s.bar.time < cutoff);
            slots.drain(..n);
            !slots.is_empty()
        });
    }
    /// Bars of `interval_min` minutes (1, 5, 15, 60, 240, 1440) aggregated from
    /// 1-minute bars with `start <= time <= end`, oldest first, at most `limit`
    /// (the newest `limit` when capped). Unknown coin or interval 0 → empty.
    #[must_use]
    pub fn bars(
        &self,
        coin: &str,
        interval_min: u32,
        start: Millis,
        end: Millis,
        limit: usize,
    ) -> Vec<Bar> {
        let interval = Millis::from(interval_min) * MINUTE_MS;
        if interval == 0 || limit == 0 || start > end {
            return Vec::new();
        }
        let Some(slots) = self.by_coin.get(coin) else {
            return Vec::new();
        };
        let bucket_of = |t: Millis| t - t.rem_euclid(interval);
        // First bucket start >= `start`; one past the last bar of the bucket containing `end`.
        let rem = start.rem_euclid(interval);
        let lo = if rem == 0 {
            start
        } else {
            start.saturating_add(interval - rem)
        };
        let hi = bucket_of(end).saturating_add(interval);
        let from = slots.partition_point(|s| s.bar.time < lo);
        let to = slots.partition_point(|s| s.bar.time < hi);
        if from >= to {
            return Vec::new();
        }
        let mut out: Vec<Bar> = Vec::new();
        // Walk newest to oldest so a small `limit` touches few bars.
        for slot in slots.range(from..to).rev() {
            let b = &slot.bar;
            let bucket = bucket_of(b.time);
            match out.last_mut() {
                Some(cur) if cur.time == bucket => {
                    cur.open = b.open;
                    cur.high = cur.high.max(b.high);
                    cur.low = cur.low.min(b.low);
                    cur.volume += b.volume;
                    cur.volume_usd += b.volume_usd;
                    cur.trades = cur.trades.saturating_add(b.trades);
                }
                _ => {
                    if out.len() == limit {
                        break;
                    }
                    out.push(Bar { time: bucket, ..*b });
                }
            }
        }
        out.reverse();
        out
    }
    /// Coins with at least one bar, sorted.
    #[must_use]
    pub fn coins(&self) -> Vec<Coin> {
        let mut coins: Vec<Coin> = self.by_coin.keys().cloned().collect();
        coins.sort();
        coins
    }
}

/// One 1-minute bar in persisted form, with the trade times that decided its
/// open (`first_t`) and close (`last_t`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BarRecord {
    pub time: Millis,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub volume_usd: f64,
    pub trades: u32,
    pub first_t: Millis,
    pub last_t: Millis,
}

impl BarRecord {
    fn valid(&self) -> bool {
        let px = [self.open, self.high, self.low, self.close];
        px.iter().all(|x| x.is_finite() && *x > 0.0)
            && self.high >= self.low
            && [self.volume, self.volume_usd]
                .iter()
                .all(|x| x.is_finite() && *x >= 0.0)
            && minute_of(self.time) == self.time
            && minute_of(self.first_t) == self.time
            && minute_of(self.last_t) == self.time
            && self.first_t <= self.last_t
    }
}

/// All 1-minute bars of one coin, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinBars {
    pub coin: Coin,
    pub bars: Vec<BarRecord>,
}

impl BarStore {
    /// Every 1-minute bar, by coin (sorted) and time (oldest first).
    #[must_use]
    pub fn export(&self) -> Vec<CoinBars> {
        let mut out: Vec<CoinBars> = self
            .by_coin
            .iter()
            .map(|(coin, slots)| CoinBars {
                coin: Arc::clone(coin),
                bars: slots
                    .iter()
                    .map(|s| BarRecord {
                        time: s.bar.time,
                        open: s.bar.open,
                        high: s.bar.high,
                        low: s.bar.low,
                        close: s.bar.close,
                        volume: s.bar.volume,
                        volume_usd: s.bar.volume_usd,
                        trades: s.bar.trades,
                        first_t: s.first_t,
                        last_t: s.last_t,
                    })
                    .filter(BarRecord::valid)
                    .collect(),
            })
            .collect();
        out.sort_by(|a, b| a.coin.cmp(&b.coin));
        out
    }
    /// Merge persisted bars. A minute already present is combined as if the
    /// record's trades had been recorded into it. Bars outside retention at
    /// `now`, stamped after `max_time` or inconsistent are skipped.
    /// Returns `(imported, skipped)`.
    pub fn import(
        &mut self,
        coins: Vec<CoinBars>,
        now: Millis,
        max_time: Millis,
    ) -> (usize, usize) {
        let cutoff = now.saturating_sub(self.retention_ms);
        let (mut imported, mut skipped) = (0, 0);
        for CoinBars { coin, mut bars } in coins {
            let before = bars.len();
            bars.retain(|b| b.valid() && b.time >= cutoff && b.time <= max_time);
            skipped += before - bars.len();
            if bars.is_empty() {
                continue;
            }
            bars.sort_by_key(|b| b.time);
            let slots = self.by_coin.entry(coin).or_default();
            for r in bars {
                let idx = match slots.back() {
                    Some(last) if last.bar.time < r.time => slots.len(),
                    _ => slots.partition_point(|s| s.bar.time < r.time),
                };
                imported += 1;
                let Some(slot) = slots.get_mut(idx).filter(|s| s.bar.time == r.time) else {
                    slots.insert(
                        idx,
                        Slot {
                            bar: Bar {
                                time: r.time,
                                open: r.open,
                                high: r.high,
                                low: r.low,
                                close: r.close,
                                volume: r.volume,
                                volume_usd: r.volume_usd,
                                trades: r.trades,
                            },
                            first_t: r.first_t,
                            last_t: r.last_t,
                        },
                    );
                    continue;
                };
                if r.first_t < slot.first_t {
                    slot.first_t = r.first_t;
                    slot.bar.open = r.open;
                }
                if r.last_t > slot.last_t {
                    slot.last_t = r.last_t;
                    slot.bar.close = r.close;
                }
                slot.bar.high = slot.bar.high.max(r.high);
                slot.bar.low = slot.bar.low.min(r.low);
                slot.bar.volume += r.volume;
                slot.bar.volume_usd += r.volume_usd;
                slot.bar.trades = slot.bar.trades.saturating_add(r.trades);
            }
        }
        (imported, skipped)
    }
}

/// Open interest, funding and mark price sampled at most once per minute.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OiPoint {
    pub time: Millis,
    pub open_interest: f64,
    pub open_interest_usd: f64,
    pub funding: f64,
    pub mark_px: f64,
}

/// Change of open interest over a window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    pub fn new(retention_ms: Millis) -> Self {
        Self {
            retention_ms,
            by_coin: HashMap::new(),
        }
    }
    /// Append a point for `ctx.coin` if the last point is in an earlier minute
    /// (otherwise overwrite the last point of the same minute). The point is
    /// stamped with the minute of `ctx.updated`; contexts older than the last
    /// point and contexts with non-finite values are ignored.
    pub fn record(&mut self, ctx: &AssetCtx) {
        let finite = [
            ctx.open_interest,
            ctx.open_interest_usd,
            ctx.funding,
            ctx.mark_px,
        ]
        .iter()
        .all(|x| x.is_finite());
        if !finite {
            return;
        }
        let point = OiPoint {
            time: minute_of(ctx.updated),
            open_interest: ctx.open_interest,
            open_interest_usd: ctx.open_interest_usd,
            funding: ctx.funding,
            mark_px: ctx.mark_px,
        };
        let points = self.by_coin.entry(Arc::clone(&ctx.coin)).or_default();
        match points.back_mut() {
            Some(last) if last.time == point.time => *last = point,
            Some(last) if last.time > point.time => {}
            _ => points.push_back(point),
        }
    }
    /// Drop points older than the retention window.
    pub fn prune(&mut self, now: Millis) {
        let cutoff = now.saturating_sub(self.retention_ms);
        self.by_coin.retain(|_, points| {
            let n = points.partition_point(|p| p.time < cutoff);
            points.drain(..n);
            !points.is_empty()
        });
    }
    /// Points with `start <= time <= end`, oldest first.
    #[must_use]
    pub fn series(&self, coin: &str, start: Millis, end: Millis) -> Vec<OiPoint> {
        let Some(points) = self.by_coin.get(coin) else {
            return Vec::new();
        };
        let from = points.partition_point(|p| p.time < start);
        let to = points.partition_point(|p| p.time <= end);
        if from >= to {
            return Vec::new();
        }
        points.range(from..to).copied().collect()
    }
    /// For every coin with a point at or before `now - window` and a latest
    /// point: the change between the newest point at or before the window start
    /// and the latest point. Sorted by `|change_usd|` descending.
    #[must_use]
    pub fn changes(&self, window: Window, now: Millis) -> Vec<OiChange> {
        let target = now.saturating_sub(window.as_ms());
        let mut out: Vec<OiChange> = self
            .by_coin
            .iter()
            .filter_map(|(coin, points)| {
                let latest = points.back()?;
                let idx = points.partition_point(|p| p.time <= target);
                let base = points.get(idx.checked_sub(1)?)?;
                let change_usd = latest.open_interest_usd - base.open_interest_usd;
                let pct = |from: f64, to: f64| {
                    if from == 0.0 {
                        0.0
                    } else {
                        (to - from) / from * 100.0
                    }
                };
                Some(OiChange {
                    coin: Arc::clone(coin),
                    from_usd: base.open_interest_usd,
                    to_usd: latest.open_interest_usd,
                    change_usd,
                    change_pct: pct(base.open_interest_usd, latest.open_interest_usd),
                    price_change_pct: pct(base.mark_px, latest.mark_px),
                })
            })
            .collect();
        out.sort_by(|a, b| {
            b.change_usd
                .abs()
                .total_cmp(&a.change_usd.abs())
                .then_with(|| a.coin.cmp(&b.coin))
        });
        out
    }
}

/// Open-interest history of one coin, oldest first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinOiHistory {
    pub coin: Coin,
    pub points: Vec<OiPoint>,
}

impl OiHistory {
    /// Every point, by coin (sorted) and time (oldest first).
    #[must_use]
    pub fn export(&self) -> Vec<CoinOiHistory> {
        let mut out: Vec<CoinOiHistory> = self
            .by_coin
            .iter()
            .map(|(coin, points)| CoinOiHistory {
                coin: Arc::clone(coin),
                points: points.iter().copied().filter(oi_point_valid).collect(),
            })
            .collect();
        out.sort_by(|a, b| a.coin.cmp(&b.coin));
        out
    }
    /// Merge persisted points. A minute already present keeps its current
    /// point. Points outside retention at `now`, stamped after `max_time`,
    /// not aligned to a minute or non-finite are skipped.
    /// Returns `(imported, skipped)`.
    pub fn import(
        &mut self,
        coins: Vec<CoinOiHistory>,
        now: Millis,
        max_time: Millis,
    ) -> (usize, usize) {
        let cutoff = now.saturating_sub(self.retention_ms);
        let (mut imported, mut skipped) = (0, 0);
        for CoinOiHistory { coin, mut points } in coins {
            let before = points.len();
            points.retain(|p| oi_point_valid(p) && p.time >= cutoff && p.time <= max_time);
            skipped += before - points.len();
            if points.is_empty() {
                continue;
            }
            points.sort_by_key(|p| p.time);
            let dest = self.by_coin.entry(coin).or_default();
            for p in points {
                let idx = match dest.back() {
                    Some(last) if last.time < p.time => dest.len(),
                    _ => dest.partition_point(|x| x.time < p.time),
                };
                if dest.get(idx).is_some_and(|x| x.time == p.time) {
                    skipped += 1;
                } else {
                    dest.insert(idx, p);
                    imported += 1;
                }
            }
        }
        (imported, skipped)
    }
}

fn oi_point_valid(p: &OiPoint) -> bool {
    minute_of(p.time) == p.time
        && [p.open_interest, p.open_interest_usd, p.funding, p.mark_px]
            .iter()
            .all(|x| x.is_finite())
}

/// Funding of one coin on one venue, normalised to an hourly rate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PredictedFunding {
    pub coin: Coin,
    pub venues: Vec<FundingVenue>,
    pub updated: Millis,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::TradeSide;

    const M: Millis = 60_000;

    fn trade(coin: &str, px: f64, sz: f64, time: Millis) -> Trade {
        Trade {
            coin: Coin::from(coin),
            side: TradeSide::Buy,
            px,
            sz,
            notional: px * sz,
            time,
            tid: 0,
            hash: None,
            buyer: None,
            seller: None,
        }
    }

    fn store_with(rows: &[(Millis, f64)]) -> BarStore {
        let mut s = BarStore::new(1_000 * M);
        for &(t, px) in rows {
            s.record(&trade("BTC", px, 1.0, t));
        }
        s
    }

    #[test]
    fn open_close_follow_trade_time_and_ties_keep_later_arrival() {
        let mut s = BarStore::new(100 * M);
        s.record(&trade("BTC", 105.0, 2.0, M + 30_000));
        s.record(&trade("BTC", 100.0, 1.0, M + 10_000)); // earlier: becomes open
        s.record(&trade("BTC", 120.0, 1.0, M + 50_000)); // later: becomes close
        s.record(&trade("BTC", 90.0, 1.0, M + 50_000)); // tie on close time: later arrival wins
        s.record(&trade("BTC", 111.0, 1.0, M + 10_000)); // tie on open time: first arrival stays
        let bars = s.bars("BTC", 1, 0, 10 * M, 10);
        assert_eq!(bars.len(), 1);
        let b = bars[0];
        assert_eq!(b.time, M);
        assert_eq!((b.open, b.close), (100.0, 90.0));
        assert_eq!((b.high, b.low), (120.0, 90.0));
        assert!((b.volume - 6.0).abs() < 1e-9);
        assert!((b.volume_usd - (210.0 + 100.0 + 120.0 + 90.0 + 111.0)).abs() < 1e-9);
        assert_eq!(b.trades, 5);
    }

    #[test]
    fn invalid_trades_are_ignored() {
        let mut s = BarStore::new(100 * M);
        for (px, sz) in [
            (f64::NAN, 1.0),
            (1.0, f64::INFINITY),
            (0.0, 1.0),
            (-1.0, 1.0),
            (1.0, 0.0),
            (1.0, -2.0),
        ] {
            s.record(&trade("BTC", px, sz, 0));
        }
        assert!(s.coins().is_empty());
    }

    #[test]
    fn late_trades_update_older_bar_or_insert_in_order() {
        let mut s = store_with(&[(0, 10.0), (2 * M, 30.0)]);
        s.record(&trade("BTC", 20.0, 1.0, M + 30_000)); // missing middle minute
        s.record(&trade("BTC", 15.0, 1.0, M + 10_000)); // earlier than its open
        s.record(&trade("BTC", 5.0, 1.0, 1_000)); // after minute 0's only trade, behind the head
        let bars = s.bars("BTC", 1, 0, 5 * M, 10);
        let times: Vec<Millis> = bars.iter().map(|b| b.time).collect();
        assert_eq!(times, [0, M, 2 * M]);
        assert_eq!((bars[0].open, bars[0].close), (10.0, 5.0));
        assert_eq!(bars[0].trades, 2);
        assert_eq!((bars[1].open, bars[1].close), (15.0, 20.0));
        assert_eq!(bars[1].trades, 2);
    }

    #[test]
    fn negative_times_align_with_euclid() {
        let s = store_with(&[(-1, 1.0)]);
        assert_eq!(s.bars("BTC", 1, -2 * M, 0, 10)[0].time, -M);
    }

    #[test]
    fn aggregates_across_intervals() {
        // Minutes 0..=9, price = minute index + 1; two trades in minute 7.
        let mut s = BarStore::new(1_000 * M);
        for i in 0..10_i64 {
            #[allow(clippy::cast_precision_loss)]
            let px = (i + 1) as f64;
            s.record(&trade("BTC", px, 1.0, i * M));
        }
        s.record(&trade("BTC", 50.0, 1.0, 7 * M + 1));
        let five = s.bars("BTC", 5, 0, 10 * M, 10);
        assert_eq!(five.len(), 2);
        assert_eq!(five[0].time, 0);
        assert_eq!((five[0].open, five[0].close), (1.0, 5.0));
        assert_eq!((five[0].high, five[0].low), (5.0, 1.0));
        assert_eq!(five[0].trades, 5);
        assert_eq!(five[1].time, 5 * M);
        assert_eq!((five[1].open, five[1].close), (6.0, 10.0));
        assert_eq!((five[1].high, five[1].low), (50.0, 6.0));
        assert!((five[1].volume - 6.0).abs() < 1e-9);
        assert_eq!(five[1].trades, 6);
        let ten = s.bars("BTC", 10, 0, 10 * M, 10);
        assert_eq!(ten.len(), 1);
        assert_eq!((ten[0].open, ten[0].close), (1.0, 10.0));
        assert_eq!(ten[0].trades, 11);
        assert!((ten[0].volume_usd - (55.0 + 50.0)).abs() < 1e-9);
    }

    #[test]
    fn range_is_by_bucket_start_and_inclusive() {
        let rows: Vec<(Millis, f64)> = (0..10).map(|i| (i * M, 1.0)).collect();
        let s = store_with(&rows);
        // Bucket starts 0 and 5m; start=1 excludes the 0 bucket, end=5m includes the 5m bucket.
        let got = s.bars("BTC", 5, 1, 5 * M, 10);
        assert_eq!(got.iter().map(|b| b.time).collect::<Vec<_>>(), [5 * M]);
        // end inside the 5m bucket keeps the whole bucket, including bars after `end`.
        let got = s.bars("BTC", 5, 0, 6 * M, 10);
        assert_eq!(got.len(), 2);
        assert_eq!(got[1].trades, 5);
        // 1-minute bars: exact bounds.
        assert_eq!(s.bars("BTC", 1, 2 * M, 4 * M, 10).len(), 3);
        assert!(s.bars("BTC", 1, 4 * M, 2 * M, 10).is_empty());
        assert!(s.bars("BTC", 1, 100 * M, 200 * M, 10).is_empty());
    }

    #[test]
    fn limit_keeps_newest_and_zero_is_empty() {
        let rows: Vec<(Millis, f64)> = (0..10).map(|i| (i * M, 1.0)).collect();
        let s = store_with(&rows);
        let got = s.bars("BTC", 1, 0, 10 * M, 3);
        assert_eq!(
            got.iter().map(|b| b.time).collect::<Vec<_>>(),
            [7 * M, 8 * M, 9 * M]
        );
        let got = s.bars("BTC", 5, 0, 10 * M, 1);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].time, 5 * M);
        assert_eq!(got[0].trades, 5, "capped bucket is still complete");
        assert!(s.bars("BTC", 1, 0, 10 * M, 0).is_empty());
    }

    #[test]
    fn unknown_coin_and_zero_interval_are_empty() {
        let s = store_with(&[(0, 1.0)]);
        assert!(s.bars("ETH", 1, 0, M, 10).is_empty());
        assert!(s.bars("BTC", 0, 0, M, 10).is_empty());
        assert!(s.bars("btc", 1, 0, M, 10).is_empty());
        assert!(!s.bars("BTC", 1440, i64::MIN, i64::MAX, 10).is_empty());
    }

    #[test]
    fn coins_sorted_and_prune_drops_old_bars_and_empty_coins() {
        let mut s = BarStore::new(10 * M);
        s.record(&trade("ETH", 1.0, 1.0, 0));
        s.record(&trade("BTC", 1.0, 1.0, 0));
        s.record(&trade("BTC", 1.0, 1.0, 20 * M));
        let names: Vec<String> = s.coins().iter().map(ToString::to_string).collect();
        assert_eq!(names, ["BTC", "ETH"]);
        s.prune(20 * M);
        assert_eq!(s.coins().len(), 1);
        assert_eq!(s.bars("BTC", 1, 0, 30 * M, 10).len(), 1);
        s.prune(10_000 * M);
        assert!(s.coins().is_empty());
    }

    #[test]
    fn bars_export_import_round_trip_and_merge() {
        let mut s = BarStore::new(100 * M);
        s.record(&trade("BTC", 100.0, 1.0, 50 * M + 10_000));
        s.record(&trade("BTC", 110.0, 1.0, 50 * M + 20_000));
        s.record(&trade("ETH", 5.0, 2.0, 51 * M));
        s.record(&trade("OLD", 5.0, 2.0, 0));
        let exported = s.export();
        let mut r = BarStore::new(100 * M);
        // `OLD` is outside retention at 120m.
        assert_eq!(r.import(exported.clone(), 120 * M, 120 * M), (2, 1));
        assert_eq!(r.coins().len(), 2);
        assert_eq!(
            r.bars("BTC", 1, 0, 200 * M, 10),
            s.bars("BTC", 1, 0, 200 * M, 10)
        );
        // A live bar in the same minute merges with the persisted one.
        let mut live = BarStore::new(100 * M);
        live.record(&trade("BTC", 90.0, 1.0, 50 * M + 30_000));
        live.import(exported, 60 * M, 60 * M);
        let b = live.bars("BTC", 1, 0, 200 * M, 10)[0];
        assert_eq!((b.open, b.close, b.high, b.low), (100.0, 90.0, 110.0, 90.0));
        assert_eq!(b.trades, 3);
        // Inconsistent records are skipped.
        let mut bad = s.export();
        bad[0].bars[0].first_t += 2 * M;
        bad[0].bars[0].high = f64::NAN;
        let mut e = BarStore::new(100 * M);
        assert_eq!(e.import(bad, 60 * M, 60 * M).1, 1);
    }

    #[test]
    fn oi_export_import_keeps_live_points() {
        let mut h = OiHistory::new(100 * M);
        for i in 0..5 {
            h.record(&ctx("BTC", 50 * M + i * M, 10.0 + 1.0, 1.0));
        }
        let exported = h.export();
        let mut live = OiHistory::new(100 * M);
        live.record(&ctx("BTC", 54 * M, 999.0, 1.0));
        // 50m sits exactly on the retention cutoff (kept); 54m is already present (live kept).
        let (imported, skipped) = live.import(exported, 150 * M, 150 * M);
        assert_eq!((imported, skipped), (4, 1));
        let pts = live.series("BTC", 0, 200 * M);
        assert_eq!(pts.len(), 5);
        assert!((pts[4].open_interest_usd - 999.0).abs() < 1e-9);
        let mut fresh = OiHistory::new(100 * M);
        fresh.import(h.export(), 60 * M, 60 * M);
        assert_eq!(fresh.export(), h.export());
        // A future point is skipped.
        let mut future = OiHistory::new(100 * M);
        assert_eq!(future.import(h.export(), 60 * M, 52 * M), (3, 2));
    }

    fn ctx(coin: &str, updated: Millis, oi_usd: f64, mark: f64) -> AssetCtx {
        AssetCtx {
            coin: Coin::from(coin),
            dex: "".into(),
            mark_px: mark,
            mid_px: None,
            oracle_px: mark,
            funding: 0.0001,
            open_interest: oi_usd / mark,
            open_interest_usd: oi_usd,
            day_volume_usd: 0.0,
            prev_day_px: None,
            max_leverage: 10,
            updated,
        }
    }

    #[test]
    fn oi_same_minute_overwrites_and_new_minute_appends() {
        let mut h = OiHistory::new(1_000 * M);
        h.record(&ctx("BTC", M + 1, 100.0, 10.0));
        h.record(&ctx("BTC", M + 59_999, 120.0, 11.0));
        h.record(&ctx("BTC", 2 * M, 130.0, 12.0));
        h.record(&ctx("BTC", M, 999.0, 1.0)); // older than last point: ignored
        let pts = h.series("BTC", 0, 10 * M);
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].time, M);
        assert!((pts[0].open_interest_usd - 120.0).abs() < 1e-9);
        assert!((pts[0].mark_px - 11.0).abs() < 1e-9);
        assert_eq!(pts[1].time, 2 * M);
    }

    #[test]
    fn oi_rejects_non_finite_and_series_bounds_are_inclusive() {
        let mut h = OiHistory::new(1_000 * M);
        h.record(&ctx("BTC", 0, f64::NAN, 1.0));
        assert!(h.series("BTC", 0, 10 * M).is_empty());
        for i in 0..5 {
            h.record(&ctx("BTC", i * M, 10.0, 1.0));
        }
        assert_eq!(h.series("BTC", M, 3 * M).len(), 3);
        assert!(h.series("BTC", 3 * M, M).is_empty());
        assert!(h.series("ETH", 0, 10 * M).is_empty());
    }

    #[test]
    fn oi_prune_by_retention() {
        let mut h = OiHistory::new(2 * M);
        for i in 0..6 {
            h.record(&ctx("BTC", i * M, 10.0, 1.0));
        }
        h.record(&ctx("ETH", 0, 10.0, 1.0));
        h.prune(5 * M);
        let times: Vec<Millis> = h.series("BTC", 0, 10 * M).iter().map(|p| p.time).collect();
        assert_eq!(times, [3 * M, 4 * M, 5 * M]);
        assert!(h.series("ETH", 0, 10 * M).is_empty());
    }

    #[test]
    fn oi_changes_use_newest_point_at_or_before_window_start() {
        let mut h = OiHistory::new(1_000 * M);
        // BTC: OI 100 -> 150 -> 300, price 10 -> 11 -> 12 at minutes 0, 3, 5.
        h.record(&ctx("BTC", 0, 100.0, 10.0));
        h.record(&ctx("BTC", 3 * M, 150.0, 11.0));
        h.record(&ctx("BTC", 5 * M, 300.0, 12.0));
        // ETH: shrinks, bigger absolute move than SOL.
        h.record(&ctx("ETH", 0, 1_000.0, 2.0));
        h.record(&ctx("ETH", 5 * M, 400.0, 1.0));
        // SOL: from zero, only exists after the window start -> excluded.
        h.record(&ctx("SOL", 4 * M, 50.0, 1.0));
        // XRP: zero base.
        let mut zero = ctx("XRP", 0, 0.0, 1.0);
        zero.mark_px = 0.0;
        h.record(&zero);
        h.record(&ctx("XRP", 5 * M, 10.0, 1.0));
        let now = 5 * M;
        let got = h.changes(Window::M5, now);
        let coins: Vec<String> = got.iter().map(|c| c.coin.to_string()).collect();
        assert_eq!(coins, ["ETH", "BTC", "XRP"]);
        let eth = &got[0];
        assert!((eth.change_usd + 600.0).abs() < 1e-9);
        assert!((eth.change_pct + 60.0).abs() < 1e-9);
        assert!((eth.price_change_pct + 50.0).abs() < 1e-9);
        let btc = &got[1];
        assert_eq!((btc.from_usd, btc.to_usd), (100.0, 300.0));
        assert!((btc.change_pct - 200.0).abs() < 1e-9);
        assert!((btc.price_change_pct - 20.0).abs() < 1e-9);
        let xrp = &got[2];
        assert_eq!((xrp.change_pct, xrp.price_change_pct), (0.0, 0.0));
        // Window start at minute 3 picks the point at 3m as the base.
        let btc3 = h
            .changes(Window::M5, 8 * M)
            .into_iter()
            .find(|c| &*c.coin == "BTC")
            .unwrap();
        assert!((btc3.from_usd - 150.0).abs() < 1e-9);
        assert!(h.changes(Window::D7, now).is_empty());
    }
}
