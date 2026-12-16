//! Price buckets (volume profile): buy and sell USD by price cell and 5-minute slice, under a fixed memory budget.

use std::{
    collections::{HashMap, VecDeque},
    mem::size_of,
    sync::Arc,
};

use serde::Serialize;

use crate::{Coin, Millis, Trade, TradeSide};

pub const SLICE_MS: Millis = 5 * 60_000;
/// `ln(1.0001)`: the finest cell is one basis point wide.
const LN_STEP: f64 = 9.999_500_033_329_732e-5;
/// Keys stay below 2^19 for prices up to 1e12, so this shift folds every price into one or two cells.
const MAX_SHIFT: u8 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PriceBucketLimits {
    pub retention_ms: Millis,
    pub max_coins: usize,
    /// A slice that would grow past this doubles its cell width instead.
    pub max_cells_per_slice: usize,
    pub max_cells: usize,
}

impl Default for PriceBucketLimits {
    fn default() -> Self {
        Self {
            retention_ms: 24 * 60 * 60_000,
            max_coins: 1_024,
            max_cells_per_slice: 64,
            max_cells: 1_000_000,
        }
    }
}

impl PriceBucketLimits {
    fn slots(&self) -> usize {
        usize::try_from(self.retention_ms / SLICE_MS).unwrap_or(0) + 1
    }

    /// Heap bytes at full load: every cell used, every coin holding a full slice ring, and the coin map.
    #[must_use]
    pub fn budget_bytes(&self) -> usize {
        let map =
            2 * self.max_coins.next_power_of_two() * (size_of::<(Coin, VecDeque<Slice>)>() + 1);
        self.max_cells * size_of::<Cell>()
            + self.max_coins * self.slots() * size_of::<Slice>()
            + map
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    key: i32,
    buy: f64,
    sell: f64,
}

#[derive(Debug)]
struct Slice {
    start: Millis,
    /// Milliseconds after `start` of the earliest trade recorded; fits the header's padding.
    first: u32,
    shift: u8,
    /// Sorted by key; capacity is kept equal to length.
    cells: Vec<Cell>,
}

impl Slice {
    /// Price range `[low, high)` of a cell.
    fn range(&self, c: &Cell) -> (f64, f64) {
        let edge = |k: i64| {
            #[allow(clippy::cast_precision_loss)]
            let x = k as f64;
            (x * LN_STEP).exp()
        };
        let lo = i64::from(c.key) << self.shift;
        (edge(lo), edge(lo + (1_i64 << self.shift)))
    }

    /// Merges neighbouring cells pairwise; returns how many cells were freed.
    fn coarsen(&mut self) -> usize {
        let before = self.cells.len();
        self.shift += 1;
        let mut out: Vec<Cell> = Vec::with_capacity(before);
        for c in &self.cells {
            let key = c.key >> 1;
            match out.last_mut() {
                Some(last) if last.key == key => {
                    last.buy += c.buy;
                    last.sell += c.sell;
                }
                _ => out.push(Cell { key, ..*c }),
            }
        }
        out.shrink_to_fit();
        self.cells = out;
        before - self.cells.len()
    }

