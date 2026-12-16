//! Smart and dumb money: leaderboard rankings and the aggregated positioning
//! of the ranked wallets over time.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::{Address, Coin, Millis, PositionBook, Side, Window};

/// Leaderboard statistics of one wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraderStats {
    pub address: Address,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    pub account_value: f64,
    pub pnl_day: f64,
    pub pnl_week: f64,
    pub pnl_month: f64,
    pub pnl_all_time: f64,
    pub roi_day: f64,
    pub roi_week: f64,
    pub roi_month: f64,
    pub roi_all_time: f64,
    pub volume_month: f64,
}

/// Top and bottom wallets by 30-day PnL.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SmartRankings {
    pub smart: Vec<TraderStats>,
    pub dumb: Vec<TraderStats>,
    pub updated: Millis,
}

/// Net positioning of one cohort in one coin at one minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CohortNet {
    pub long_usd: f64,
    pub short_usd: f64,
    pub long_wallets: u32,
    pub short_wallets: u32,
}

/// Change of smart-money positioning in one coin over a window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SmartSignal {
    pub coin: Coin,
    pub smart_net_usd: f64,
    pub smart_net_change_usd: f64,
    pub dumb_net_usd: f64,
    pub dumb_net_change_usd: f64,
    pub smart_long_wallets: u32,
    pub smart_short_wallets: u32,
    /// "accumulating" when smart net change > 0 and dumb net change <= 0,
    /// "distributing" when the reverse, else "mixed".
    pub signal: &'static str,
}

/// One per-minute cohort positioning sample in persisted form.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartSampleRecord {
    pub time: Millis,
    pub smart: HashMap<Coin, CohortNet>,
    pub dumb: HashMap<Coin, CohortNet>,
}

#[derive(Debug, Clone, PartialEq)]
struct Sample {
    time: Millis,
    smart: HashMap<Coin, CohortNet>,
    dumb: HashMap<Coin, CohortNet>,
}

/// Rankings plus per-minute cohort positioning history.
#[derive(Debug)]
pub struct SmartMoney {
    retention_ms: Millis,
    rankings: SmartRankings,
    history: VecDeque<Sample>,
}

impl SmartMoney {
    #[must_use]
    pub fn new(retention_ms: Millis) -> Self {
        Self {
            retention_ms,
            rankings: SmartRankings::default(),
            history: VecDeque::new(),
        }
    }
    pub fn set_rankings(&mut self, r: SmartRankings) {
        self.rankings = r;
    }
    #[must_use]
    pub fn rankings(&self) -> &SmartRankings {
        &self.rankings
    }
    /// Aggregate the current positions of ranked wallets found in `book` into
    /// one sample for the minute of `now` (at most one per minute; prune).
    ///
    /// A wallet listed twice in one cohort counts once; a wallet ranked in both
    /// cohorts is counted in each. A call for an earlier minute than the newest
    /// sample is ignored.
    pub fn sample(&mut self, now: Millis, book: &PositionBook) {
        let minute = now - now.rem_euclid(60_000);
        if self.history.back().is_some_and(|s| s.time > minute) {
            return;
        }
        let sample = Sample {
            time: minute,
            smart: Self::cohort(&self.rankings.smart, book),
            dumb: Self::cohort(&self.rankings.dumb, book),
        };
        if self.history.back().is_some_and(|s| s.time == minute) {
            self.history.pop_back();
        }
        self.history.push_back(sample);
        let cutoff = now.saturating_sub(self.retention_ms);
        while self.history.front().is_some_and(|s| s.time < cutoff) {
            self.history.pop_front();
        }
    }

