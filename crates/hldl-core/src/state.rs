//! Durable state: what survives a restart, and how it goes in and out of a
//! [`Store`].
//!
//! Persisted: liquidations, whale and large trades, flow buckets, 1-minute
//! bars, open-interest history, the whale registry, position changes,
//! near-liquidation snapshots, HLP delta history and flips, smart-money
//! rankings and history, Polymarket trades and leaders, and the newest
//! Hyperliquid liquidation. Not persisted (re-polled or rebuilt within
//! minutes): raw recent trades, mids, asset contexts, positions, HLP
//! strategies, predicted funding, wallet labels and feed health.

use serde::{Deserialize, Serialize};

use crate::{
    CohortNet, Coin, Exchange, HlpDeltaPoint, HlpFlip, Liquidation, Millis, NearLiqSnapshot,
    PolyTrade, PolyTrader, PositionChange, RingWindow, SmartRankings, Store, Tags, Timestamped,
    Trade, TraderStats, WhaleInfo,
    flow::CoinFlowBuckets,
    market::{CoinBars, CoinOiHistory},
    smart::SmartSampleRecord,
};

/// Items stamped further than this after the import time are dropped: a
/// clock that went backwards must not leave samples that block new ones.
pub const MAX_FUTURE_MS: Millis = 5 * 60_000;
/// Most smart and most dumb ranked wallets imported (each); the server ranks
/// at most this many.
pub const MAX_IMPORT_RANKED: usize = 1_000;
/// Most Polymarket leaders imported; the feed polls 100.
pub const MAX_IMPORT_POLY_LEADERS: usize = 1_000;

/// Version 1 of the persisted state. Every field defaults, so a file missing
/// a section still loads; unknown fields are ignored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StateV1 {
    pub liquidations: Vec<Liquidation>,
    pub last_hl_liquidation: Option<Liquidation>,
    pub whale_trades: Vec<Trade>,
    pub large_trades: Vec<Trade>,
    pub flow: Vec<CoinFlowBuckets>,
    pub bars: Vec<CoinBars>,
    pub oi: Vec<CoinOiHistory>,
    pub whales: Vec<WhaleInfo>,
    pub position_changes: Vec<PositionChange>,
    pub near_liq: Vec<NearLiqSnapshot>,
    pub hlp_history: Vec<HlpDeltaPoint>,
    pub hlp_flips: Vec<HlpFlip>,
    pub smart_rankings: Option<SmartRankings>,
    pub smart_history: Vec<SmartSampleRecord>,
    pub poly_trades: Vec<PolyTrade>,
    pub poly_leaders: Vec<PolyTrader>,
}

impl StateV1 {
    /// Number of records (a flow bucket, a bar, a sample, a trade ... each count one).
    #[must_use]
    pub fn item_count(&self) -> usize {
        self.liquidations.len()
            + usize::from(self.last_hl_liquidation.is_some())
            + self.whale_trades.len()
            + self.large_trades.len()
            + self.flow.iter().map(|c| c.buckets.len()).sum::<usize>()
            + self.bars.iter().map(|c| c.bars.len()).sum::<usize>()
            + self.oi.iter().map(|c| c.points.len()).sum::<usize>()
            + self.whales.len()
            + self.position_changes.len()
            + self.near_liq.len()
            + self.hlp_history.len()
            + self.hlp_flips.len()
            + self
                .smart_rankings
                .as_ref()
                .map_or(0, |r| r.smart.len() + r.dumb.len())
            + self.smart_history.len()
            + self.poly_trades.len()
            + self.poly_leaders.len()
    }
}

/// What [`Store::import_state`] took from a [`StateV1`], per store.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ImportReport {
    pub liquidations: usize,
    pub last_hl_liquidation: bool,
    pub whale_trades: usize,
    pub large_trades: usize,
    pub flow_buckets: usize,
    pub bars: usize,
    pub oi_points: usize,
    pub whales: usize,
    pub position_changes: usize,
    pub near_liq: usize,
    pub hlp_history: usize,
    pub hlp_flips: usize,
    /// Ranked wallets (smart plus dumb) when the rankings were applied.
    pub smart_rankings: usize,
    pub smart_history: usize,
    pub poly_trades: usize,
    pub poly_leaders: usize,
    /// Records skipped: expired, in the future, invalid, already present or over a cap.
    pub skipped: usize,
}

