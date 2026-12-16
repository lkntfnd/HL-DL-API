//! Whale discovery and tracked-wallet positions.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::{AccountSnapshot, Address, Coin, Millis, Position, Side};

/// Why a wallet is tracked. Serializes as a list of names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tags(u8);

impl Tags {
    /// Discovered from whale-sized trades.
    pub const WHALE: Self = Self(1);
    /// Configured watchlist.
    pub const WATCHLIST: Self = Self(1 << 1);
    /// Top of the leaderboard by 30-day PnL.
    pub const SMART: Self = Self(1 << 2);
    /// Bottom of the leaderboard by 30-day PnL.
    pub const DUMB: Self = Self(1 << 3);
    pub const HLP: Self = Self(1 << 4);
    pub const LIQUIDATOR: Self = Self(1 << 5);
    /// Tags that pin a wallet (never evicted).
    pub const PINNING: Self = Self((1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5));

    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    #[must_use]
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
    /// Names in a fixed order: whale, watchlist, smart, dumb, hlp, liquidator.
    #[must_use]
    pub fn names(self) -> Vec<&'static str> {
        const NAMED: [(Tags, &str); 6] = [
            (Tags::WHALE, "whale"),
            (Tags::WATCHLIST, "watchlist"),
            (Tags::SMART, "smart"),
            (Tags::DUMB, "dumb"),
            (Tags::HLP, "hlp"),
            (Tags::LIQUIDATOR, "liquidator"),
        ];
        NAMED
            .iter()
            .filter(|(flag, _)| self.contains(*flag))
            .map(|(_, name)| *name)
            .collect()
    }
}

impl Serialize for Tags {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.names().serialize(s)
    }
}

/// Unknown names are ignored so newer servers stay readable.
impl<'de> Deserialize<'de> for Tags {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let names = Vec::<std::borrow::Cow<'de, str>>::deserialize(d)?;
        Ok(names.iter().fold(Self::empty(), |t, n| {
            t.union(match n.as_ref() {
                "whale" => Self::WHALE,
                "watchlist" => Self::WATCHLIST,
                "smart" => Self::SMART,
                "dumb" => Self::DUMB,
                "hlp" => Self::HLP,
                "liquidator" => Self::LIQUIDATOR,
                _ => Self::empty(),
            })
        }))
    }
}