    fn cohort(ranked: &[TraderStats], book: &PositionBook) -> HashMap<Coin, CohortNet> {
        let mut nets: HashMap<Coin, CohortNet> = HashMap::new();
        let mut seen: HashSet<Address> = HashSet::new();
        for trader in ranked {
            if !seen.insert(trader.address) {
                continue;
            }
            let Some(account) = book.account(&trader.address) else {
                continue;
            };
            for p in &account.positions {
                if !p.notional.is_finite() {
                    continue;
                }
                let net = nets.entry(Coin::clone(&p.coin)).or_default();
                match p.side {
                    Side::Long => {
                        net.long_usd += p.notional;
                        net.long_wallets += 1;
                    }
                    Side::Short => {
                        net.short_usd += p.notional;
                        net.short_wallets += 1;
                    }
                }
            }
        }
        nets
    }
    /// Per coin: current cohort nets (latest sample) and their change since the
    /// newest sample at or before `now - window`. Sorted by
    /// `|smart_net_change_usd|` descending. Empty with fewer than 2 samples.
    #[must_use]
    ///
    /// Also empty when no sample is old enough (nothing at or before the window
    /// start) or when the newest sample itself is at or before the window start.
    pub fn signals(&self, window: Window, now: Millis) -> Vec<SmartSignal> {
        let Some(latest) = self.history.back() else {
            return Vec::new();
        };
        let target = now.saturating_sub(window.as_ms());
        let idx = self.history.partition_point(|s| s.time <= target);
        let Some(base) = idx.checked_sub(1).and_then(|i| self.history.get(i)) else {
            return Vec::new();
        };
        if self.history.len() < 2 || base.time >= latest.time {
            return Vec::new();
        }
        let net = |m: &HashMap<Coin, CohortNet>, c: &Coin| {
            m.get(c).map_or(0.0, |n| n.long_usd - n.short_usd)
        };
        let coins: BTreeSet<&Coin> = latest
            .smart
            .keys()
            .chain(latest.dumb.keys())
            .chain(base.smart.keys())
            .chain(base.dumb.keys())
            .collect();
        let mut out: Vec<SmartSignal> = coins
            .into_iter()
            .map(|coin| {
                let smart_net = net(&latest.smart, coin);
                let dumb_net = net(&latest.dumb, coin);
                let smart_change = smart_net - net(&base.smart, coin);
                let dumb_change = dumb_net - net(&base.dumb, coin);
                let cohort = latest.smart.get(coin).copied().unwrap_or_default();
                let signal = if smart_change > 0.0 && dumb_change <= 0.0 {
                    "accumulating"
                } else if smart_change < 0.0 && dumb_change >= 0.0 {
                    "distributing"
                } else {
                    "mixed"
                };
                SmartSignal {
                    coin: Coin::clone(coin),
                    smart_net_usd: smart_net,
                    smart_net_change_usd: smart_change,
                    dumb_net_usd: dumb_net,
                    dumb_net_change_usd: dumb_change,
                    smart_long_wallets: cohort.long_wallets,
                    smart_short_wallets: cohort.short_wallets,
                    signal,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.smart_net_change_usd
                .abs()
                .total_cmp(&a.smart_net_change_usd.abs())
                .then_with(|| a.coin.cmp(&b.coin))
        });
        out
    }
    /// Positioning history, oldest first.
    #[must_use]
    pub fn export_history(&self) -> Vec<SmartSampleRecord> {
        let finite = |m: &HashMap<Coin, CohortNet>| {
            m.values()
                .all(|n| n.long_usd.is_finite() && n.short_usd.is_finite())
        };
        self.history
            .iter()
            .filter(|s| finite(&s.smart) && finite(&s.dumb))
            .map(|s| SmartSampleRecord {
                time: s.time,
                smart: s.smart.clone(),
                dumb: s.dumb.clone(),
            })
            .collect()
    }
    /// Merge persisted samples. A minute already present keeps its current
    /// sample. Samples outside retention at `now`, stamped after `max_time` or
    /// not aligned to a minute are skipped. Returns `(imported, skipped)`.
    pub fn import_history(
        &mut self,
        mut samples: Vec<SmartSampleRecord>,
        now: Millis,
        max_time: Millis,
    ) -> (usize, usize) {
        let cutoff = now.saturating_sub(self.retention_ms);
        if !samples.is_sorted_by_key(|s| s.time) {
            samples.sort_by_key(|s| s.time);
        }
        let (mut imported, mut skipped) = (0, 0);
        for s in samples {
            if s.time < cutoff || s.time > max_time || s.time.rem_euclid(60_000) != 0 {
                skipped += 1;
                continue;
            }
            let idx = self.history.partition_point(|x| x.time < s.time);
            if self.history.get(idx).is_some_and(|x| x.time == s.time) {
                skipped += 1;
                continue;
            }
            self.history.insert(
                idx,
                Sample {
                    time: s.time,
                    smart: s.smart,
                    dumb: s.dumb,
                },
            );
            imported += 1;
        }
        (imported, skipped)
    }
    #[must_use]
    pub fn is_smart(&self, addr: &Address) -> bool {
        self.rankings.smart.iter().any(|t| &t.address == addr)
    }
    #[must_use]
    pub fn is_dumb(&self, addr: &Address) -> bool {
        self.rankings.dumb.iter().any(|t| &t.address == addr)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{AccountSnapshot, Position};

    const M: Millis = 60_000;

    fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    fn trader(n: u8) -> TraderStats {
        TraderStats {
            address: addr(n),
            display_name: None,
            account_value: 0.0,
            pnl_day: 0.0,
            pnl_week: 0.0,
            pnl_month: 0.0,
            pnl_all_time: 0.0,
            roi_day: 0.0,
            roi_week: 0.0,
            roi_month: 0.0,
            roi_all_time: 0.0,
            volume_month: 0.0,
        }
    }

    fn rankings(smart: &[u8], dumb: &[u8]) -> SmartRankings {
        SmartRankings {
            smart: smart.iter().map(|n| trader(*n)).collect(),
            dumb: dumb.iter().map(|n| trader(*n)).collect(),
            updated: 0,
        }
    }

    fn pos(owner: u8, coin: &str, side: Side, notional: f64) -> Position {
        Position {
            address: addr(owner),
            coin: Coin::from(coin),
            side,
            size: 1.0,
            entry_px: 1.0,
            mark_px: Some(1.0),
            notional,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: None,
            updated: 0,
        }
    }

    fn put(book: &mut PositionBook, owner: u8, positions: Vec<Position>) {
        book.upsert(AccountSnapshot {
            address: addr(owner),
            account_value: 0.0,
            total_notional: 0.0,
            positions,
            updated: 0,
        });
    }

    fn net(long: f64, short: f64, lw: u32, sw: u32) -> CohortNet {
        CohortNet {
            long_usd: long,
            short_usd: short,
            long_wallets: lw,
            short_wallets: sw,
        }
    }

    #[test]
    fn history_export_import_round_trip_feeds_signals() {
        let mut s = SmartMoney::new(60 * M);
        s.set_rankings(rankings(&[1], &[2]));
        let mut book = PositionBook::new();
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 100.0)]);
        s.sample(10 * M, &book);
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 300.0)]);
        s.sample(15 * M, &book);
        let exported = s.export_history();
        assert_eq!(exported.len(), 2);
        let json = serde_json::to_string(&exported).unwrap();
        let back: Vec<SmartSampleRecord> = serde_json::from_str(&json).unwrap();
        assert_eq!(back, exported);

        let mut r = SmartMoney::new(60 * M);
        assert_eq!(r.import_history(back.clone(), 15 * M, 15 * M), (2, 0));
        assert_eq!(r.signals(Window::M5, 15 * M), s.signals(Window::M5, 15 * M));
        assert_eq!(r.import_history(back.clone(), 15 * M, 15 * M), (0, 2));
        let mut bounded = SmartMoney::new(2 * M);
        assert_eq!(bounded.import_history(back, 15 * M, 14 * M), (0, 2));
    }

    #[test]
    fn rankings_and_membership() {
        let mut s = SmartMoney::new(M);
        assert!(s.rankings().smart.is_empty());
        s.set_rankings(rankings(&[1], &[2]));
        assert!(s.is_smart(&addr(1)) && !s.is_smart(&addr(2)));
        assert!(s.is_dumb(&addr(2)) && !s.is_dumb(&addr(1)));
    }

    #[test]
    fn sample_aggregates_cohorts_per_coin() {
        let mut book = PositionBook::new();
        put(
            &mut book,
            1,
            vec![
                pos(1, "BTC", Side::Long, 100.0),
                pos(1, "ETH", Side::Short, 40.0),
            ],
        );
        put(&mut book, 2, vec![pos(2, "BTC", Side::Long, 50.0)]);
        put(&mut book, 3, vec![pos(3, "BTC", Side::Short, 70.0)]);
        put(&mut book, 4, vec![pos(4, "BTC", Side::Long, 999.0)]); // not ranked
        let mut s = SmartMoney::new(100 * M);
        // 9 is ranked but has no account; 1 is listed twice; 3 is ranked as dumb only.
        s.set_rankings(rankings(&[1, 2, 9, 1], &[3, 1]));
        s.sample(5 * M + 1, &book);
        assert_eq!(s.history.len(), 1);
        let sample = &s.history[0];
        assert_eq!(sample.time, 5 * M);
        assert_eq!(sample.smart["BTC"], net(150.0, 0.0, 2, 0));
        assert_eq!(sample.smart["ETH"], net(0.0, 40.0, 0, 1));
        assert_eq!(sample.dumb["BTC"], net(100.0, 70.0, 1, 1));
        assert_eq!(
            sample.dumb["ETH"],
            net(0.0, 40.0, 0, 1),
            "wallet 1 is in both cohorts"
        );
    }

    #[test]
    fn sample_replaces_same_minute_ignores_older_and_prunes() {
        let mut book = PositionBook::new();
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 1.0)]);
        let mut s = SmartMoney::new(3 * M);
        s.set_rankings(rankings(&[1], &[]));
        s.sample(10 * M, &book);
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 2.0)]);
        s.sample(10 * M + 30_000, &book);
        assert_eq!(s.history.len(), 1);
        assert!((s.history[0].smart["BTC"].long_usd - 2.0).abs() < 1e-9);
        s.sample(5 * M, &book);
        assert_eq!(s.history.len(), 1, "older minute ignored");
        for i in 11..16 {
            s.sample(i * M, &book);
        }
        let times: Vec<Millis> = s.history.iter().map(|x| x.time).collect();
        assert_eq!(times, [12 * M, 13 * M, 14 * M, 15 * M]);
    }

    fn two_samples() -> SmartMoney {
        let mut s = SmartMoney::new(1_000 * M);
        s.set_rankings(rankings(&[1], &[2]));
        let mut book = PositionBook::new();
        // t=0: smart long BTC 100; dumb short BTC 50 and long SOL 10.
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 100.0)]);
        put(
            &mut book,
            2,
            vec![
                pos(2, "BTC", Side::Short, 50.0),
                pos(2, "SOL", Side::Long, 10.0),
            ],
        );
        s.sample(0, &book);
        // t=10m: smart adds BTC and opens ETH; dumb closes SOL and covers BTC.
        put(
            &mut book,
            1,
            vec![
                pos(1, "BTC", Side::Long, 300.0),
                pos(1, "ETH", Side::Long, 20.0),
            ],
        );
        put(&mut book, 2, vec![pos(2, "BTC", Side::Short, 10.0)]);
        s.sample(10 * M, &book);
        s
    }

    #[test]
    fn signals_compare_latest_with_base_sample() {
        let s = two_samples();
        let sig = s.signals(Window::M10, 10 * M);
        let coins: Vec<String> = sig.iter().map(|x| x.coin.to_string()).collect();
        assert_eq!(
            coins,
            ["BTC", "ETH", "SOL"],
            "sorted by |smart change| then coin"
        );
        let btc = &sig[0];
        assert!((btc.smart_net_usd - 300.0).abs() < 1e-9);
        assert!((btc.smart_net_change_usd - 200.0).abs() < 1e-9);
        assert!((btc.dumb_net_usd + 10.0).abs() < 1e-9);
        assert!((btc.dumb_net_change_usd - 40.0).abs() < 1e-9);
        assert_eq!((btc.smart_long_wallets, btc.smart_short_wallets), (1, 0));
        assert_eq!(btc.signal, "mixed", "both cohorts increased net");
        let eth = &sig[1];
        assert_eq!(eth.smart_net_change_usd, 20.0);
        assert_eq!(eth.dumb_net_change_usd, 0.0);
        assert_eq!(eth.signal, "accumulating", "missing base counts as zero");
        let sol = &sig[2];
        assert_eq!((sol.smart_net_usd, sol.smart_net_change_usd), (0.0, 0.0));
        assert_eq!((sol.dumb_net_usd, sol.dumb_net_change_usd), (0.0, -10.0));
        assert_eq!(sol.signal, "mixed", "smart unchanged");
    }

    #[test]
    fn signal_labels_follow_smart_and_dumb_changes() {
        let mut s = SmartMoney::new(1_000 * M);
        s.set_rankings(rankings(&[1], &[2]));
        let mut book = PositionBook::new();
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 100.0)]);
        put(&mut book, 2, vec![pos(2, "BTC", Side::Long, 100.0)]);
        s.sample(0, &book);
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 10.0)]);
        put(&mut book, 2, vec![pos(2, "BTC", Side::Long, 100.0)]);
        s.sample(5 * M, &book);
        let sig = s.signals(Window::M5, 5 * M);
        assert_eq!(sig[0].signal, "distributing", "smart down, dumb flat");
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 500.0)]);
        put(&mut book, 2, vec![pos(2, "BTC", Side::Long, 300.0)]);
        s.sample(10 * M, &book);
        let sig = s.signals(Window::M5, 10 * M);
        assert_eq!(sig[0].signal, "mixed", "both up");
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 900.0)]);
        put(&mut book, 2, vec![pos(2, "BTC", Side::Long, 100.0)]);
        s.sample(15 * M, &book);
        let sig = s.signals(Window::M5, 15 * M);
        assert_eq!(sig[0].signal, "accumulating", "smart up, dumb down");
    }

    #[test]
    fn signals_empty_without_two_samples_or_old_enough_base() {
        let mut s = SmartMoney::new(1_000 * M);
        assert!(s.signals(Window::M5, 0).is_empty());
        let mut book = PositionBook::new();
        s.set_rankings(rankings(&[1], &[]));
        put(&mut book, 1, vec![pos(1, "BTC", Side::Long, 1.0)]);
        s.sample(0, &book);
        assert!(s.signals(Window::M5, 5 * M).is_empty(), "one sample");
        s.sample(M, &book);
        assert!(
            s.signals(Window::H1, M).is_empty(),
            "no sample at or before window start"
        );
        assert!(
            s.signals(Window::M5, 100 * M).is_empty(),
            "latest is itself the base"
        );
        assert_eq!(
            s.signals(Window::M5, 5 * M).len(),
            1,
            "base is the newest sample <= now - window"
        );
    }
}