impl ImportReport {
    /// Records imported across all stores.
    #[must_use]
    pub fn total(&self) -> usize {
        self.liquidations
            + usize::from(self.last_hl_liquidation)
            + self.whale_trades
            + self.large_trades
            + self.flow_buckets
            + self.bars
            + self.oi_points
            + self.whales
            + self.position_changes
            + self.near_liq
            + self.hlp_history
            + self.hlp_flips
            + self.smart_rankings
            + self.smart_history
            + self.poly_trades
            + self.poly_leaders
    }
}

/// Records whose `f64` fields are all finite. JSON writes non-finite numbers
/// as `null`, which would make the whole file unreadable, so such records are
/// left out of an export.
trait Finite {
    fn finite(&self) -> bool;
}

fn all_finite(xs: &[f64]) -> bool {
    xs.iter().all(|x| x.is_finite())
}

impl Finite for Liquidation {
    fn finite(&self) -> bool {
        all_finite(&[self.px, self.sz, self.notional])
    }
}
impl Finite for Trade {
    fn finite(&self) -> bool {
        all_finite(&[self.px, self.sz, self.notional])
    }
}
impl Finite for PositionChange {
    fn finite(&self) -> bool {
        all_finite(&[self.size_before, self.size_after, self.delta_usd, self.px])
    }
}
impl Finite for NearLiqSnapshot {
    fn finite(&self) -> bool {
        all_finite(&[
            self.size,
            self.notional,
            self.entry_px,
            self.mark_px,
            self.liquidation_px,
            self.distance_pct,
        ])
    }
}
impl Finite for PolyTrade {
    fn finite(&self) -> bool {
        all_finite(&[self.price, self.size, self.usd])
    }
}
impl Finite for PolyTrader {
    fn finite(&self) -> bool {
        all_finite(&[self.pnl, self.volume])
    }
}
impl Finite for WhaleInfo {
    fn finite(&self) -> bool {
        self.volume_usd.is_finite()
    }
}
impl Finite for TraderStats {
    fn finite(&self) -> bool {
        all_finite(&[
            self.account_value,
            self.pnl_day,
            self.pnl_week,
            self.pnl_month,
            self.pnl_all_time,
            self.roi_day,
            self.roi_week,
            self.roi_month,
            self.roi_all_time,
            self.volume_month,
        ])
    }
}
impl Finite for CohortNet {
    fn finite(&self) -> bool {
        all_finite(&[self.long_usd, self.short_usd])
    }
}

fn finite_vec<T: Finite>(mut v: Vec<T>) -> Vec<T> {
    v.retain(Finite::finite);
    v
}

/// Ring contents under one short read lock, then filtered without it.
fn ring_vec<T: Timestamped + Clone + Finite>(ring: &parking_lot::RwLock<RingWindow<T>>) -> Vec<T> {
    let items = ring.read().to_vec();
    finite_vec(items)
}

/// Push `items` into `ring` after dropping those outside `[cutoff, max_time]`
/// and all but the newest `max_len`. `prep` (coin interning) runs only on
/// the items kept. Returns `(imported, skipped)`.
fn import_ring<T: Timestamped>(
    ring: &parking_lot::RwLock<RingWindow<T>>,
    mut items: Vec<T>,
    now: Millis,
    max_time: Millis,
    prep: impl FnMut(&mut T),
) -> (usize, usize) {
    let (retention_ms, max_len) = {
        let r = ring.read();
        (r.retention_ms(), r.max_len())
    };
    let cutoff = now.saturating_sub(retention_ms);
    let offered = items.len();
    items.retain(|x| (cutoff..=max_time).contains(&x.ts()));
    items.sort_by_key(Timestamped::ts);
    let excess = items.len().saturating_sub(max_len);
    items.drain(..excess);
    items.iter_mut().for_each(prep);
    let kept = items.len();
    let mut ring = ring.write();
    ring.extend(items);
    ring.prune(now);
    (kept, offered - kept)
}