/// What we know about a discovered whale wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhaleInfo {
    pub address: Address,
    pub first_seen: Millis,
    pub last_seen: Millis,
    /// Sum of notional of whale-sized trades observed for this wallet.
    pub volume_usd: f64,
    pub trades: u64,
    /// True when `tags` intersects [`Tags::PINNING`]; pinned wallets are never evicted.
    pub pinned: bool,
    pub tags: Tags,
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
            w.tags = w.tags.union(Tags::WHALE);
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
                tags: Tags::WHALE,
                last_polled: None,
            },
        );
    }
    /// Add a pinned watchlist wallet (same as `tag(addr, Tags::WATCHLIST, now)`).
    pub fn pin(&mut self, addr: Address, now: Millis) {
        self.tag(addr, Tags::WATCHLIST, now);
    }
    /// Add `tags` to a wallet, inserting it if absent; keeps `pinned` in step
    /// with [`Tags::PINNING`]. Pinned inserts may exceed `max`.
    ///
    /// An unpinned insert into a full registry evicts like [`Self::observe`]
    /// and is dropped when nothing can be evicted.
    pub fn tag(&mut self, addr: Address, tags: Tags, now: Millis) {
        if let Some(w) = self.wallets.get_mut(&addr) {
            w.tags = w.tags.union(tags);
            w.pinned = w.tags.intersects(Tags::PINNING);
            return;
        }
        let pinned = tags.intersects(Tags::PINNING);
        if !pinned && self.wallets.len() >= self.max {
            let Some(victim) = self.eviction_victim() else {
                return;
            };
            self.wallets.remove(&victim);
        }
        self.wallets.insert(
            addr,
            WhaleInfo {
                address: addr,
                first_seen: now,
                last_seen: now,
                volume_usd: 0.0,
                trades: 0,
                pinned,
                tags,
                last_polled: None,
            },
        );
    }
    /// Make `tag` (one flag) apply to exactly `addrs`: add it to each of them
    /// and remove it from every other wallet. A wallet left with no tags at all
    /// and no observed trades is removed.
    pub fn retag(&mut self, tag: Tags, addrs: &[Address], now: Millis) {
        for addr in addrs {
            self.tag(*addr, tag, now);
        }
        let keep: HashSet<&Address> = addrs.iter().collect();
        for w in self.wallets.values_mut() {
            if !keep.contains(&w.address) {
                w.tags = w.tags.without(tag);
                w.pinned = w.tags.intersects(Tags::PINNING);
            }
        }
        self.wallets
            .retain(|_, w| !(w.tags == Tags::empty() && w.trades == 0));
    }
    #[must_use]
    pub fn tags_of(&self, addr: &Address) -> Tags {
        self.wallets.get(addr).map_or(Tags::empty(), |w| w.tags)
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
    /// Merge persisted wallets. Pinned wallets go first, then the rest by
    /// `volume_usd` descending. New wallets respect `max`: a pinned one evicts
    /// the current eviction victim (an unpinned wallet) and is skipped when
    /// there is none; an unpinned one evicts it only when it has more volume.
    /// The live registry may still exceed `max` through configured watchlist
    /// pins and new rankings, never through an import. `WATCHLIST` is
    /// dropped from persisted tags (the configured watchlist is the source) and
    /// `pinned` is recomputed from the tags. A wallet already present is merged:
    /// volumes and trade counts add up, seen times widen, tags unite. Wallets
    /// left with no tags and no trades are skipped. Returns `(imported, skipped)`.
    pub fn import(&mut self, wallets: Vec<WhaleInfo>) -> (usize, usize) {
        let mut wallets: Vec<WhaleInfo> = wallets
            .into_iter()
            .map(|mut w| {
                w.tags = w.tags.without(Tags::WATCHLIST);
                w.pinned = w.tags.intersects(Tags::PINNING);
                if !w.volume_usd.is_finite() || w.volume_usd < 0.0 {
                    w.volume_usd = 0.0;
                }
                w
            })
            .collect();
        wallets.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.volume_usd.total_cmp(&a.volume_usd))
                .then_with(|| b.last_seen.cmp(&a.last_seen))
                .then_with(|| a.address.cmp(&b.address))
        });
        let (mut imported, mut skipped) = (0, 0);
        // Set once an eviction finds no victim: later wallets of the same kind
        // (sorted after it) cannot find one either, so the O(n) search is skipped.
        let (mut no_room_pinned, mut no_room_unpinned) = (false, false);
        for w in wallets {
            if w.tags == Tags::empty() && w.trades == 0 {
                skipped += 1;
                continue;
            }
            if let Some(cur) = self.wallets.get_mut(&w.address) {
                cur.first_seen = cur.first_seen.min(w.first_seen);
                cur.last_seen = cur.last_seen.max(w.last_seen);
                cur.volume_usd += w.volume_usd;
                cur.trades = cur.trades.saturating_add(w.trades);
                cur.tags = cur.tags.union(w.tags);
                cur.pinned = cur.tags.intersects(Tags::PINNING);
                cur.last_polled = cur.last_polled.max(w.last_polled);
                imported += 1;
                continue;
            }
            if self.wallets.len() >= self.max {
                let no_room = if w.pinned {
                    &mut no_room_pinned
                } else {
                    &mut no_room_unpinned
                };
                let victim = if *no_room {
                    None
                } else {
                    self.eviction_victim().and_then(|v| {
                        let v = self.wallets.get(&v)?;
                        (w.pinned || v.volume_usd < w.volume_usd).then_some(v.address)
                    })
                };
                let Some(victim) = victim else {
                    *no_room = true;
                    skipped += 1;
                    continue;
                };
                self.wallets.remove(&victim);
            }
            self.wallets.insert(w.address, w);
            imported += 1;
        }
        (imported, skipped)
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

/// Kind of change between two snapshots of one wallet's position in one coin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Opened,
    Increased,
    Reduced,
    Closed,
    /// Long to short or short to long between snapshots.
    Flipped,
}

/// A tracked wallet changed a position between two polls.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionChange {
    pub address: Address,
    pub coin: Coin,
    pub kind: ChangeKind,
    /// Signed size before (positive long, negative short; 0 when opened).
    pub size_before: f64,
    /// Signed size after (0 when closed).
    pub size_after: f64,
    /// USD value of `|size_after - size_before|` at `px`.
    pub delta_usd: f64,
    /// Mark (or entry, if no mark) price of the newer snapshot, or of the older one when closed.
    pub px: f64,
    /// Liquidation price after the change, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liquidation_px: Option<f64>,
    pub time: Millis,
}

impl crate::Timestamped for PositionChange {
    fn ts(&self) -> Millis {
        self.time
    }
}

/// One-minute snapshot of a position close to liquidation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearLiqSnapshot {
    pub time: Millis,
    pub address: Address,
    pub coin: Coin,
    pub side: Side,
    pub size: f64,
    pub notional: f64,
    pub entry_px: f64,
    pub mark_px: f64,
    pub liquidation_px: f64,
    pub distance_pct: f64,
}

impl crate::Timestamped for NearLiqSnapshot {
    fn ts(&self) -> Millis {
        self.time
    }
}

