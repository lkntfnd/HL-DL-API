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
    pub fn new(max: usize) -> Self {
        Self {
            max,
            wallets: HashMap::new(),
        }
    }
    /// Record a whale-sized trade by `addr`.
    pub fn observe(&mut self, addr: Address, notional: f64, time: Millis) {
        let notional = if notional.is_finite() { notional } else { 0.0 };
        if let Some(w) = self.wallets.get_mut(&addr) {
            w.volume_usd += notional;
            w.trades = w.trades.saturating_add(1);
            w.last_seen = w.last_seen.max(time);
            return;
        }
        if self.wallets.len() >= self.max {
            let Some(victim) = self.eviction_victim() else {
                return;
            };
            self.wallets.remove(&victim);
        }
        self.wallets.insert(
            addr,
            WhaleInfo {
                address: addr,
                first_seen: time,
                last_seen: time,
                volume_usd: notional,
                trades: 1,
                pinned: false,
                last_polled: None,
            },
        );
    }
    /// Add a pinned watchlist wallet.
    pub fn pin(&mut self, addr: Address, now: Millis) {
        self.wallets
            .entry(addr)
            .and_modify(|w| w.pinned = true)
            .or_insert(WhaleInfo {
                address: addr,
                first_seen: now,
                last_seen: now,
                volume_usd: 0.0,
                trades: 0,
                pinned: true,
                last_polled: None,
            });
    }

    fn eviction_victim(&self) -> Option<Address> {
        self.wallets
            .values()
            .filter(|w| !w.pinned)
            .min_by(|a, b| {
                a.volume_usd
                    .total_cmp(&b.volume_usd)
                    .then_with(|| a.last_seen.cmp(&b.last_seen))
                    .then_with(|| a.address.cmp(&b.address))
            })
            .map(|w| w.address)
    }
    /// Up to `n` wallets due for a position refresh: never polled first, then
    /// those whose `last_polled <= now - min_interval_ms`, ordered by
    /// pinned first, then `volume_usd` descending.
    #[must_use]
    pub fn due_for_poll(&self, n: usize, now: Millis, min_interval_ms: Millis) -> Vec<Address> {
        let cutoff = now.saturating_sub(min_interval_ms);
        let mut due: Vec<&WhaleInfo> = self
            .wallets
            .values()
            .filter(|w| w.last_polled.is_none_or(|p| p <= cutoff))
            .collect();
        // `None` sorts before `Some`, so never-polled wallets come first, then the stalest.
        due.sort_by(|a, b| {
            a.last_polled
                .cmp(&b.last_polled)
                .then_with(|| b.pinned.cmp(&a.pinned))
                .then_with(|| b.volume_usd.total_cmp(&a.volume_usd))
                .then_with(|| a.address.cmp(&b.address))
        });
        due.into_iter().take(n).map(|w| w.address).collect()
    }
    pub fn mark_polled(&mut self, addr: Address, now: Millis) {
        if let Some(w) = self.wallets.get_mut(&addr) {
            w.last_polled = Some(now);
        }
    }
    /// All wallets sorted by `volume_usd` descending.
    #[must_use]
    pub fn list(&self) -> Vec<WhaleInfo> {
        let mut all: Vec<WhaleInfo> = self.wallets.values().cloned().collect();
        all.sort_by(|a, b| {
            b.volume_usd
                .total_cmp(&a.volume_usd)
                .then_with(|| a.address.cmp(&b.address))
        });
        all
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
    pub fn upsert(&mut self, snapshot: AccountSnapshot) {
        if snapshot.positions.is_empty() {
            self.accounts.remove(&snapshot.address);
        } else {
            self.accounts.insert(snapshot.address, snapshot);
        }
    }
    #[must_use]
    pub fn account(&self, addr: &Address) -> Option<&AccountSnapshot> {
        self.accounts.get(addr)
    }
    /// Largest `n` positions by notional for `side`, optionally one coin
    /// (case-sensitive exact match).
    #[must_use]
    pub fn top(&self, coin: Option<&str>, side: Side, n: usize) -> Vec<Position> {
        let mut found: Vec<&Position> = self
            .all_positions()
            .filter(|p| p.side == side && coin.is_none_or(|c| &*p.coin == c))
            .collect();
        found.sort_by(|a, b| {
            b.notional
                .total_cmp(&a.notional)
                .then_with(|| a.address.cmp(&b.address))
                .then_with(|| a.coin.cmp(&b.coin))
        });
        found.into_iter().take(n).cloned().collect()
    }
    /// Positions whose `distance_to_liq_pct() <= max_pct`, closest first, at most `n`.
    #[must_use]
    pub fn near_liquidation(&self, max_pct: f64, n: usize) -> Vec<Position> {
        let mut found: Vec<(f64, &Position)> = self
            .all_positions()
            .filter_map(|p| p.distance_to_liq_pct().map(|d| (d, p)))
            .filter(|(d, _)| *d <= max_pct)
            .collect();
        found.sort_by(|(da, a), (db, b)| {
            da.total_cmp(db)
                .then_with(|| a.address.cmp(&b.address))
                .then_with(|| a.coin.cmp(&b.coin))
        });
        found.into_iter().take(n).map(|(_, p)| p.clone()).collect()
    }
    /// Distinct coins with at least one tracked position, sorted.
    #[must_use]
    pub fn coins(&self) -> Vec<crate::Coin> {
        let mut coins: Vec<crate::Coin> = self.all_positions().map(|p| p.coin.clone()).collect();
        coins.sort();
        coins.dedup();
        coins
    }
    /// Drop snapshots with `updated < now - max_age_ms`.
    pub fn prune(&mut self, now: Millis, max_age_ms: Millis) {
        let cutoff = now.saturating_sub(max_age_ms);
        self.accounts.retain(|_, a| a.updated >= cutoff);
    }

    fn all_positions(&self) -> impl Iterator<Item = &Position> + '_ {
        self.accounts.values().flat_map(|a| a.positions.iter())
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::Coin;

    fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    fn registry_with(max: usize, rows: &[(u8, f64, Millis)]) -> WhaleRegistry {
        let mut r = WhaleRegistry::new(max);
        for &(a, vol, t) in rows {
            r.observe(addr(a), vol, t);
        }
        r
    }

    #[test]
    fn observe_creates_then_accumulates() {
        let mut r = WhaleRegistry::new(10);
        r.observe(addr(1), 100.0, 50);
        r.observe(addr(1), 25.0, 40);
        r.observe(addr(1), 5.0, 70);
        let w = r.list().remove(0);
        assert_eq!((w.first_seen, w.last_seen, w.trades), (50, 70, 3));
        assert!((w.volume_usd - 130.0).abs() < 1e-9);
        assert!(!w.pinned && w.last_polled.is_none());
        assert!(r.contains(&addr(1)));
        assert_eq!(r.len(), 1);
        assert!(!r.is_empty());
    }

    #[test]
    fn full_registry_evicts_lowest_volume_then_oldest() {
        let mut r = registry_with(3, &[(1, 50.0, 1), (2, 10.0, 5), (3, 10.0, 2)]);
        r.observe(addr(4), 1.0, 9);
        assert!(
            !r.contains(&addr(3)),
            "tie on volume evicts the older last_seen"
        );
        assert!(r.contains(&addr(2)) && r.contains(&addr(1)) && r.contains(&addr(4)));
        r.observe(addr(5), 1.0, 10);
        assert!(!r.contains(&addr(4)), "lowest volume goes next");
        assert_eq!(r.len(), 3);
    }

    #[test]
    fn pinned_is_never_evicted_and_may_exceed_max() {
        let mut r = WhaleRegistry::new(2);
        r.pin(addr(1), 0);
        r.pin(addr(2), 0);
        r.pin(addr(3), 0);
        assert_eq!(r.len(), 3);
        r.observe(addr(9), 1_000.0, 5);
        assert!(
            !r.contains(&addr(9)),
            "all pinned: new unpinned wallet is not inserted"
        );
        assert_eq!(r.len(), 3);

        let mut r = registry_with(2, &[(1, 5.0, 1), (2, 6.0, 1)]);
        r.pin(addr(1), 9);
        r.observe(addr(3), 1.0, 2);
        assert!(r.contains(&addr(1)), "pinned low-volume wallet survives");
        assert!(!r.contains(&addr(2)));
        let w = r.list().into_iter().find(|w| w.address == addr(1)).unwrap();
        assert!(w.pinned);
        assert!(
            (w.volume_usd - 5.0).abs() < 1e-9,
            "pin keeps existing stats"
        );
    }

    #[test]
    fn zero_capacity_registry_stores_no_unpinned() {
        let mut r = WhaleRegistry::new(0);
        r.observe(addr(1), 1.0, 1);
        assert!(r.is_empty());
        r.pin(addr(1), 1);
        assert_eq!(r.len(), 1);
    }

    #[test]
    fn list_is_sorted_by_volume_desc() {
        let r = registry_with(10, &[(1, 5.0, 1), (2, 50.0, 1), (3, 20.0, 1)]);
        let order: Vec<Address> = r.list().iter().map(|w| w.address).collect();
        assert_eq!(order, [addr(2), addr(3), addr(1)]);
    }

    #[test]
    fn due_for_poll_orders_and_filters() {
        let mut r = registry_with(
            10,
            &[
                (1, 10.0, 0),
                (2, 500.0, 0),
                (3, 300.0, 0),
                (4, 1.0, 0),
                (5, 900.0, 0),
            ],
        );
        r.pin(addr(4), 0);
        r.mark_polled(addr(5), 100);
        r.mark_polled(addr(2), 900);
        r.mark_polled(addr(3), 1_000);
        // cutoff = 1_000 - 200: wallets 2 (900) and 3 (1_000) were polled too recently.
        let due = r.due_for_poll(10, 1_000, 200);
        assert_eq!(due, [addr(4), addr(1), addr(5)]);
    }

    #[test]
    fn due_for_poll_never_polled_first_then_stalest() {
        let mut r = registry_with(
            10,
            &[(1, 10.0, 0), (2, 500.0, 0), (3, 300.0, 0), (4, 1.0, 0)],
        );
        r.pin(addr(4), 0);
        r.mark_polled(addr(2), 100);
        r.mark_polled(addr(3), 50);
        let due = r.due_for_poll(10, 10_000, 1_000);
        assert_eq!(due, [addr(4), addr(1), addr(3), addr(2)]);
        assert_eq!(r.due_for_poll(2, 10_000, 1_000), [addr(4), addr(1)]);
        assert!(r.due_for_poll(0, 10_000, 1_000).is_empty());
    }

    #[test]
    fn due_for_poll_interval_boundary() {
        let mut r = registry_with(10, &[(1, 1.0, 0), (2, 1.0, 0)]);
        r.mark_polled(addr(1), 800);
        r.mark_polled(addr(2), 801);
        assert_eq!(r.due_for_poll(10, 1_000, 200), [addr(1)]);
        r.mark_polled(addr(7), 5);
        assert_eq!(r.len(), 2, "mark_polled ignores unknown wallets");
    }

    fn pos(owner: u8, coin: &str, side: Side, notional: f64, mark: f64, liq: f64) -> Position {
        Position {
            address: addr(owner),
            coin: Coin::from(coin),
            side,
            size: 1.0,
            entry_px: mark,
            mark_px: Some(mark),
            notional,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: Some(liq),
            updated: 0,
        }
    }

    fn snap(owner: u8, updated: Millis, positions: Vec<Position>) -> AccountSnapshot {
        AccountSnapshot {
            address: addr(owner),
            account_value: 0.0,
            total_notional: 0.0,
            positions,
            updated,
        }
    }

    fn book() -> PositionBook {
        let mut b = PositionBook::new();
        b.upsert(snap(
            1,
            100,
            vec![
                pos(1, "BTC", Side::Long, 1_000.0, 100.0, 90.0),
                pos(1, "ETH", Side::Short, 300.0, 100.0, 105.0),
            ],
        ));
        b.upsert(snap(
            2,
            200,
            vec![
                pos(2, "BTC", Side::Long, 5_000.0, 100.0, 50.0),
                pos(2, "BTC", Side::Short, 700.0, 100.0, 101.0),
            ],
        ));
        b
    }

    #[test]
    fn top_filters_by_side_and_coin_and_sorts_by_notional() {
        let b = book();
        let longs: Vec<f64> = b
            .top(None, Side::Long, 10)
            .iter()
            .map(|p| p.notional)
            .collect();
        assert_eq!(longs, [5_000.0, 1_000.0]);
        assert_eq!(b.top(None, Side::Long, 1).len(), 1);
        let shorts = b.top(Some("BTC"), Side::Short, 10);
        assert_eq!(shorts.len(), 1);
        assert_eq!(shorts[0].address, addr(2));
        assert!(
            b.top(Some("btc"), Side::Long, 10).is_empty(),
            "coin match is case-sensitive"
        );
        assert!(b.top(None, Side::Long, 0).is_empty());
    }

    #[test]
    fn near_liquidation_closest_first() {
        let b = book();
        let near = b.near_liquidation(10.0, 10);
        let dists: Vec<f64> = near
            .iter()
            .filter_map(Position::distance_to_liq_pct)
            .collect();
        assert_eq!(dists.len(), 3);
        assert!(dists.windows(2).all(|d| d[0] <= d[1]));
        assert!((dists[0] - 1.0).abs() < 1e-9);
        assert_eq!(b.near_liquidation(10.0, 2).len(), 2);
        assert_eq!(
            b.near_liquidation(1.0, 10).len(),
            1,
            "boundary is inclusive"
        );
        assert!(b.near_liquidation(f64::NAN, 10).is_empty());
    }

    #[test]
    fn near_liquidation_skips_positions_without_prices() {
        let mut b = PositionBook::new();
        let mut p = pos(1, "BTC", Side::Long, 1.0, 100.0, 99.0);
        p.mark_px = None;
        b.upsert(snap(1, 0, vec![p]));
        assert!(b.near_liquidation(100.0, 10).is_empty());
    }

    #[test]
    fn upsert_replaces_and_empty_removes() {
        let mut b = book();
        assert_eq!(b.len(), 2);
        b.upsert(snap(
            1,
            300,
            vec![pos(1, "SOL", Side::Long, 1.0, 10.0, 9.0)],
        ));
        let acct = b.account(&addr(1)).unwrap();
        assert_eq!(acct.positions.len(), 1);
        assert_eq!(&*acct.positions[0].coin, "SOL");
        b.upsert(snap(1, 400, vec![]));
        assert!(b.account(&addr(1)).is_none());
        b.upsert(snap(9, 400, vec![]));
        assert_eq!(b.len(), 1);
        assert!(!b.is_empty());
    }

    #[test]
    fn coins_are_distinct_and_sorted() {
        let b = book();
        let coins: Vec<String> = b.coins().iter().map(|c| c.to_string()).collect();
        assert_eq!(coins, ["BTC", "ETH"]);
    }

    #[test]
    fn prune_drops_stale_snapshots() {
        let mut b = book();
        b.prune(250, 100);
        assert!(b.account(&addr(1)).is_none());
        assert!(b.account(&addr(2)).is_some());
        b.prune(301, 100);
        assert!(b.is_empty());
    }
}
