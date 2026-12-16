//! Whale discovery and tracked-wallet positions.

use std::collections::HashMap;

use serde::Serialize;

use crate::{AccountSnapshot, Address, Millis, Position, Side};

/// What we know about a discovered whale wallet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WhaleInfo {
    pub address: Address,
    pub first_seen: Millis,
    pub last_seen: Millis,
    /// Sum of notional of whale-sized trades observed for this wallet.
    pub volume_usd: f64,
    pub trades: u64,
    /// Configured watchlist entries are never evicted.
    pub pinned: bool,
    pub last_polled: Option<Millis>,
}

/// Bounded set of whale wallets. When full, inserting evicts the unpinned
/// wallet with the lowest `volume_usd` (ties: oldest `last_seen`).
#[derive(Debug)]
pub struct WhaleRegistry {
    max: usize,
    wallets: HashMap<Address, WhaleInfo>,
}

impl WhaleRegistry {
    #[must_use]
    pub fn new(_max: usize) -> Self {
        todo!()
    }
    /// Record a whale-sized trade by `addr`.
    pub fn observe(&mut self, _addr: Address, _notional: f64, _time: Millis) {
        todo!()
    }
    /// Add a pinned watchlist wallet.
    pub fn pin(&mut self, _addr: Address, _now: Millis) {
        todo!()
    }
    /// Up to `n` wallets due for a position refresh: never polled first, then
    /// those whose `last_polled <= now - min_interval_ms`, ordered by
    /// pinned first, then `volume_usd` descending.
    #[must_use]
    pub fn due_for_poll(&self, _n: usize, _now: Millis, _min_interval_ms: Millis) -> Vec<Address> {
        todo!()
    }
    pub fn mark_polled(&mut self, _addr: Address, _now: Millis) {
        todo!()
    }
    /// All wallets sorted by `volume_usd` descending.
    #[must_use]
    pub fn list(&self) -> Vec<WhaleInfo> {
        todo!()
    }
    #[must_use]
    pub fn contains(&self, addr: &Address) -> bool {
        self.wallets.contains_key(addr)
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.wallets.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.wallets.is_empty()
    }
}

/// Latest account snapshot per tracked wallet.
#[derive(Debug, Default)]
pub struct PositionBook {
    accounts: HashMap<Address, AccountSnapshot>,
}

impl PositionBook {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Replace the wallet's snapshot. A snapshot with no positions removes the wallet.
    pub fn upsert(&mut self, _snapshot: AccountSnapshot) {
        todo!()
    }
    #[must_use]
    pub fn account(&self, addr: &Address) -> Option<&AccountSnapshot> {
        self.accounts.get(addr)
    }
    /// Largest `n` positions by notional for `side`, optionally one coin
    /// (case-sensitive exact match).
    #[must_use]
    pub fn top(&self, _coin: Option<&str>, _side: Side, _n: usize) -> Vec<Position> {
        todo!()
    }
    /// Positions whose `distance_to_liq_pct() <= max_pct`, closest first, at most `n`.
    #[must_use]
    pub fn near_liquidation(&self, _max_pct: f64, _n: usize) -> Vec<Position> {
        todo!()
    }
    /// Distinct coins with at least one tracked position, sorted.
    #[must_use]
    pub fn coins(&self) -> Vec<crate::Coin> {
        todo!()
    }
    /// Drop snapshots with `updated < now - max_age_ms`.
    pub fn prune(&mut self, _now: Millis, _max_age_ms: Millis) {
        todo!()
    }
    #[must_use]
    pub fn len(&self) -> usize {
        self.accounts.len()
    }
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }
}