/// Tracked liquidation prices of one coin grouped into a price band.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiqLevel {
    pub price_low: f64,
    pub price_high: f64,
    /// Notional of long positions liquidated inside this band (below the mark).
    pub long_usd: f64,
    /// Notional of short positions liquidated inside this band (above the mark).
    pub short_usd: f64,
    pub positions: u32,
}

/// Signed sizes (long positive) and the newest position per coin.
fn signed_by_coin(a: &AccountSnapshot) -> BTreeMap<&Coin, (f64, &Position)> {
    let mut map: BTreeMap<&Coin, (f64, &Position)> = BTreeMap::new();
    for p in &a.positions {
        if !p.size.is_finite() || p.size == 0.0 {
            continue;
        }
        let signed = match p.side {
            Side::Long => p.size,
            Side::Short => -p.size,
        };
        let entry = map.entry(&p.coin).or_insert((0.0, p));
        entry.0 += signed;
        entry.1 = p;
    }
    map.retain(|_, (size, _)| *size != 0.0);
    map
}

fn position_px(p: &Position) -> f64 {
    p.mark_px
        .filter(|m| m.is_finite() && *m > 0.0)
        .unwrap_or(p.entry_px)
}

/// Per-coin changes from `old` to `new`, ordered by coin.
fn diff_positions(old: &AccountSnapshot, new: &AccountSnapshot) -> Vec<PositionChange> {
    let before = signed_by_coin(old);
    let after = signed_by_coin(new);
    let coins: std::collections::BTreeSet<&Coin> =
        before.keys().chain(after.keys()).copied().collect();
    let mut out = Vec::new();
    for coin in coins {
        let (kind, size_before, size_after, px_pos, liquidation_px) =
            match (before.get(coin), after.get(coin)) {
                (None, Some((n, p))) => (ChangeKind::Opened, 0.0, *n, *p, p.liquidation_px),
                (Some((o, p)), None) => (ChangeKind::Closed, *o, 0.0, *p, None),
                (Some((o, _)), Some((n, p))) => {
                    if (n - o).abs() < 0.001 * o.abs().max(n.abs()) {
                        continue;
                    }
                    let kind = if (*o > 0.0) != (*n > 0.0) {
                        ChangeKind::Flipped
                    } else if n.abs() > o.abs() {
                        ChangeKind::Increased
                    } else {
                        ChangeKind::Reduced
                    };
                    (kind, *o, *n, *p, p.liquidation_px)
                }
                (None, None) => continue,
            };
        let px = position_px(px_pos);
        out.push(PositionChange {
            address: new.address,
            coin: Coin::clone(coin),
            kind,
            size_before,
            size_after,
            delta_usd: (size_after - size_before).abs() * px,
            px,
            liquidation_px,
            time: new.updated,
        });
    }
    out
}

