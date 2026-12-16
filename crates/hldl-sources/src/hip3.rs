//! HIP-3 positions of tracked wallets.
//!
//! A `clearinghouseState` request covers one perp dex (`dex` field, empty =
//! main dex); HIP-3 positions live in each builder dex's own clearinghouse
//! and carry `dex:TICKER` coin names (checked live, e.g. `xyz:XYZ100` from
//! `{"type":"clearinghouseState","user":..,"dex":"xyz"}`). An unknown dex
//! name makes upstream answer HTTP 500, so only dexes of the current
//! universe are queried.
//!
//! [`Hip3Wallets`] remembers, from the public trade tape, which wallets
//! traded which HIP-3 dexes. The whale poller asks it for the dexes of each
//! wallet it polls and merges those clearinghouse states into one
//! [`AccountSnapshot`] ([`merge_snapshots`]), so the core position diff sees
//! every position of the wallet in one snapshot.

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use hldl_core::{AccountSnapshot, Address};

/// Wallets remembered at most (least recently used are forgotten first).
pub(crate) const MAX_WALLETS: usize = 10_000;
/// HIP-3 dexes remembered per wallet at most (bounds the extra weight per
/// snapshot to `2 x MAX_DEXES_PER_WALLET`).
pub(crate) const MAX_DEXES_PER_WALLET: usize = 8;
/// Longest accepted dex name.
const MAX_DEX_LEN: usize = 16;

/// The dex of a HIP-3 coin (`dex:TICKER`), if the name is well formed.
pub(crate) fn dex_of(coin: &str) -> Option<&str> {
    let (dex, ticker) = coin.split_once(':')?;
    let ok = !dex.is_empty()
        && dex.len() <= MAX_DEX_LEN
        && dex
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && !ticker.is_empty();
    ok.then_some(dex)
}

#[derive(Debug)]
struct Entry {
    dexes: Vec<Arc<str>>,
    stamp: u64,
}

#[derive(Debug, Default)]
struct Inner {
    wallets: HashMap<Address, Entry>,
    /// `stamp -> wallet`, oldest first.
    order: BTreeMap<u64, Address>,
    clock: u64,
    /// Interned dex names.
    names: HashMap<String, Arc<str>>,
}

/// Bounded map wallet -> HIP-3 dexes it traded (least recently used eviction).
#[derive(Debug)]
pub(crate) struct Hip3Wallets {
    max_wallets: usize,
    max_dexes: usize,
    inner: Mutex<Inner>,
}

