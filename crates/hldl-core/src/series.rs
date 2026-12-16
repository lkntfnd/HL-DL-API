//! Time-ordered ring buffer bounded by age and length.

use std::collections::VecDeque;

use crate::Millis;

pub trait Timestamped {
    fn ts(&self) -> Millis;
}

impl Timestamped for crate::Trade {
    fn ts(&self) -> Millis {
        self.time
    }
}
impl Timestamped for crate::Liquidation {
    fn ts(&self) -> Millis {
        self.time
    }
}
impl Timestamped for crate::PolyTrade {
    fn ts(&self) -> Millis {
        self.time
    }
}

/// Items kept sorted by timestamp, oldest first.
///
/// `push` accepts slightly out-of-order items and inserts them in place
/// (search from the tail). When `max_len` is exceeded the oldest item is
/// dropped. Items older than `retention_ms` are removed by `prune`.
#[derive(Debug)]
pub struct RingWindow<T> {
    retention_ms: Millis,
    max_len: usize,
    items: VecDeque<T>,
}

impl<T: Timestamped> RingWindow<T> {
    #[must_use]
    pub fn new(retention_ms: Millis, max_len: usize) -> Self {
        Self {
            retention_ms,
            max_len,
            items: VecDeque::new(),
        }
    }
    pub fn push(&mut self, item: T) {
        if self.max_len == 0 {
            return;
        }
        let ts = item.ts();
        match self.items.back() {
            Some(last) if last.ts() > ts => {
                let idx = self.items.partition_point(|x| x.ts() <= ts);
                self.items.insert(idx, item);
            }
            _ => self.items.push_back(item),
        }
        if self.items.len() > self.max_len {
            self.items.pop_front();
        }
    }
    /// Drop items with `ts < now - retention_ms`.
    pub fn prune(&mut self, now: Millis) {
        let cutoff = now.saturating_sub(self.retention_ms);
        let idx = self.items.partition_point(|x| x.ts() < cutoff);
        self.items.drain(..idx);
    }
    /// Items with `ts >= cutoff`, oldest first. O(log n) to locate.
    pub fn since(&self, cutoff: Millis) -> impl DoubleEndedIterator<Item = &T> + '_ {
        let idx = self.items.partition_point(|x| x.ts() < cutoff);
        self.items.range(idx..)
    }
    /// Up to `n` newest items, newest first.
    pub fn newest(&self, n: usize) -> impl Iterator<Item = &T> + '_ {
        self.items.iter().rev().take(n)
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    #[must_use]
    pub fn retention_ms(&self) -> Millis {
        self.retention_ms
    }
    #[must_use]
    pub fn max_len(&self) -> usize {
        self.max_len
    }
    /// Every item, oldest first.
    pub fn items(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator + '_ {
        self.items.iter()
    }
    /// Push many items, sorted by timestamp first so each lands with a cheap
    /// append or a short shift. Caps apply as with [`Self::push`]; retention
    /// is not applied (call [`Self::prune`]).
    pub fn extend<I: IntoIterator<Item = T>>(&mut self, items: I) {
        let mut items: Vec<T> = items.into_iter().collect();
        if !items.is_sorted_by_key(Timestamped::ts) {
            items.sort_by_key(Timestamped::ts);
        }
        // Anything older than the newest `max_len` incoming items is evicted anyway.
        let skip = items.len().saturating_sub(self.max_len);
        for item in items.into_iter().skip(skip) {
            self.push(item);
        }
    }
}