impl PositionBook {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Replace the wallet's snapshot and return what changed per coin compared
    /// with the previous snapshot (none for a wallet seen for the first time).
    /// Size changes below 0.1 % of the larger size are ignored. A snapshot with
    /// no positions removes the wallet (its positions are reported closed).
    pub fn upsert(&mut self, snapshot: AccountSnapshot) -> Vec<PositionChange> {
        let addr = snapshot.address;
        let changes = match self.accounts.get(&addr) {
            Some(prev) => diff_positions(prev, &snapshot),
            None => Vec::new(),
        };
        if snapshot.positions.is_empty() {
            self.accounts.remove(&addr);
        } else {
            self.accounts.insert(addr, snapshot);
        }
        changes
    }
    /// Price bands of `band_pct` percent of `mark_px` (e.g. 0.5) covering
    /// `mark_px * (1 ± range_pct / 100)`, ordered by price ascending, with the
    /// notional of tracked positions whose liquidation price falls in each band.
    /// Empty bands are omitted. Invalid inputs → empty.
    #[must_use]
    ///
    /// Longs add to `long_usd` and shorts to `short_usd` whatever side of the
    /// mark their liquidation price sits on. Needs finite positive inputs,
    /// `band_pct <= range_pct` and at most 2,000 bands.
    pub fn liquidation_levels(
        &self,
        coin: &str,
        mark_px: f64,
        band_pct: f64,
        range_pct: f64,
    ) -> Vec<LiqLevel> {
        const MAX_BANDS: f64 = 2_000.0;
        let valid = |x: f64| x.is_finite() && x > 0.0;
        if !(valid(mark_px) && valid(band_pct) && valid(range_pct)) || band_pct > range_pct {
            return Vec::new();
        }
        let span = mark_px * range_pct / 100.0;
        let low = (mark_px - span).max(0.0);
        let high = mark_px + span;
        let width = mark_px * band_pct / 100.0;
        let bands = ((high - low) / width).ceil();
        if !valid(width) || !bands.is_finite() || bands < 1.0 || bands > MAX_BANDS {
            return Vec::new();
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let last = bands as usize - 1;
        let mut acc: BTreeMap<usize, LiqLevel> = BTreeMap::new();
        for p in self.all_positions().filter(|p| &*p.coin == coin) {
            let Some(liq) = p.liquidation_px.filter(|l| valid(*l)) else {
                continue;
            };
            if liq < low || liq > high || !p.notional.is_finite() {
                continue;
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let idx = (((liq - low) / width).floor() as usize).min(last);
            #[allow(clippy::cast_precision_loss)]
            let band_start = low + idx as f64 * width;
            let level = acc.entry(idx).or_insert(LiqLevel {
                price_low: band_start,
                price_high: band_start + width,
                long_usd: 0.0,
                short_usd: 0.0,
                positions: 0,
            });
            match p.side {
                Side::Long => level.long_usd += p.notional,
                Side::Short => level.short_usd += p.notional,
            }
            level.positions += 1;
        }
        acc.into_values().collect()
    }
    /// Positions with `distance_to_liq_pct() <= max_pct` and notional >= `min_notional`,
    /// as snapshots stamped `now`.
    #[must_use]
    ///
    /// Positions without a mark or liquidation price are skipped. Sorted by
    /// address, then coin.
    pub fn near_liq_snapshots(
        &self,
        now: Millis,
        max_pct: f64,
        min_notional: f64,
    ) -> Vec<NearLiqSnapshot> {
        let mut out: Vec<NearLiqSnapshot> = self
            .all_positions()
            .filter_map(|p| {
                let distance_pct = p.distance_to_liq_pct()?;
                if !(distance_pct <= max_pct && p.notional >= min_notional) {
                    return None;
                }
                Some(NearLiqSnapshot {
                    time: now,
                    address: p.address,
                    coin: Coin::clone(&p.coin),
                    side: p.side,
                    size: p.size,
                    notional: p.notional,
                    entry_px: p.entry_px,
                    mark_px: p.mark_px?,
                    liquidation_px: p.liquidation_px?,
                    distance_pct,
                })
            })
            .collect();
        out.sort_by(|a, b| a.address.cmp(&b.address).then_with(|| a.coin.cmp(&b.coin)));
        out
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
    fn import_respects_max_keeps_pinned_and_merges() {
        let mut src = registry_with(10, &[(1, 50.0, 1), (2, 10.0, 5), (3, 30.0, 2), (4, 5.0, 3)]);
        src.tag(addr(5), Tags::SMART, 7);
        src.pin(addr(6), 8);
        src.mark_polled(addr(1), 42);
        let exported = src.list();

        // Max 2: the SMART wallet stays pinned; WATCHLIST is dropped (config re-pins it), so
        // addr(6) has no tags left. One slot remains for the largest unpinned wallet.
        let mut dst = WhaleRegistry::new(2);
        let (imported, skipped) = dst.import(exported.clone());
        assert!(dst.contains(&addr(5)), "pinned wallet kept");
        assert!(dst.tags_of(&addr(5)).contains(Tags::SMART));
        assert!(dst.contains(&addr(1)), "largest unpinned wallet kept");
        assert_eq!(dst.len(), 2);
        assert!(
            !dst.contains(&addr(6)),
            "watchlist-only wallet is not restored"
        );
        assert_eq!((imported, skipped), (2, 4));
        assert_eq!(
            dst.list()
                .iter()
                .find(|w| w.address == addr(1))
                .unwrap()
                .last_polled,
            Some(42)
        );

        // Large enough: everything but the watchlist-only wallet round-trips.
        let mut all = WhaleRegistry::new(10);
        all.import(exported.clone());
        let mut expected: Vec<WhaleInfo> = exported
            .iter()
            .filter(|w| w.address != addr(6))
            .cloned()
            .collect();
        expected.sort_by(|a, b| {
            b.volume_usd
                .total_cmp(&a.volume_usd)
                .then(a.address.cmp(&b.address))
        });
        assert_eq!(all.list(), expected);

        // A live wallet merges with its persisted record; a larger import evicts a smaller live one.
        let mut live = WhaleRegistry::new(2);
        live.observe(addr(1), 5.0, 100);
        live.observe(addr(9), 1.0, 100);
        live.import(exported);
        let w = live
            .list()
            .into_iter()
            .find(|w| w.address == addr(1))
            .unwrap();
        assert!((w.volume_usd - 55.0).abs() < 1e-9);
        assert_eq!((w.first_seen, w.last_seen, w.trades), (1, 100, 2));
        assert!(!live.contains(&addr(9)), "smaller live wallet evicted");
        assert!(
            live.contains(&addr(5)),
            "pinned wallet takes an unpinned slot"
        );
        assert_eq!(live.len(), 2);

        // A registry already full of pinned wallets takes no more pinned ones.
        let mut full = WhaleRegistry::new(1);
        full.pin(addr(20), 1);
        let many: Vec<WhaleInfo> = (30..130u8)
            .map(|i| {
                let mut r = WhaleRegistry::new(1);
                r.tag(addr(i), Tags::SMART, 1);
                r.list().remove(0)
            })
            .collect();
        let (imported, skipped) = full.import(many);
        assert_eq!((imported, skipped), (0, 100));
        assert_eq!(full.len(), 1);
        assert!(full.contains(&addr(20)));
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

    #[test]
    fn tag_names_have_fixed_order() {
        assert!(Tags::empty().names().is_empty());
        let all = [
            Tags::LIQUIDATOR,
            Tags::HLP,
            Tags::DUMB,
            Tags::SMART,
            Tags::WATCHLIST,
            Tags::WHALE,
        ]
        .into_iter()
        .fold(Tags::empty(), Tags::union);
        assert_eq!(
            all.names(),
            ["whale", "watchlist", "smart", "dumb", "hlp", "liquidator"]
        );
        assert_eq!(Tags::SMART.union(Tags::WHALE).names(), ["whale", "smart"]);
        assert_eq!(
            serde_json::to_string(&Tags::HLP.union(Tags::DUMB)).unwrap(),
            "[\"dumb\",\"hlp\"]"
        );
    }

    #[test]
    fn tag_inserts_with_zero_stats_and_unions_on_existing() {
        let mut r = WhaleRegistry::new(10);
        r.tag(addr(1), Tags::SMART, 77);
        let w = r.list().remove(0);
        assert_eq!((w.first_seen, w.last_seen, w.trades), (77, 77, 0));
        assert!(w.volume_usd == 0.0 && w.pinned && w.last_polled.is_none());
        r.tag(addr(1), Tags::DUMB, 99);
        let w = r.list().remove(0);
        assert_eq!(w.first_seen, 77);
        assert_eq!(w.tags, Tags::SMART.union(Tags::DUMB));
        assert_eq!(r.tags_of(&addr(1)), w.tags);
        assert_eq!(r.tags_of(&addr(2)), Tags::empty());
    }

    #[test]
    fn tag_pins_an_observed_whale_and_keeps_its_stats() {
        let mut r = registry_with(10, &[(1, 5.0, 1)]);
        r.tag(addr(1), Tags::WHALE, 9);
        assert!(!r.list()[0].pinned, "whale alone does not pin");
        r.tag(addr(1), Tags::HLP, 9);
        let w = r.list().remove(0);
        assert!(w.pinned && w.trades == 1);
        assert!(w.tags.contains(Tags::WHALE) && w.tags.contains(Tags::HLP));
    }

    #[test]
    fn tag_on_full_registry_evicts_unpinned_only_for_unpinned_inserts() {
        let mut r = registry_with(2, &[(1, 5.0, 1), (2, 6.0, 1)]);
        r.tag(addr(3), Tags::SMART, 5);
        assert_eq!(r.len(), 3, "pinned insert may exceed max");
        r.tag(addr(4), Tags::WHALE, 5);
        assert!(r.contains(&addr(3)), "pinned survives");
        assert!(r.contains(&addr(4)));
        assert_eq!(r.len(), 3, "one unpinned wallet was evicted");
    }

    #[test]
    fn observe_marks_pinned_wallet_as_whale_too() {
        let mut r = WhaleRegistry::new(5);
        r.pin(addr(1), 0);
        assert!(!r.tags_of(&addr(1)).contains(Tags::WHALE));
        r.observe(addr(1), 10.0, 5);
        assert_eq!(r.tags_of(&addr(1)), Tags::WATCHLIST.union(Tags::WHALE));
    }

    #[test]
    fn retag_moves_tag_and_recomputes_pinning() {
        let mut r = registry_with(10, &[(1, 5.0, 1), (2, 6.0, 1)]);
        r.retag(Tags::SMART, &[addr(1), addr(3)], 50);
        assert!(r.tags_of(&addr(1)).contains(Tags::SMART));
        assert!(r.tags_of(&addr(3)).contains(Tags::SMART));
        assert!(!r.tags_of(&addr(2)).contains(Tags::SMART));
        assert!(
            r.list()
                .iter()
                .find(|w| w.address == addr(1))
                .unwrap()
                .pinned
        );
        // Move the tag: wallet 1 loses it and unpins; wallet 3 (no trades) disappears.
        r.retag(Tags::SMART, &[addr(2)], 60);
        let w1 = r.list().into_iter().find(|w| w.address == addr(1)).unwrap();
        assert!(!w1.pinned && w1.tags == Tags::WHALE);
        assert!(!r.contains(&addr(3)));
        assert!(r.tags_of(&addr(2)).contains(Tags::SMART));
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn retag_keeps_other_pins_and_trade_history_and_removes_empty() {
        let mut r = WhaleRegistry::new(10);
        r.tag(addr(1), Tags::SMART.union(Tags::WATCHLIST), 0);
        r.tag(addr(2), Tags::SMART, 0);
        r.tag(addr(4), Tags::DUMB, 0);
        r.retag(Tags::SMART, &[], 5);
        let w1 = r.list().into_iter().find(|w| w.address == addr(1)).unwrap();
        assert_eq!(w1.tags, Tags::WATCHLIST);
        assert!(w1.pinned, "watchlist still pins");
        assert!(!r.contains(&addr(2)), "no tags and no trades: removed");
        assert!(r.contains(&addr(4)));
        // A wallet with trades but no tags is kept.
        let mut r = WhaleRegistry::new(10);
        r.observe(addr(5), 1.0, 0);
        r.tag(addr(5), Tags::SMART, 0);
        r.retag(Tags::SMART, &[], 1);
        r.retag(Tags::WHALE, &[], 1);
        assert!(r.contains(&addr(5)), "trades > 0 keeps it");
        assert_eq!(r.tags_of(&addr(5)), Tags::empty());
    }

    // ---- upsert change detection ----

    fn sized(owner: u8, coin: &str, side: Side, size: f64, mark: Option<f64>) -> Position {
        let mut p = pos(owner, coin, side, size * 10.0, 10.0, 5.0);
        p.size = size;
        p.mark_px = mark;
        p.entry_px = 7.0;
        p
    }

    fn one_change(prev: Position, next: Position) -> Option<PositionChange> {
        let mut b = PositionBook::new();
        b.upsert(snap(
            1,
            1,
            vec![prev, sized(1, "ZZZ", Side::Long, 1.0, None)],
        ));
        let mut changes = b.upsert(snap(
            1,
            2,
            vec![next, sized(1, "ZZZ", Side::Long, 1.0, None)],
        ));
        assert!(changes.len() <= 1);
        changes.pop()
    }

    #[test]
    fn first_snapshot_reports_no_changes() {
        let mut b = PositionBook::new();
        let ch = b.upsert(snap(
            1,
            1,
            vec![sized(1, "BTC", Side::Long, 1.0, Some(10.0))],
        ));
        assert!(ch.is_empty());
    }

    #[test]
    fn opened_closed_increased_reduced_flipped() {
        let mut b = PositionBook::new();
        b.upsert(snap(
            1,
            1,
            vec![sized(1, "ETH", Side::Long, 1.0, Some(10.0))],
        ));
        // BTC opens (ETH unchanged).
        let ch = b.upsert(snap(
            1,
            2,
            vec![
                sized(1, "ETH", Side::Long, 1.0, Some(10.0)),
                sized(1, "BTC", Side::Short, 2.0, Some(100.0)),
            ],
        ));
        assert_eq!(ch.len(), 1);
        let c = &ch[0];
        assert_eq!(c.kind, ChangeKind::Opened);
        assert_eq!((c.size_before, c.size_after), (0.0, -2.0));
        assert!((c.px - 100.0).abs() < 1e-9 && (c.delta_usd - 200.0).abs() < 1e-9);
        assert_eq!(
            (c.time, c.address, c.liquidation_px),
            (2, addr(1), Some(5.0))
        );
        assert_eq!(&*c.coin, "BTC");

        // ETH increased, BTC reduced in one snapshot: ordered by coin.
        let ch = b.upsert(snap(
            1,
            3,
            vec![
                sized(1, "ETH", Side::Long, 3.0, Some(12.0)),
                sized(1, "BTC", Side::Short, 0.5, Some(90.0)),
            ],
        ));
        assert_eq!(ch.len(), 2);
        assert_eq!((&*ch[0].coin, ch[0].kind), ("BTC", ChangeKind::Reduced));
        assert_eq!((ch[0].size_before, ch[0].size_after), (-2.0, -0.5));
        assert!((ch[0].delta_usd - 1.5 * 90.0).abs() < 1e-9);
        assert_eq!((&*ch[1].coin, ch[1].kind), ("ETH", ChangeKind::Increased));
        assert!((ch[1].delta_usd - 2.0 * 12.0).abs() < 1e-9);

        // BTC flips short -> long, ETH closes.
        let ch = b.upsert(snap(
            1,
            4,
            vec![sized(1, "BTC", Side::Long, 1.0, Some(95.0))],
        ));
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[0].kind, ChangeKind::Flipped);
        assert_eq!((ch[0].size_before, ch[0].size_after), (-0.5, 1.0));
        assert!((ch[0].delta_usd - 1.5 * 95.0).abs() < 1e-9);
        assert_eq!(ch[1].kind, ChangeKind::Closed);
        assert_eq!((ch[1].size_before, ch[1].size_after), (3.0, 0.0));
        assert!((ch[1].px - 12.0).abs() < 1e-9, "closed uses the old mark");
        assert_eq!(ch[1].liquidation_px, None);
        assert!((ch[1].delta_usd - 36.0).abs() < 1e-9);
    }

    #[test]
    fn px_falls_back_to_entry_when_no_mark() {
        let c = one_change(
            sized(1, "BTC", Side::Long, 1.0, None),
            sized(1, "BTC", Side::Long, 2.0, None),
        )
        .unwrap();
        assert!((c.px - 7.0).abs() < 1e-9 && (c.delta_usd - 7.0).abs() < 1e-9);
        let c = one_change(
            sized(1, "BTC", Side::Long, 1.0, Some(9.0)),
            sized(1, "BTC", Side::Long, 0.0, None),
        );
        assert_eq!(
            c.unwrap().kind,
            ChangeKind::Closed,
            "zero size counts as absent"
        );
    }

    #[test]
    fn change_threshold_is_a_tenth_of_a_percent_of_the_larger_size() {
        let up = |new: f64| {
            one_change(
                sized(1, "BTC", Side::Long, 1_000.0, Some(1.0)),
                sized(1, "BTC", Side::Long, new, Some(1.0)),
            )
        };
        assert!(up(1_000.5).is_none());
        assert!(up(1_000.99).is_none());
        assert_eq!(up(1_002.0).unwrap().kind, ChangeKind::Increased);
        assert!(up(999.5).is_none());
        assert_eq!(up(990.0).unwrap().kind, ChangeKind::Reduced);
        // Tiny flips are still flips.
        let c = one_change(
            sized(1, "BTC", Side::Long, 0.0005, Some(1.0)),
            sized(1, "BTC", Side::Short, 0.0005, Some(1.0)),
        );
        assert_eq!(c.unwrap().kind, ChangeKind::Flipped);
    }

    #[test]
    fn empty_snapshot_closes_everything_and_removes_wallet() {
        let mut b = book();
        let ch = b.upsert(snap(2, 500, vec![]));
        assert!(ch.is_empty(), "offsetting BTC long and short net to flat");
        assert!(b.account(&addr(2)).is_none());

        let mut b = book();
        let ch = b.upsert(snap(1, 500, vec![]));
        let kinds: Vec<(String, ChangeKind)> =
            ch.iter().map(|c| (c.coin.to_string(), c.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("BTC".to_owned(), ChangeKind::Closed),
                ("ETH".to_owned(), ChangeKind::Closed)
            ]
        );
        assert!((ch[0].delta_usd - 100.0).abs() < 1e-9);
        assert!(b.upsert(snap(1, 600, vec![])).is_empty(), "already gone");
        assert!(b.upsert(snap(77, 600, vec![])).is_empty(), "never seen");
    }

    // ---- liquidation levels ----

    fn liq_book() -> PositionBook {
        let mut b = PositionBook::new();
        let mut a = pos(1, "BTC", Side::Long, 1_000.0, 100.0, 95.2); // band [95, 95.5)
        a.size = 10.0;
        let c = pos(2, "BTC", Side::Long, 500.0, 100.0, 95.4);
        let d = pos(3, "BTC", Side::Short, 300.0, 100.0, 104.9);
        let e = pos(4, "BTC", Side::Short, 200.0, 100.0, 90.0); // short liq below mark still counts
        let out = pos(5, "BTC", Side::Long, 9_000.0, 100.0, 50.0); // outside the range
        let other = pos(6, "ETH", Side::Long, 9_000.0, 100.0, 95.2);
        let mut none = pos(7, "BTC", Side::Long, 9_000.0, 100.0, 95.2);
        none.liquidation_px = None;
        let mut zero = pos(8, "BTC", Side::Long, 9_000.0, 100.0, 95.2);
        zero.liquidation_px = Some(0.0);
        for (n, p) in [
            (1, a),
            (2, c),
            (3, d),
            (4, e),
            (5, out),
            (6, other),
            (7, none),
            (8, zero),
        ] {
            b.upsert(snap(n, 0, vec![p]));
        }
        b
    }

    #[test]
    fn liquidation_levels_band_by_price() {
        let b = liq_book();
        let levels = b.liquidation_levels("BTC", 100.0, 0.5, 10.0);
        assert_eq!(levels.len(), 3);
        // Prices ascending; empty bands omitted.
        assert!(levels.windows(2).all(|w| w[0].price_low < w[1].price_low));
        let l0 = &levels[0];
        assert!((l0.price_low - 90.0).abs() < 1e-9 && (l0.price_high - 90.5).abs() < 1e-9);
        assert_eq!((l0.long_usd, l0.short_usd, l0.positions), (0.0, 200.0, 1));
        let l1 = &levels[1];
        assert!((l1.price_low - 95.0).abs() < 1e-9 && (l1.price_high - 95.5).abs() < 1e-9);
        assert_eq!((l1.long_usd, l1.short_usd, l1.positions), (1_500.0, 0.0, 2));
        let l2 = &levels[2];
        assert!((l2.price_low - 104.5).abs() < 1e-9);
        assert_eq!((l2.long_usd, l2.short_usd, l2.positions), (0.0, 300.0, 1));
        assert!(b.liquidation_levels("SOL", 100.0, 0.5, 10.0).is_empty());
        assert!(b.liquidation_levels("btc", 100.0, 0.5, 10.0).is_empty());
    }

    #[test]
    fn liquidation_levels_range_edges_are_inclusive() {
        let mut b = PositionBook::new();
        b.upsert(snap(
            1,
            0,
            vec![pos(1, "BTC", Side::Long, 1.0, 100.0, 90.0)],
        ));
        b.upsert(snap(
            2,
            0,
            vec![pos(2, "BTC", Side::Short, 2.0, 100.0, 110.0)],
        ));
        let levels = b.liquidation_levels("BTC", 100.0, 5.0, 10.0);
        assert_eq!(levels.len(), 2);
        assert_eq!(levels[0].long_usd, 1.0);
        assert_eq!(
            levels[1].short_usd, 2.0,
            "upper edge falls in the last band"
        );
        assert!((levels[1].price_high - 110.0).abs() < 1e-9);
    }

    #[test]
    fn liquidation_levels_reject_invalid_inputs() {
        let b = liq_book();
        let ok = b.liquidation_levels("BTC", 100.0, 0.5, 10.0);
        assert!(!ok.is_empty());
        for (mark, band, range) in [
            (0.0, 0.5, 10.0),
            (-1.0, 0.5, 10.0),
            (f64::NAN, 0.5, 10.0),
            (f64::INFINITY, 0.5, 10.0),
            (100.0, 0.0, 10.0),
            (100.0, -1.0, 10.0),
            (100.0, f64::NAN, 10.0),
            (100.0, 0.5, 0.0),
            (100.0, 0.5, f64::NAN),
            (100.0, 20.0, 10.0),
            (100.0, 0.001, 10.0),
        ] {
            assert!(
                b.liquidation_levels("BTC", mark, band, range).is_empty(),
                "{mark} {band} {range}"
            );
        }
        // 1,000 bands is allowed, 4,000 is over the 2,000 cap.
        assert!(!b.liquidation_levels("BTC", 100.0, 0.02, 10.0).is_empty());
        assert!(b.liquidation_levels("BTC", 100.0, 0.01, 20.0).is_empty());
        // A range wider than 100 % clamps the low edge at zero.
        assert!(!b.liquidation_levels("BTC", 100.0, 10.0, 150.0).is_empty());
    }

    // ---- near-liq snapshots ----

    #[test]
    fn near_liq_snapshots_filter_and_stamp() {
        let mut b = PositionBook::new();
        let mut no_mark = pos(3, "BTC", Side::Long, 5_000.0, 100.0, 99.0);
        no_mark.mark_px = None;
        let mut no_liq = pos(4, "BTC", Side::Long, 5_000.0, 100.0, 99.0);
        no_liq.liquidation_px = None;
        b.upsert(snap(
            2,
            0,
            vec![
                pos(2, "ETH", Side::Short, 5_000.0, 100.0, 104.0), // 4 %
                pos(2, "BTC", Side::Long, 50.0, 100.0, 99.0),      // too small
            ],
        ));
        b.upsert(snap(
            1,
            0,
            vec![pos(1, "BTC", Side::Long, 5_000.0, 100.0, 98.0)],
        )); // 2 %
        b.upsert(snap(3, 0, vec![no_mark]));
        b.upsert(snap(4, 0, vec![no_liq]));
        b.upsert(snap(
            5,
            0,
            vec![pos(5, "BTC", Side::Long, 5_000.0, 100.0, 80.0)],
        )); // 20 %
        let got = b.near_liq_snapshots(1_234, 5.0, 1_000.0);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].address, &*got[0].coin), (addr(1), "BTC"));
        assert_eq!((got[1].address, &*got[1].coin), (addr(2), "ETH"));
        assert!(got.iter().all(|s| s.time == 1_234));
        assert!((got[0].distance_pct - 2.0).abs() < 1e-9);
        assert!((got[0].mark_px - 100.0).abs() < 1e-9);
        assert!((got[0].liquidation_px - 98.0).abs() < 1e-9);
        assert_eq!(got[1].side, Side::Short);
        assert!((got[1].notional - 5_000.0).abs() < 1e-9);
        // Inclusive thresholds.
        assert_eq!(b.near_liq_snapshots(0, 2.0, 5_000.0).len(), 1);
        assert_eq!(b.near_liq_snapshots(0, 20.0, 0.0).len(), 4);
        assert!(b.near_liq_snapshots(0, f64::NAN, 0.0).is_empty());
        assert!(b.near_liq_snapshots(0, 5.0, f64::NAN).is_empty());
    }
}