/// Drop records outside `[now - retention - 1 min, max_time]` and coins left
/// empty, before their symbols are interned. The store's own import then
/// applies the exact window and validity. Returns the records dropped.
fn drop_expired<C, R>(
    coins: &mut Vec<C>,
    retention_ms: Millis,
    now: Millis,
    max_time: Millis,
    records: impl Fn(&mut C) -> &mut Vec<R>,
    time: impl Fn(&R) -> Millis,
) -> usize {
    let min = now.saturating_sub(retention_ms).saturating_sub(60_000);
    let mut dropped = 0;
    coins.retain_mut(|c| {
        let v = records(c);
        let before = v.len();
        v.retain(|r| (min..=max_time).contains(&time(r)));
        dropped += before - v.len();
        !v.is_empty()
    });
    dropped
}

impl Store {
    /// A copy of the durable state. Takes each lock once, only for the time
    /// of a clone, and never two at a time.
    #[must_use]
    pub fn export_state(&self) -> StateV1 {
        let liquidations = ring_vec(&self.liquidations);
        let last_hl_liquidation = self
            .last_hl_liquidation
            .read()
            .clone()
            .filter(Finite::finite);
        let whale_trades = ring_vec(&self.whale_trades);
        let large_trades = ring_vec(&self.large_trades);
        let flow = self.flow.read().export();
        let bars = self.bars.read().export();
        let oi = self.oi.read().export();
        let whales = finite_vec(self.whales.read().list());
        let position_changes = ring_vec(&self.position_changes);
        let near_liq = ring_vec(&self.near_liq);
        let (hlp_history, hlp_flips) = self.hlp.read().export();
        let (rankings, smart_history) = {
            let smart = self.smart.read();
            (smart.rankings().clone(), smart.export_history())
        };
        let smart_rankings = (rankings != SmartRankings::default()).then(|| SmartRankings {
            smart: finite_vec(rankings.smart),
            dumb: finite_vec(rankings.dumb),
            updated: rankings.updated,
        });
        let smart_history = smart_history
            .into_iter()
            .filter(|s| s.smart.values().chain(s.dumb.values()).all(Finite::finite))
            .collect();
        let poly_trades = ring_vec(&self.poly_trades);
        let poly_leaders = finite_vec(self.poly_leaders.read().clone());
        StateV1 {
            liquidations,
            last_hl_liquidation,
            whale_trades,
            large_trades,
            flow,
            bars,
            oi,
            whales,
            position_changes,
            near_liq,
            hlp_history,
            hlp_flips,
            smart_rankings,
            smart_history,
            poly_trades,
            poly_leaders,
        }
    }