impl<T: Timestamped + Clone> RingWindow<T> {
    /// A copy of every item, oldest first.
    #[must_use]
    pub fn to_vec(&self) -> Vec<T> {
        let mut out = Vec::with_capacity(self.items.len());
        out.extend(self.items.iter().cloned());
        out
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Item(Millis, u32);

    impl Timestamped for Item {
        fn ts(&self) -> Millis {
            self.0
        }
    }

    fn times(w: &RingWindow<Item>) -> Vec<Millis> {
        w.since(Millis::MIN).map(|i| i.0).collect()
    }

    #[test]
    fn in_order_push_appends() {
        let mut w = RingWindow::new(1_000, 10);
        for t in [1, 2, 2, 3] {
            w.push(Item(t, 0));
        }
        assert_eq!(times(&w), [1, 2, 2, 3]);
        assert_eq!(w.len(), 4);
        assert!(!w.is_empty());
    }

    #[test]
    fn out_of_order_inserts_in_place_after_equal_items() {
        let mut w = RingWindow::new(1_000, 10);
        for (t, tag) in [(10, 0), (30, 0), (20, 1), (30, 1), (5, 0), (20, 2)] {
            w.push(Item(t, tag));
        }
        assert_eq!(times(&w), [5, 10, 20, 20, 30, 30]);
        let tags: Vec<u32> = w.since(20).map(|i| i.1).collect();
        assert_eq!(tags, [1, 2, 0, 1]);
    }

    #[test]
    fn max_len_drops_oldest() {
        let mut w = RingWindow::new(1_000, 3);
        for t in 1..=5 {
            w.push(Item(t, 0));
        }
        assert_eq!(times(&w), [3, 4, 5]);
        w.push(Item(1, 0));
        assert_eq!(
            times(&w),
            [3, 4, 5],
            "late item older than all is evicted at once"
        );
        w.push(Item(4, 9));
        assert_eq!(times(&w), [4, 4, 5]);
    }

    #[test]
    fn zero_max_len_stores_nothing() {
        let mut w = RingWindow::new(1_000, 0);
        w.push(Item(1, 0));
        assert!(w.is_empty());
        assert_eq!(w.max_len(), 0);
    }

    #[test]
    fn prune_by_retention() {
        let mut w = RingWindow::new(100, 10);
        for t in [10, 50, 100, 150] {
            w.push(Item(t, 0));
        }
        w.prune(150);
        assert_eq!(times(&w), [50, 100, 150], "ts == now - retention is kept");
        w.prune(300);
        assert!(w.is_empty());
        assert_eq!(w.retention_ms(), 100);
        w.prune(Millis::MIN);
    }

    #[test]
    fn since_boundaries() {
        let mut w = RingWindow::new(1_000, 10);
        for t in [10, 20, 30] {
            w.push(Item(t, 0));
        }
        assert_eq!(w.since(20).count(), 2);
        assert_eq!(w.since(21).count(), 1);
        assert_eq!(w.since(31).count(), 0);
        assert_eq!(w.since(0).count(), 3);
        assert_eq!(w.since(10).next_back().map(|i| i.0), Some(30));
    }

    #[test]
    fn extend_sorts_merges_and_caps() {
        let mut w = RingWindow::new(1_000, 4);
        w.push(Item(50, 0));
        w.extend([Item(30, 1), Item(10, 1), Item(60, 1), Item(20, 1)]);
        assert_eq!(times(&w), [20, 30, 50, 60], "oldest dropped by the cap");
        assert_eq!(w.items().len(), 4);
        let mut big = RingWindow::new(1_000, 2);
        big.extend((0..100).map(|t| Item(t, 0)));
        assert_eq!(times(&big), [98, 99]);
        let mut none = RingWindow::new(1_000, 0);
        none.extend([Item(1, 0)]);
        assert!(none.is_empty());
    }

    #[test]
    fn newest_is_newest_first_and_bounded() {
        let mut w = RingWindow::new(1_000, 10);
        for t in [1, 2, 3, 4] {
            w.push(Item(t, 0));
        }
        let got: Vec<Millis> = w.newest(3).map(|i| i.0).collect();
        assert_eq!(got, [4, 3, 2]);
        assert_eq!(w.newest(0).count(), 0);
        assert_eq!(w.newest(99).count(), 4);
    }
}