impl Hip3Wallets {
    pub(crate) fn new(max_wallets: usize, max_dexes: usize) -> Self {
        Self {
            max_wallets: max_wallets.max(1),
            max_dexes: max_dexes.max(1),
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Record that `wallet` traded `coin`. Main-dex coins are ignored.
    pub(crate) fn record(&self, wallet: Address, coin: &str) {
        let Some(dex) = dex_of(coin) else {
            return;
        };
        let mut g = self.lock();
        let inner = &mut *g;
        inner.clock = inner.clock.wrapping_add(1);
        let stamp = inner.clock;
        if !inner.wallets.contains_key(&wallet) && inner.wallets.len() >= self.max_wallets {
            if let Some((_, victim)) = inner.order.pop_first() {
                inner.wallets.remove(&victim);
            }
        }
        let name = match inner.names.get(dex) {
            Some(n) => n.clone(),
            None => {
                // Dex names come from the subscribed universe; bound the
                // interner anyway.
                if inner.names.len() >= 1_024 {
                    inner.names.clear();
                }
                let n: Arc<str> = Arc::from(dex);
                inner.names.insert(dex.to_owned(), n.clone());
                n
            }
        };
        let max_dexes = self.max_dexes;
        let entry = inner.wallets.entry(wallet).or_insert(Entry {
            dexes: Vec::new(),
            stamp,
        });
        inner.order.remove(&entry.stamp);
        entry.stamp = stamp;
        inner.order.insert(stamp, wallet);
        if !entry.dexes.iter().any(|d| **d == *dex) {
            if entry.dexes.len() >= max_dexes {
                entry.dexes.remove(0);
            }
            entry.dexes.push(name);
        }
    }

    /// Dexes of `wallet` (oldest first); marks the wallet as recently used so
    /// wallets that are polled stay remembered.
    pub(crate) fn dexes_of(&self, wallet: &Address) -> Vec<Arc<str>> {
        let mut g = self.lock();
        let inner = &mut *g;
        inner.clock = inner.clock.wrapping_add(1);
        let stamp = inner.clock;
        let Some(entry) = inner.wallets.get_mut(wallet) else {
            return Vec::new();
        };
        inner.order.remove(&entry.stamp);
        entry.stamp = stamp;
        inner.order.insert(stamp, *wallet);
        entry.dexes.clone()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        let g = self.lock();
        debug_assert_eq!(g.wallets.len(), g.order.len());
        g.wallets.len()
    }
}

/// Merge the main-dex snapshot with the snapshots of HIP-3 dexes of the same
/// wallet. Each dex has its own collateral, so account values and notionals
/// add up. Positions of a dex snapshot whose coin is not `dex:...` are
/// dropped (they would duplicate main-dex positions). `updated` is the newest
/// of all snapshots.
pub(crate) fn merge_snapshots(
    mut main: AccountSnapshot,
    dexes: Vec<(Arc<str>, AccountSnapshot)>,
) -> AccountSnapshot {
    for (dex, s) in dexes {
        if s.address != main.address {
            continue;
        }
        main.account_value += s.account_value;
        main.total_notional += s.total_notional;
        main.updated = main.updated.max(s.updated);
        main.positions.extend(
            s.positions
                .into_iter()
                .filter(|p| dex_of(&p.coin) == Some(&*dex)),
        );
    }
    main
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{parse_clearinghouse, tests::addr};
    use hldl_core::Side;

    #[test]
    fn dex_names() {
        assert_eq!(dex_of("xyz:TSLA"), Some("xyz"));
        assert_eq!(dex_of("km2:A:B"), Some("km2"));
        assert_eq!(dex_of("BTC"), None);
        assert_eq!(dex_of(":TSLA"), None);
        assert_eq!(dex_of("xyz:"), None);
        assert_eq!(dex_of("XYZ:TSLA"), None);
        assert_eq!(dex_of("a b:TSLA"), None);
        assert_eq!(dex_of("abcdefghijklmnopq:T"), None);
    }

    #[test]
    fn tracker_records_dexes_per_wallet() {
        let t = Hip3Wallets::new(10, 2);
        let a = addr("0x0000000000000000000000000000000000000001");
        t.record(a, "BTC");
        assert_eq!(t.len(), 0, "main-dex coins are not HIP-3");
        t.record(a, "xyz:TSLA");
        t.record(a, "xyz:NVDA");
        t.record(a, "flx:GOLD");
        let d: Vec<String> = t.dexes_of(&a).iter().map(|d| d.to_string()).collect();
        assert_eq!(d, ["xyz", "flx"]);
        // A third dex evicts the oldest one.
        t.record(a, "km:X");
        let d: Vec<String> = t.dexes_of(&a).iter().map(|d| d.to_string()).collect();
        assert_eq!(d, ["flx", "km"]);
        let other = addr("0x0000000000000000000000000000000000000002");
        assert!(t.dexes_of(&other).is_empty());
    }

    #[test]
    fn tracker_is_bounded_and_keeps_recently_used() {
        let t = Hip3Wallets::new(3, 4);
        let w = |n: u8| Address([n; 20]);
        for n in 1..=3 {
            t.record(w(n), "xyz:A");
        }
        // Using wallet 1 makes wallet 2 the least recently used.
        assert_eq!(t.dexes_of(&w(1)).len(), 1);
        t.record(w(4), "xyz:A");
        assert_eq!(t.len(), 3);
        assert!(t.dexes_of(&w(2)).is_empty());
        assert_eq!(t.dexes_of(&w(1)).len(), 1);
        // Re-recording a known wallet never evicts.
        t.record(w(3), "flx:B");
        assert_eq!(t.len(), 3);
        for n in 10..200 {
            t.record(w(n), "xyz:A");
        }
        assert_eq!(t.len(), 3);
        let big = Hip3Wallets::new(MAX_WALLETS, MAX_DEXES_PER_WALLET);
        for i in 0..(MAX_WALLETS as u32 + 50) {
            let mut b = [0u8; 20];
            b[..4].copy_from_slice(&i.to_be_bytes());
            big.record(Address(b), "xyz:A");
        }
        assert_eq!(big.len(), MAX_WALLETS);
    }

    // Live samples (trimmed to two positions each) of one wallet:
    // main dex and dex "xyz".
    const MAIN: &str = r#"{"marginSummary":{"accountValue":"32697.513703","totalNtlPos":"23984.05442","totalRawUsd":"28447.587643","totalMarginUsed":"893.320875"},"crossMarginSummary":{"accountValue":"32697.513703","totalNtlPos":"23984.05442","totalRawUsd":"28447.587643","totalMarginUsed":"893.320875"},"crossMaintenanceMarginUsed":"446.660437","withdrawable":"29157.25975","assetPositions":[{"type":"oneWay","position":{"coin":"BTC","szi":"0.2564","leverage":{"type":"cross","value":40},"entryPx":"43740.8","positionValue":"11260.8316","unrealizedPnl":"45.68304","returnOnEquity":"0.1629333388","liquidationPx":null,"marginUsed":"281.52079","maxLeverage":40,"cumFunding":{"allTime":"41.9097","sinceOpen":"-0.031311","sinceChange":"0.0"}}},{"type":"oneWay","position":{"coin":"ETH","szi":"-7.0132","leverage":{"type":"cross","value":25},"entryPx":"1383.84","positionValue":"9645.25396","unrealizedPnl":"59.947461","returnOnEquity":"0.1544209605","liquidationPx":"5883.7246269779","marginUsed":"385.810158","maxLeverage":25,"cumFunding":{"allTime":"-1.751188","sinceOpen":"-1.324203","sinceChange":"-0.239874"}}}],"time":1797421392625}"#;
    const XYZ: &str = r#"{"marginSummary":{"accountValue":"111780.616315","totalNtlPos":"165644.03019","totalRawUsd":"135242.480425","totalMarginUsed":"5483.417514"},"crossMarginSummary":{"accountValue":"111780.616315","totalNtlPos":"165644.03019","totalRawUsd":"135242.480425","totalMarginUsed":"5483.417514"},"crossMaintenanceMarginUsed":"2741.708756","withdrawable":"88818.123538","assetPositions":[{"type":"oneWay","position":{"coin":"xyz:XYZ100","szi":"-2.9969","leverage":{"type":"cross","value":30},"entryPx":"25999.81","positionValue":"77991.3256","unrealizedPnl":"-72.494228","returnOnEquity":"-0.0279114407","liquidationPx":"61811.441851115","marginUsed":"2599.710853","maxLeverage":30,"cumFunding":{"allTime":"187.918747","sinceOpen":"-1.789598","sinceChange":"0.0"}}},{"type":"oneWay","position":{"coin":"xyz:SKHX","szi":"9.093","leverage":{"type":"cross","value":10},"entryPx":"868.555","positionValue":"7922.54904","unrealizedPnl":"24.77333","returnOnEquity":"0.0313674773","liquidationPx":null,"marginUsed":"792.254904","maxLeverage":10,"cumFunding":{"allTime":"-172.427474","sinceOpen":"0.0","sinceChange":"0.0"}}},{"type":"oneWay","position":{"coin":"BTC","szi":"1","entryPx":"1","positionValue":"1","unrealizedPnl":"0"}}],"time":1797421385149}"#;

    #[test]
    fn merge_two_clearinghouse_snapshots() {
        let user = addr("0x1093158be05ea51ea3c505ea03390569044a7f3f");
        let main = parse_clearinghouse(MAIN.as_bytes(), user, 0).expect("main");
        let xyz = parse_clearinghouse(XYZ.as_bytes(), user, 0).expect("xyz");
        assert_eq!(xyz.positions.len(), 3);
        let m = merge_snapshots(main, vec![(Arc::from("xyz"), xyz)]);
        assert_eq!(m.address, user);
        let coins: Vec<&str> = m.positions.iter().map(|p| &*p.coin).collect();
        // The stray main-dex coin inside the xyz snapshot is dropped.
        assert_eq!(coins, ["BTC", "ETH", "xyz:XYZ100", "xyz:SKHX"]);
        assert!((m.account_value - (32_697.513_703 + 111_780.616_315)).abs() < 1e-6);
        assert!((m.total_notional - (23_984.054_42 + 165_644.030_19)).abs() < 1e-6);
        assert_eq!(m.updated, 1_797_421_392_625);
        assert_eq!(m.positions[2].side, Side::Short);
        // A snapshot of another wallet is never merged.
        let other = parse_clearinghouse(XYZ.as_bytes(), Address([9; 20]), 0).expect("other");
        let main = parse_clearinghouse(MAIN.as_bytes(), user, 0).expect("main");
        let m = merge_snapshots(main, vec![(Arc::from("xyz"), other)]);
        assert_eq!(m.positions.len(), 2);
    }
}