    /// `free` is the global cell budget left; inserts take from it and coarsening returns to it.
    fn add(&mut self, key0: i32, side: TradeSide, usd: f64, per_slice: usize, free: &mut usize) {
        loop {
            let key = key0 >> self.shift;
            let at = self.cells.binary_search_by_key(&key, |c| c.key);
            let idx = match at {
                Ok(i) => i,
                Err(i) if self.cells.len() < per_slice && *free > 0 => {
                    self.cells.reserve_exact(1);
                    self.cells.insert(
                        i,
                        Cell {
                            key,
                            buy: 0.0,
                            sell: 0.0,
                        },
                    );
                    *free -= 1;
                    i
                }
                Err(i) if self.shift >= MAX_SHIFT || self.cells.len() < 2 => {
                    i.min(self.cells.len().saturating_sub(1))
                }
                Err(_) => {
                    *free += self.coarsen();
                    continue;
                }
            };
            let Some(cell) = self.cells.get_mut(idx) else {
                return;
            };
            match side {
                TradeSide::Buy => cell.buy += usd,
                TradeSide::Sell => cell.sell += usd,
            }
            return;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ProfileRow {
    /// Low edge of the bucket.
    pub price: f64,
    pub buy_usd: f64,
    pub sell_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Profile {
    pub bucket_size: f64,
    /// Price ascending; empty when the window holds no trades.
    pub rows: Vec<ProfileRow>,
    /// Time of the oldest trade the window holds, at least the window start; `None` when empty.
    pub covered_from: Option<Millis>,
}

#[derive(Debug)]
pub struct PriceBuckets {
    limits: PriceBucketLimits,
    by_coin: HashMap<Coin, VecDeque<Slice>>,
    cells: usize,
    dropped: u64,
}

impl PriceBuckets {
    #[must_use]
    pub fn new(limits: PriceBucketLimits) -> Self {
        Self {
            limits,
            by_coin: HashMap::new(),
            cells: 0,
            dropped: 0,
        }
    }

    pub fn record(&mut self, t: &Trade) {
        if !(t.px.is_finite() && t.px > 0.0 && t.notional.is_finite() && t.notional > 0.0) {
            return;
        }
        let key0 = (t.px.ln() / LN_STEP).floor();
        if !key0.is_finite() || key0.abs() > f64::from(1_i32 << 30) {
            return;
        }
        #[allow(clippy::cast_possible_truncation)]
        let key0 = key0 as i32;
        let start = t.time - t.time.rem_euclid(SLICE_MS);
        let offset = u32::try_from(t.time - start).unwrap_or(0);
        let limits = self.limits;
        if !self.by_coin.contains_key(&t.coin) && self.by_coin.len() >= limits.max_coins {
            self.dropped += 1;
            return;
        }
        let slices = self
            .by_coin
            .entry(Arc::clone(&t.coin))
            .or_insert_with(|| VecDeque::with_capacity(limits.slots()));
        if slices
            .back()
            .is_some_and(|b| start < b.start - limits.retention_ms)
        {
            self.dropped += 1;
            return;
        }
        let mut free = limits.max_cells - self.cells;
        let idx = match slices.back() {
            Some(b) if b.start < start => slices.len(),
            _ => slices.partition_point(|s| s.start < start),
        };
        let idx = if slices.get(idx).is_some_and(|s| s.start == start) {
            idx
        } else {
            let mut idx = idx;
            // At the cell budget a new slice takes the place of this coin's oldest.
            let full = slices.len() >= limits.slots() || free == 0;
            if full && idx > 0 {
                if let Some(old) = slices.pop_front() {
                    free += old.cells.len();
                    idx -= 1;
                }
            }
            if free == 0 || slices.len() >= limits.slots() {
                self.dropped += 1;
                self.cells = limits.max_cells - free;
                if slices.is_empty() {
                    self.by_coin.remove(&t.coin);
                }
                return;
            }
            slices.insert(
                idx,
                Slice {
                    start,
                    first: offset,
                    shift: 0,
                    cells: Vec::new(),
                },
            );
            idx
        };
        if let Some(slice) = slices.get_mut(idx) {
            slice.first = slice.first.min(offset);
            slice.add(
                key0,
                t.side,
                t.notional,
                limits.max_cells_per_slice.max(1),
                &mut free,
            );
        }
        self.cells = limits.max_cells - free;
    }

    pub fn prune(&mut self, now: Millis) {
        let cutoff = now.saturating_sub(self.limits.retention_ms);
        let mut freed = 0;
        self.by_coin.retain(|_, slices| {
            while slices.front().is_some_and(|s| s.start + SLICE_MS <= cutoff) {
                if let Some(s) = slices.pop_front() {
                    freed += s.cells.len();
                }
            }
            !slices.is_empty()
        });
        self.cells -= freed;
    }

    /// Re-buckets the slices that overlap `[now - window_ms, now]` into `buckets` equal price ranges; a cell spread over several buckets is split by overlap.
    #[must_use]
    pub fn profile(&self, coin: &str, window_ms: Millis, now: Millis, buckets: usize) -> Profile {
        let empty = Profile {
            bucket_size: 0.0,
            rows: Vec::new(),
            covered_from: None,
        };
        let Some(slices) = self.by_coin.get(coin) else {
            return empty;
        };
        if buckets == 0 {
            return empty;
        }
        let from = now - window_ms;
        let in_window = || {
            slices
                .iter()
                .filter(move |s| s.start + SLICE_MS > from && s.start <= now && !s.cells.is_empty())
        };
        let covered_from = in_window()
            .map(|s| s.start + Millis::from(s.first))
            .min()
            .map(|t| t.max(from));
        let cells: Vec<(f64, f64, f64, f64)> = in_window()
            .flat_map(|s| {
                s.cells.iter().map(move |c| {
                    let (lo, hi) = s.range(c);
                    (lo, hi, c.buy, c.sell)
                })
            })
            .collect();
        let lo = cells.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
        let hi = cells.iter().map(|c| c.1).fold(f64::NEG_INFINITY, f64::max);
        if !(lo.is_finite() && hi.is_finite() && hi > lo) {
            return empty;
        }
        #[allow(clippy::cast_precision_loss)]
        let size = (hi - lo) / buckets as f64;
        #[allow(clippy::cast_precision_loss)]
        let edge = |i: usize| lo + size * i as f64;
        let mut rows: Vec<ProfileRow> = (0..buckets)
            .map(|i| ProfileRow {
                price: edge(i),
                buy_usd: 0.0,
                sell_usd: 0.0,
            })
            .collect();
        for (a, b, buy, sell) in cells {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let first = (((a - lo) / size).floor().max(0.0) as usize).min(buckets - 1);
            for (i, row) in rows.iter_mut().enumerate().skip(first) {
                let (blo, bhi) = (edge(i), edge(i + 1));
                if blo >= b {
                    break;
                }
                let overlap = b.min(bhi) - a.max(blo);
                if overlap > 0.0 {
                    let frac = overlap / (b - a);
                    row.buy_usd += buy * frac;
                    row.sell_usd += sell * frac;
                }
            }
        }
        Profile {
            bucket_size: size,
            rows,
            covered_from,
        }
    }

    #[must_use]
    pub fn cells(&self) -> usize {
        self.cells
    }

    /// Trades left out because a coin, slice or cell cap was reached.
    #[must_use]
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Heap bytes held, by capacity.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        let map = self.by_coin.capacity() * (size_of::<(Coin, VecDeque<Slice>)>() + 1);
        let slices: usize = self
            .by_coin
            .values()
            .map(|d| {
                d.capacity() * size_of::<Slice>()
                    + d.iter()
                        .map(|s| s.cells.capacity() * size_of::<Cell>())
                        .sum::<usize>()
            })
            .sum();
        map + slices
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::float_cmp)]
mod tests {
    use super::*;

    fn trade(coin: &Coin, px: f64, usd: f64, side: TradeSide, time: Millis) -> Trade {
        Trade {
            coin: Arc::clone(coin),
            side,
            px,
            sz: usd / px,
            notional: usd,
            time,
            tid: 0,
            hash: None,
            buyer: None,
            seller: None,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-6 * b.abs().max(1.0)
    }

    const NOW: Millis = 1_000 * SLICE_MS;

    #[test]
    fn rebuckets_into_requested_rows_price_ascending() {
        let btc: Coin = Arc::from("BTC");
        let mut b = PriceBuckets::new(PriceBucketLimits::default());
        b.record(&trade(&btc, 100.0, 1_000.0, TradeSide::Buy, NOW - 1));
        b.record(&trade(&btc, 100.0, 500.0, TradeSide::Sell, NOW - 2));
        b.record(&trade(&btc, 110.0, 2_000.0, TradeSide::Sell, NOW - 3));
        let p = b.profile("BTC", 15 * 60_000, NOW, 10);
        assert_eq!(p.rows.len(), 10);
        // Cells are [e^(46054 s), e^(46055 s)) and [e^(47007 s), e^(47008 s)).
        assert!(
            close(p.rows[0].price, 99.999_955_936),
            "{}",
            p.rows[0].price
        );
        assert!(close(p.bucket_size, 1.000_935_154), "{}", p.bucket_size);
        assert!(close(p.rows[0].buy_usd, 1_000.0) && close(p.rows[0].sell_usd, 500.0));
        assert!(close(p.rows[9].sell_usd, 2_000.0) && p.rows[9].buy_usd == 0.0);
        for r in &p.rows[1..9] {
            assert_eq!((r.buy_usd, r.sell_usd), (0.0, 0.0));
        }
        assert!(p.rows.windows(2).all(|w| w[0].price < w[1].price));
    }

    #[test]
    fn a_wide_cell_is_split_by_overlap() {
        let eth: Coin = Arc::from("ETH");
        let mut b = PriceBuckets::new(PriceBucketLimits::default());
        b.record(&trade(&eth, 100.0, 1_000.0, TradeSide::Buy, NOW - 1));
        let p = b.profile("ETH", 60 * 60_000, NOW, 4);
        assert_eq!(p.rows.len(), 4);
        for r in &p.rows {
            assert!(close(r.buy_usd, 250.0), "{r:?}");
        }
    }

    #[test]
    fn window_selects_overlapping_slices() {
        let sol: Coin = Arc::from("SOL");
        let mut b = PriceBuckets::new(PriceBucketLimits::default());
        b.record(&trade(&sol, 100.0, 1.0, TradeSide::Buy, NOW - 1));
        b.record(&trade(&sol, 100.0, 10.0, TradeSide::Buy, NOW - 30 * 60_000));
        b.record(&trade(
            &sol,
            100.0,
            100.0,
            TradeSide::Buy,
            NOW - 3 * 60 * 60_000,
        ));
        let total = |w: Millis| -> f64 {
            b.profile("SOL", w, NOW, 10)
                .rows
                .iter()
                .map(|r| r.buy_usd)
                .sum()
        };
        assert!(close(total(15 * 60_000), 1.0));
        assert!(close(total(60 * 60_000), 11.0));
        assert!(close(total(4 * 60 * 60_000), 111.0));
        assert!(b.profile("XRP", 60_000, NOW, 10).rows.is_empty());
        assert!(
            b.profile("SOL", 60_000, NOW + 2 * SLICE_MS, 10)
                .rows
                .is_empty()
        );
    }

    #[test]
    fn covered_from_is_the_oldest_trade_in_the_window() {
        const MIN: Millis = 60_000;
        let c: Coin = Arc::from("BTC");
        let mut b = PriceBuckets::new(PriceBucketLimits::default());
        let covered =
            |b: &PriceBuckets, w: Millis, now: Millis| b.profile("BTC", w, now, 10).covered_from;
        assert_eq!(covered(&b, 240 * MIN, NOW), None);
        b.record(&trade(&c, 100.0, 1.0, TradeSide::Buy, NOW - MIN));
        b.record(&trade(
            &c,
            101.0,
            1.0,
            TradeSide::Sell,
            NOW - 7 * MIN - 1_234,
        ));
        b.record(&trade(&c, 102.0, 1.0, TradeSide::Buy, NOW - 6 * MIN));
        assert_eq!(covered(&b, 240 * MIN, NOW), Some(NOW - 7 * MIN - 1_234));
        b.record(&trade(&c, 100.0, 1.0, TradeSide::Buy, NOW - 180 * MIN));
        assert_eq!(covered(&b, 240 * MIN, NOW), Some(NOW - 180 * MIN));
        assert_eq!(covered(&b, 60 * MIN, NOW), Some(NOW - 7 * MIN - 1_234));
        assert_eq!(
            covered(&b, 5 * MIN, NOW - 90_000),
            Some(NOW - 390_000),
            "a slice that starts before the window counts from the window start"
        );
        assert_eq!(covered(&b, 60 * MIN, NOW + 300 * MIN), None);
    }

    #[test]
    fn coarsening_keeps_every_dollar() {
        let c: Coin = Arc::from("BTC");
        let limits = PriceBucketLimits {
            max_cells_per_slice: 4,
            ..PriceBucketLimits::default()
        };
        let mut b = PriceBuckets::new(limits);
        for i in 0..100 {
            b.record(&trade(
                &c,
                100.0 + f64::from(i),
                1.0,
                TradeSide::Buy,
                NOW - 1,
            ));
        }
        assert!(b.cells() <= 4);
        let rows = b.profile("BTC", SLICE_MS, NOW, 50).rows;
        let sum: f64 = rows.iter().map(|r| r.buy_usd).sum();
        assert!(close(sum, 100.0), "{sum}");
        assert_eq!(b.dropped(), 0);
    }

    #[test]
    fn caps_hold_and_old_slices_give_way() {
        let limits = PriceBucketLimits {
            retention_ms: 4 * SLICE_MS,
            max_coins: 2,
            max_cells_per_slice: 3,
            max_cells: 10,
        };
        let mut b = PriceBuckets::new(limits);
        let coins: Vec<Coin> = ["A", "B", "C"].into_iter().map(Arc::from).collect();
        for step in 0..50_i32 {
            for coin in &coins {
                let t = NOW + Millis::from(step) * SLICE_MS / 2;
                b.record(&trade(
                    coin,
                    1.0 + f64::from(step % 7),
                    1.0,
                    TradeSide::Sell,
                    t,
                ));
                assert!(b.cells() <= 10);
                let total: usize = b
                    .by_coin
                    .values()
                    .flat_map(|d| d.iter().map(|s| s.cells.len()))
                    .sum();
                assert_eq!(total, b.cells());
                assert!(b.by_coin.len() <= 2);
                assert!(b.by_coin.values().all(|d| d.len() <= limits.slots()));
                assert!(
                    b.by_coin
                        .values()
                        .flat_map(|d| d.iter())
                        .all(|s| s.cells.len() <= 3)
                );
            }
        }
        assert!(b.dropped() >= 50, "coin C never fits");
        let newest = NOW + 49 * SLICE_MS / 2;
        assert!(!b.profile("A", SLICE_MS, newest, 10).rows.is_empty());
        b.prune(newest + 10 * SLICE_MS);
        assert_eq!((b.cells(), b.by_coin.len()), (0, 0));
    }

    #[test]
    fn full_load_stays_within_the_documented_budget() {
        let limits = PriceBucketLimits::default();
        let mut b = PriceBuckets::new(limits);
        let coins: Vec<Coin> = (0..limits.max_coins)
            .map(|i| Arc::from(format!("C{i}")))
            .collect();
        let slots = i64::try_from(limits.slots()).unwrap();
        for s in 0..slots {
            let t = NOW - limits.retention_ms + s * SLICE_MS;
            for coin in &coins {
                for k in 0..8 {
                    let px = 100.0 * (1.0 + 0.0002 * f64::from(k));
                    b.record(&trade(coin, px, 1.0, TradeSide::Buy, t));
                }
            }
        }
        assert_eq!(b.cells(), limits.max_cells);
        assert_eq!(b.by_coin.len(), limits.max_coins);
        let used = b.heap_bytes();
        assert!(
            used <= limits.budget_bytes(),
            "{used} > {}",
            limits.budget_bytes()
        );
        assert_eq!(limits.budget_bytes(), 35_937_792);
    }
}