    /// Merge a persisted state into the store through the normal bounded
    /// structures: retention (at `now`) and caps apply, items stamped more
    /// than [`MAX_FUTURE_MS`] after `now` are dropped, coin symbols are
    /// interned. Publishes no stream events. Meant for startup before the
    /// feeds run, and safe later: keyed stores keep live entries on conflict
    /// (flow buckets and bars add up), rings merge in time order. Importing
    /// the same state twice duplicates ring items and doubles flow sums.
    ///
    /// Rankings replace the current ones only when newer (or none are set),
    /// keep at most [`MAX_IMPORT_RANKED`] smart and dumb wallets each, and
    /// then retag the registry like [`Store::set_smart_rankings`]. Poly
    /// leaders (at most [`MAX_IMPORT_POLY_LEADERS`]) are set only when none
    /// are known. Wallets beyond the registry cap are not imported, pinned
    /// ones included. Coin symbols are interned only for records kept.
    /// Takes one lock at a time.
    pub fn import_state(&self, state: StateV1, now: Millis) -> ImportReport {
        let max_time = now.saturating_add(MAX_FUTURE_MS);
        let mut report = ImportReport::default();
        let StateV1 {
            liquidations,
            last_hl_liquidation,
            whale_trades,
            large_trades,
            mut flow,
            mut bars,
            mut oi,
            whales,
            position_changes,
            near_liq,
            mut hlp_history,
            hlp_flips,
            smart_rankings,
            mut smart_history,
            poly_trades,
            mut poly_leaders,
        } = state;
        let intern = |c: &mut Coin| *c = self.intern(c);
        // Expired, future and over-cap records are dropped before their coin
        // symbols are interned, so they leave nothing behind.

        let (n, s) = import_ring(&self.liquidations, liquidations, now, max_time, |l| {
            intern(&mut l.coin);
        });
        report.liquidations = n;
        report.skipped += s;

        if let Some(mut l) = last_hl_liquidation {
            let retention = self.cfg.liquidation_retention_ms;
            let fresh = l.exchange == Exchange::Hyperliquid
                && (now.saturating_sub(retention)..=max_time).contains(&l.time);
            let mut last = self.last_hl_liquidation.write();
            if fresh && last.as_ref().is_none_or(|x| l.time > x.time) {
                intern(&mut l.coin);
                *last = Some(l);
                report.last_hl_liquidation = true;
            } else {
                report.skipped += 1;
            }
        }

        let (n, s) = import_ring(&self.whale_trades, whale_trades, now, max_time, |t| {
            intern(&mut t.coin);
        });
        report.whale_trades = n;
        report.skipped += s;

        let (n, s) = import_ring(&self.large_trades, large_trades, now, max_time, |t| {
            intern(&mut t.coin);
        });
        report.large_trades = n;
        report.skipped += s;

        report.skipped += drop_expired(
            &mut flow,
            self.cfg.flow_retention_ms,
            now,
            max_time,
            |c| &mut c.buckets,
            |b| b.minute,
        );
        flow.iter_mut().for_each(|c| intern(&mut c.coin));
        let (n, s) = self.flow.write().import(flow, now, max_time);
        report.flow_buckets = n;
        report.skipped += s;

        report.skipped += drop_expired(
            &mut bars,
            self.cfg.bar_retention_ms,
            now,
            max_time,
            |c| &mut c.bars,
            |b| b.time,
        );
        bars.iter_mut().for_each(|c| intern(&mut c.coin));
        let (n, s) = self.bars.write().import(bars, now, max_time);
        report.bars = n;
        report.skipped += s;

        report.skipped += drop_expired(
            &mut oi,
            self.cfg.oi_retention_ms,
            now,
            max_time,
            |c| &mut c.points,
            |p| p.time,
        );
        oi.iter_mut().for_each(|c| intern(&mut c.coin));
        let (n, s) = self.oi.write().import(oi, now, max_time);
        report.oi_points = n;
        report.skipped += s;

        let (n, s) = self.whales.write().import(whales);
        report.whales = n;
        report.skipped += s;

        let (n, s) = import_ring(
            &self.position_changes,
            position_changes,
            now,
            max_time,
            |c| intern(&mut c.coin),
        );
        report.position_changes = n;
        report.skipped += s;

        let (n, s) = import_ring(&self.near_liq, near_liq, now, max_time, |c| {
            intern(&mut c.coin);
        });
        report.near_liq = n;
        report.skipped += s;

        let hlp_min = now.saturating_sub(self.cfg.hlp_retention_ms);
        let before = hlp_history.len();
        hlp_history.retain(|p| (hlp_min..=max_time).contains(&p.time));
        report.skipped += before - hlp_history.len();
        for p in &mut hlp_history {
            p.coins.iter_mut().for_each(|(c, _)| intern(c));
        }
        let (h, f, s) = self
            .hlp
            .write()
            .import(hlp_history, hlp_flips, now, max_time);
        report.hlp_history = h;
        report.hlp_flips = f;
        report.skipped += s;

        if let Some(mut r) = smart_rankings {
            for list in [&mut r.smart, &mut r.dumb] {
                let before = list.len();
                list.retain(Finite::finite);
                list.truncate(MAX_IMPORT_RANKED);
                report.skipped += before - list.len();
            }
            let newer = {
                let smart = self.smart.read();
                let cur = smart.rankings();
                *cur == SmartRankings::default() || r.updated > cur.updated
            };
            if newer {
                report.smart_rankings = r.smart.len() + r.dumb.len();
                let smart: Vec<_> = r.smart.iter().map(|t| t.address).collect();
                let dumb: Vec<_> = r.dumb.iter().map(|t| t.address).collect();
                {
                    let mut whales = self.whales.write();
                    whales.retag(Tags::SMART, &smart, now);
                    whales.retag(Tags::DUMB, &dumb, now);
                }
                self.smart.write().set_rankings(r);
            } else {
                report.skipped += r.smart.len() + r.dumb.len();
            }
        }

        let smart_min = now.saturating_sub(self.cfg.smart_retention_ms);
        let before = smart_history.len();
        smart_history.retain(|s| (smart_min..=max_time).contains(&s.time));
        report.skipped += before - smart_history.len();
        for s in &mut smart_history {
            for m in [&mut s.smart, &mut s.dumb] {
                *m = std::mem::take(m)
                    .into_iter()
                    .map(|(c, n)| (self.intern(&c), n))
                    .collect();
            }
        }
        let (n, s) = self
            .smart
            .write()
            .import_history(smart_history, now, max_time);
        report.smart_history = n;
        report.skipped += s;

        // Polymarket market names are not coin symbols and are not interned.
        let (n, s) = import_ring(&self.poly_trades, poly_trades, now, max_time, |_| {});
        report.poly_trades = n;
        report.skipped += s;

        let before = poly_leaders.len();
        poly_leaders.retain(Finite::finite);
        poly_leaders.truncate(MAX_IMPORT_POLY_LEADERS);
        report.skipped += before - poly_leaders.len();
        if !poly_leaders.is_empty() {
            let mut leaders = self.poly_leaders.write();
            if leaders.is_empty() {
                report.poly_leaders = poly_leaders.len();
                *leaders = poly_leaders;
            } else {
                report.skipped += poly_leaders.len();
            }
        }
        report
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{
        AccountSnapshot, Address, AssetCtx, HlpStrategy, Position, Side, StoreConfig, TradeSide,
    };

    const M: Millis = 60_000;
    const H: Millis = 60 * M;
    /// A minute-aligned "now".
    const T: Millis = 1_700_000_040_000;

    fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    fn cfg() -> StoreConfig {
        StoreConfig {
            whale_trade_usd: 1_000.0,
            large_trade_usd: 10_000.0,
            near_liq_min_usd: 0.0,
            ..StoreConfig::default()
        }
    }

    fn trade(coin: &str, notional: f64, time: Millis) -> Trade {
        Trade {
            coin: Coin::from(coin),
            side: TradeSide::Buy,
            px: 10.0,
            sz: notional / 10.0,
            notional,
            time,
            tid: u64::try_from(time).unwrap(),
            hash: Some("0xabc".into()),
            buyer: Some(addr(1)),
            seller: Some(addr(2)),
        }
    }

    fn liquidation(exchange: Exchange, time: Millis) -> Liquidation {
        Liquidation {
            exchange,
            coin: Coin::from("ETH"),
            side: Side::Long,
            px: 2_000.0,
            sz: 1.0,
            notional: 2_000.0,
            time,
            user: Some(addr(3)),
        }
    }

    fn position(owner: u8, size: f64, liq: f64) -> Position {
        Position {
            address: addr(owner),
            coin: Coin::from("BTC"),
            side: Side::Long,
            size,
            entry_px: 100.0,
            mark_px: Some(100.0),
            notional: size * 100.0,
            unrealized_pnl: 0.0,
            leverage: Some(10.0),
            liquidation_px: Some(liq),
            updated: 0,
        }
    }

    fn account(owner: u8, size: f64, updated: Millis) -> AccountSnapshot {
        AccountSnapshot {
            address: addr(owner),
            account_value: 1.0,
            total_notional: size * 100.0,
            positions: vec![position(owner, size, 95.0)],
            updated,
        }
    }

    fn stats(n: u8) -> TraderStats {
        TraderStats {
            address: addr(n),
            display_name: Some(format!("t{n}")),
            account_value: 1.0,
            pnl_day: 1.0,
            pnl_week: 1.0,
            pnl_month: 1.0,
            pnl_all_time: 1.0,
            roi_day: 0.1,
            roi_week: 0.1,
            roi_month: 0.1,
            roi_all_time: 0.1,
            volume_month: 1.0,
        }
    }

    fn stats_n(n: u32) -> TraderStats {
        let mut a = [0u8; 20];
        a[..4].copy_from_slice(&n.to_be_bytes());
        TraderStats {
            address: Address(a),
            ..stats(0)
        }
    }

    fn ctx(coin: &str, updated: Millis, oi: f64) -> AssetCtx {
        AssetCtx {
            coin: Coin::from(coin),
            dex: "".into(),
            mark_px: 10.0,
            mid_px: None,
            oracle_px: 10.0,
            funding: 0.0001,
            open_interest: oi / 10.0,
            open_interest_usd: oi,
            day_volume_usd: 0.0,
            prev_day_px: None,
            max_leverage: 10,
            updated,
        }
    }

    /// A store with data in every persisted section, all stamped in the hour before `T`.
    fn filled(cfg: StoreConfig) -> Store {
        let s = Store::new(cfg);
        s.set_mids([(Coin::from("BTC"), 100.0), (Coin::from("ETH"), 2_000.0)]);
        s.set_smart_rankings(SmartRankings {
            smart: vec![stats(1)],
            dumb: vec![stats(4)],
            updated: T - H,
        });
        for i in 0..5 {
            let t = T - 50 * M + i * M;
            s.ingest_trade(trade("BTC", 500.0, t));
            s.ingest_trade(trade("BTC", 5_000.0, t + 1));
            s.ingest_trade(trade("SOL", 50_000.0, t + 2));
            s.ingest_liquidation(liquidation(Exchange::Hyperliquid, t));
            s.ingest_liquidation(liquidation(Exchange::Binance, t + 3));
            s.set_asset_ctxs([ctx(
                "BTC",
                t,
                1_000.0 + 1.0 * f64::from(u8::try_from(i).unwrap()),
            )]);
            s.upsert_account(account(1, 1.0 + f64::from(u8::try_from(i).unwrap()), t));
            let side = if i % 2 == 0 { Side::Long } else { Side::Short };
            s.upsert_hlp_strategy(HlpStrategy {
                address: addr(9),
                name: None,
                account_value: 1.0,
                positions: vec![Position {
                    side,
                    ..position(9, 1.0, 50.0)
                }],
                updated: t,
            });
            s.minute_tick(t + 30_000);
            s.ingest_poly_trade(PolyTrade {
                wallet: "0xpoly".into(),
                name: Some("p".into()),
                market: "Will it?".into(),
                slug: None,
                outcome: "Yes".into(),
                side: TradeSide::Sell,
                price: 0.4,
                size: 100.0,
                usd: 40.0,
                time: t,
                tx: format!("0x{i}").into(),
            });
        }
        s.set_poly_leaders(vec![PolyTrader {
            wallet: "0xpoly".into(),
            name: None,
            pnl: 10.0,
            volume: 20.0,
            rank: 1,
        }]);
        s
    }

    fn assert_every_section_filled(st: &StateV1) {
        assert!(!st.liquidations.is_empty());
        assert!(st.last_hl_liquidation.is_some());
        assert!(!st.whale_trades.is_empty());
        assert!(!st.large_trades.is_empty());
        assert!(!st.flow.is_empty());
        assert!(!st.bars.is_empty());
        assert!(!st.oi.is_empty());
        assert!(!st.whales.is_empty());
        assert!(!st.position_changes.is_empty());
        assert!(!st.near_liq.is_empty());
        assert!(!st.hlp_history.is_empty());
        assert!(!st.hlp_flips.is_empty());
        assert!(st.smart_rankings.is_some());
        assert!(!st.smart_history.is_empty());
        assert!(!st.poly_trades.is_empty());
        assert!(!st.poly_leaders.is_empty());
    }

    #[test]
    fn round_trip_restores_every_section() {
        let src = filled(cfg());
        let st = src.export_state();
        assert_every_section_filled(&st);
        let json = serde_json::to_vec(&st).unwrap();
        let parsed: StateV1 = serde_json::from_slice(&json).unwrap();
        assert_eq!(parsed, st);

        let dst = Store::new(cfg());
        let report = dst.import_state(parsed, T);
        assert_eq!(dst.export_state(), st);
        assert_eq!(report.total(), st.item_count());
        assert_eq!(report.skipped, 0);
        assert_eq!(report.liquidations, 10);
        assert!(report.last_hl_liquidation);
        // Restored data answers queries like the original.
        assert_eq!(
            dst.flow.read().summary(crate::Window::H1, T, None),
            src.flow.read().summary(crate::Window::H1, T, None)
        );
        assert_eq!(
            dst.bars.read().bars("SOL", 5, 0, T, 100),
            src.bars.read().bars("SOL", 5, 0, T, 100)
        );
        assert_eq!(dst.hlp.read().flips(10), src.hlp.read().flips(10));
        assert!(dst.whales.read().tags_of(&addr(1)).contains(Tags::SMART));
        // Coins are interned on import.
        let liqs = dst.liquidations.read();
        let first = liqs.items().next().unwrap();
        assert!(std::sync::Arc::ptr_eq(&first.coin, &dst.intern("ETH")));
    }

    #[test]
    fn import_applies_retention_at_now() {
        let st = filled(cfg()).export_state();
        let n_liq = st.liquidations.len();
        let dst = Store::new(cfg());
        // Three days later: 7-day liquidations, Polymarket and HLP history stay;
        // 24-hour and 48-hour stores are empty.
        let report = dst.import_state(st, T + 72 * H);
        assert_eq!(report.liquidations, n_liq);
        assert_eq!(dst.liquidations.read().len(), n_liq);
        assert!(report.last_hl_liquidation);
        assert_eq!(report.poly_trades, 5);
        assert!(report.hlp_history > 0);
        assert_eq!(
            (
                report.whale_trades,
                report.large_trades,
                report.flow_buckets
            ),
            (0, 0, 0)
        );
        assert_eq!(
            (report.bars, report.oi_points, report.smart_history),
            (0, 0, 0)
        );
        assert_eq!((report.position_changes, report.near_liq), (0, 0));
        assert!(dst.whale_trades.read().is_empty());
        assert!(dst.bars.read().coins().is_empty());
        assert!(report.skipped > 0);
        // Eight days later the liquidations are gone too, including the newest HL one.
        let st = filled(cfg()).export_state();
        let late = Store::new(cfg());
        let report = late.import_state(st, T + 8 * 24 * H);
        assert_eq!(report.liquidations, 0);
        assert!(late.last_hl_liquidation.read().is_none());
    }

    #[test]
    fn import_respects_caps_and_keeps_pinned_wallets() {
        let st = filled(cfg()).export_state();
        let small = Store::new(StoreConfig {
            liquidation_max: 3,
            whale_trade_max: 2,
            poly_max: 1,
            near_liq_max: 1,
            position_change_max: 1,
            whale_registry_max: 1,
            ..cfg()
        });
        let report = small.import_state(st, T);
        assert_eq!(small.liquidations.read().len(), 3);
        assert_eq!(report.liquidations, 3);
        assert_eq!(small.whale_trades.read().len(), 2);
        assert_eq!(small.poly_trades.read().len(), 1);
        assert_eq!(small.near_liq.read().len(), 1);
        assert_eq!(small.position_changes.read().len(), 1);
        // The newest items survive the cap.
        let newest = small.liquidations.read().items().last().unwrap().time;
        assert_eq!(newest, T - 50 * M + 4 * M + 3);
        // The registry import keeps the cap; the imported rankings then tag
        // their SMART and DUMB wallets, as a live ranking update would.
        let whales = small.whales.read();
        assert!(whales.tags_of(&addr(1)).contains(Tags::SMART));
        assert!(whales.tags_of(&addr(4)).contains(Tags::DUMB));
        let unpinned = whales.list().iter().filter(|w| !w.pinned).count();
        assert!(unpinned <= 1);
    }

    #[test]
    fn oversized_or_expired_sections_are_capped_before_interning() {
        // Expired and future records under coin names never seen live.
        let mut liquidations: Vec<Liquidation> = (0..50)
            .map(|i| {
                let mut l = liquidation(Exchange::Binance, T - 30 * 24 * H);
                l.coin = format!("OLD{i}").into();
                l
            })
            .collect();
        let mut future = liquidation(Exchange::Binance, T + H);
        future.coin = "FUTURE".into();
        liquidations.push(future);
        let st = StateV1 {
            liquidations,
            bars: (0..50)
                .map(|i| CoinBars {
                    coin: format!("STALEBAR{i}").into(),
                    bars: Vec::new(),
                })
                .collect(),
            flow: (0..50)
                .map(|i| CoinFlowBuckets {
                    coin: format!("STALEFLOW{i}").into(),
                    buckets: vec![crate::flow::FlowBucketRecord {
                        minute: T - 30 * 24 * H,
                        buy_usd: 1.0,
                        sell_usd: 1.0,
                        buy_count: 1,
                        sell_count: 1,
                    }],
                })
                .collect(),
            // Rankings and leaders far past any cap.
            smart_rankings: Some(SmartRankings {
                smart: (0..3_000u32).map(stats_n).collect(),
                dumb: (0..1_500u32).map(|i| stats_n(10_000 + i)).collect(),
                updated: T,
            }),
            poly_leaders: (0..5_000u32)
                .map(|i| PolyTrader {
                    wallet: format!("0x{i:040x}").into(),
                    name: None,
                    pnl: 1.0,
                    volume: 1.0,
                    rank: i,
                })
                .collect(),
            ..StateV1::default()
        };
        let dst = Store::new(cfg());
        let report = dst.import_state(st, T);
        assert_eq!(report.liquidations, 0);
        for i in 0..50 {
            assert!(!dst.symbols.read().contains(format!("OLD{i}").as_str()));
            assert!(!dst.symbols.read().contains(format!("STALEBAR{i}").as_str()));
            assert!(
                !dst.symbols
                    .read()
                    .contains(format!("STALEFLOW{i}").as_str())
            );
        }
        assert!(!dst.symbols.read().contains("FUTURE"));
        let r = dst.smart.read().rankings().clone();
        assert_eq!(r.smart.len(), MAX_IMPORT_RANKED);
        assert_eq!(r.dumb.len(), MAX_IMPORT_RANKED);
        assert_eq!(report.smart_rankings, 2 * MAX_IMPORT_RANKED);
        assert_eq!(dst.poly_leaders.read().len(), MAX_IMPORT_POLY_LEADERS);
        assert_eq!(report.flow_buckets, 0);
        assert!(report.skipped >= 51 + 50 + 2_500 + 4_000);
    }

    #[test]
    fn import_drops_future_items_and_merges_with_live_data() {
        let st = filled(cfg()).export_state();
        // `now` one hour before the data: everything stamped after now + 5 min is dropped.
        let early = Store::new(cfg());
        let report = early.import_state(st.clone(), T - 2 * H);
        assert_eq!(
            report.total(),
            report.whales + report.smart_rankings + report.poly_leaders
        );
        assert!(early.liquidations.read().is_empty());

        // Live data already present: rings merge in order, newer live rankings win.
        let live = Store::new(cfg());
        live.ingest_liquidation(liquidation(Exchange::Hyperliquid, T - M));
        live.set_smart_rankings(SmartRankings {
            smart: vec![stats(7)],
            dumb: Vec::new(),
            updated: T,
        });
        let report = live.import_state(st, T);
        assert_eq!(report.smart_rankings, 0);
        assert!(live.smart.read().is_smart(&addr(7)));
        let times: Vec<Millis> = live.liquidations.read().items().map(|l| l.time).collect();
        assert_eq!(times.len(), 11);
        assert!(times.is_sorted());
        assert_eq!(
            live.last_hl_liquidation.read().as_ref().unwrap().time,
            T - M
        );
    }

    #[test]
    fn partial_and_unknown_fields_load() {
        let empty: StateV1 = serde_json::from_str("{}").unwrap();
        assert_eq!(empty, StateV1::default());
        assert_eq!(empty.item_count(), 0);
        let st = filled(cfg()).export_state();
        let one = serde_json::json!({
            "liquidations": st.liquidations,
            "from_the_future": [1, 2, 3],
        });
        let partial: StateV1 = serde_json::from_value(one).unwrap();
        assert_eq!(partial.liquidations, st.liquidations);
        assert!(partial.whales.is_empty());
        let dst = Store::new(cfg());
        assert_eq!(dst.import_state(partial, T).liquidations, 10);
    }

    #[test]
    fn non_finite_records_are_left_out_of_the_export() {
        let s = Store::new(cfg());
        let mut bad = liquidation(Exchange::Binance, T);
        bad.notional = f64::NAN;
        s.ingest_liquidation(bad);
        s.ingest_liquidation(liquidation(Exchange::Binance, T + 1));
        let st = s.export_state();
        assert_eq!(st.liquidations.len(), 1);
        let json = serde_json::to_string(&st).unwrap();
        assert!(serde_json::from_str::<StateV1>(&json).is_ok());
    }
}
