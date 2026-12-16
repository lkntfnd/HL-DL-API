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
    pub fn new(_retention_ms: Millis, _max_len: usize) -> Self {
        todo!()
    }
    pub fn push(&mut self, _item: T) {
        todo!()
    }
    /// Drop items with `ts < now - retention_ms`.
    pub fn prune(&mut self, _now: Millis) {
        todo!()
    }
    /// Items with `ts >= cutoff`, oldest first. O(log n) to locate.
    pub fn since(&self, _cutoff: Millis) -> impl DoubleEndedIterator<Item = &T> + '_ {
        std::iter::empty()
    }
    /// Up to `n` newest items, newest first.
    pub fn newest(&self, _n: usize) -> impl Iterator<Item = &T> + '_ {
        std::iter::empty()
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
}
