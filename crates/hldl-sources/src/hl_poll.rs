//! Hyperliquid REST pollers: market context for every dex, whale wallet
//! snapshots, and Hyperliquid liquidation detection.
//!
//! # Liquidations on Hyperliquid
//!
//! Per <https://hyperliquid.gitbook.io/hyperliquid-docs/trading/liquidations>
//! a liquidation first sends market orders to the book (anyone can be the
//! counterparty); if that fails, the backstop liquidator vault (an HLP
//! component) takes over the position. The public `trades` stream carries no
//! liquidation flag. What is observable:
//!
//! - Fills (`userFills` / `userFillsByTime`) carry an optional
//!   `liquidation: {liquidatedUser, markPx, method}` object
//!   (<https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions>,
//!   `WsFill`). Live samples show it on the liquidated account's fills and on
//!   the counterparty's fills.
//!
//! Detection here, without any private data:
//!
//! 1. Backstop liquidations: every [`VAULT_POLL_EVERY`] we read the fills of
//!    the HLP liquidator vault [`LIQUIDATOR_VAULT`] (a child of the HLP vault
//!    per `vaultDetails`; live fills show `method: "backstop"`). Every
//!    backstop liquidation has this vault as counterparty, so all of them
//!    are seen, with the liquidated wallet.
//! 2. Tracked wallets: when a wallet's position was within
//!    [`NEAR_LIQ_PCT`] % of its liquidation price at the previous snapshot
//!    and has shrunk or disappeared at the next, we fetch that wallet's fills
//!    since the previous snapshot and record those flagged as its
//!    liquidation.
//!
//! Missed: market (book) liquidations of wallets we do not track, and
//! tracked wallets that were not near liquidation at their last snapshot
//! (e.g. a gap move within one poll interval). HIP-3 positions are part of a
//! snapshot only for wallets seen trading HIP-3 coins (see [`crate::hip3`]).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use hldl_core::{AccountSnapshot, Address, Coin, Millis, Side, Store};
use tokio::sync::watch;

use crate::{
    SourceError,
    backoff::Backoff,
    hip3::{Hip3Wallets, merge_snapshots},
    hl_ws::{Universe, UniverseRx},
    info::InfoClient,
    parse::{Fill, liquidation_from_fill, parse_clearinghouse},
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) const FEED_CTX: &str = "hyperliquid_ctx";
pub(crate) const FEED_WHALES: &str = "hyperliquid_whales";

/// HLP liquidator vault (backstop counterparty).
pub(crate) const LIQUIDATOR_VAULT: &str = "0x2ed5c4484ea3ff8b57d5f2fb152a40d9f2b68308";
pub(crate) const VAULT_POLL_EVERY: Duration = Duration::from_secs(30);
/// A position this close to its liquidation price (in % of mark) is watched.
pub(crate) const NEAR_LIQ_PCT: f64 = 10.0;

// Intervals are sized so that this poller, the HLP poller and the funding
// poller fit the `market_ctx` budget together (see `crate::BudgetSplit`).
pub(crate) const MAIN_EVERY: Duration = Duration::from_secs(15);
pub(crate) const HIP3_EVERY: Duration = Duration::from_secs(120);
/// Dexes with no active coin change rarely.
pub(crate) const IDLE_DEX_EVERY: Duration = Duration::from_secs(600);
pub(crate) const DEXES_EVERY: Duration = Duration::from_secs(600);
pub(crate) const TICK: Duration = Duration::from_secs(1);
/// Failures in a row before a polling feed is reported as disconnected.
const FAILS_TO_DISCONNECT: u32 = 3;
const SNAPSHOT_WEIGHT: u32 = crate::info::W_LIGHT;
/// Weight kept free each tick for the vault fills poll.
const VAULT_RESERVE: u32 = 25;
const MAX_SNAPSHOTS_PER_TICK: usize = 8;
const SNAPSHOT_CONCURRENCY: usize = 4;
const SEEN_FILLS_MAX: usize = 20_000;
const PREV_MAX: usize = 20_000;

/// Tracks connected/disconnected for a polling feed.
#[derive(Debug)]
pub(crate) struct PollHealth {
    feed: &'static str,
    pub(crate) healthy: bool,
    fails: u32,
}

impl PollHealth {
    pub(crate) fn new(feed: &'static str) -> Self {
        Self {
            feed,
            healthy: false,
            fails: 0,
        }
    }
    pub(crate) fn ok(&mut self, store: &Store) {
        self.fails = 0;
        if !self.healthy {
            self.healthy = true;
            store.feeds.connected(self.feed);
        }
        store.feeds.message(self.feed, hldl_core::now_ms());
    }
    pub(crate) fn fail(&mut self, store: &Store, err: &SourceError) {
        store.feeds.error(self.feed, &err.to_string());
        self.fails = self.fails.saturating_add(1);
        if self.healthy && self.fails >= FAILS_TO_DISCONNECT {
            self.healthy = false;
            store.feeds.disconnected(self.feed);
        }
    }
}

// ------------------------------------------------------------- market context

/// What to fetch next.
#[derive(Debug, PartialEq, Eq)]
enum CtxJob {
    Dexes,
    Dex(String),
}

#[derive(Debug)]
struct CtxSchedule {
    next_dexes: Instant,
    /// Next due time per dex (`""` = main).
    next: HashMap<String, Instant>,
}

impl CtxSchedule {
    fn new(now: Instant) -> Self {
        let mut next = HashMap::new();
        next.insert(String::new(), now);
        Self {
            next_dexes: now,
            next,
        }
    }

    /// Main dex first, then the dex list, then the most overdue HIP-3 dex.
    fn pick(&self, now: Instant) -> Option<CtxJob> {
        if self.next.get("").is_some_and(|t| *t <= now) {
            return Some(CtxJob::Dex(String::new()));
        }
        if self.next_dexes <= now {
            return Some(CtxJob::Dexes);
        }
        self.next
            .iter()
            .filter(|(d, t)| !d.is_empty() && **t <= now)
            .min_by_key(|(_, t)| **t)
            .map(|(d, _)| CtxJob::Dex(d.clone()))
    }

    fn set_dexes(&mut self, dexes: &[String], now: Instant) {
        self.next.retain(|d, _| d.is_empty() || dexes.contains(d));
        for d in dexes {
            self.next.entry(d.clone()).or_insert(now);
        }
    }

    fn done(&mut self, dex: &str, active: bool, now: Instant) {
        let every = if dex.is_empty() {
            MAIN_EVERY
        } else if active {
            HIP3_EVERY
        } else {
            IDLE_DEX_EVERY
        };
        if let Some(t) = self.next.get_mut(dex) {
            *t = now + every;
        }
    }

    fn retry_later(&mut self, job: &CtxJob, now: Instant, delay: Duration) {
        match job {
            CtxJob::Dexes => self.next_dexes = now + delay,
            CtxJob::Dex(d) => {
                if let Some(t) = self.next.get_mut(d) {
                    *t = now + delay;
                }
            }
        }
    }
}

/// Poll `metaAndAssetCtxs` for every dex and publish the coin universe.
/// One request per second at most; the client's budget is the hard limit.
pub(crate) async fn run_market_ctx(
    store: Arc<Store>,
    info: Arc<InfoClient>,
    universe_tx: watch::Sender<Arc<Universe>>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut sched = CtxSchedule::new(Instant::now());
    let mut universe = Universe::default();
    universe.dexes.insert(String::new(), Default::default());
    let mut health = PollHealth::new(FEED_CTX);
    let mut backoff = Backoff::new();
    let mut healthy_since = Instant::now();
    loop {
        if sleep_or_shutdown(TICK, &mut shutdown).await {
            return;
        }
        let now = Instant::now();
        let Some(job) = sched.pick(now) else { continue };
        let result = tokio::select! {
            r = ctx_job(&store, &info, &job, &mut universe, &mut sched) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        match result {
            Ok(()) => {
                if !health.healthy {
                    healthy_since = Instant::now();
                }
                health.ok(&store);
                backoff.reset();
                universe_tx.send_if_modified(|cur| {
                    if **cur == universe {
                        false
                    } else {
                        *cur = Arc::new(universe.clone());
                        true
                    }
                });
            }
            Err(SourceError::BudgetExhausted) => {
                // Not an upstream fault; try again on a later tick.
                sched.retry_later(&job, Instant::now(), Duration::from_secs(2));
            }
            Err(e) => {
                tracing::debug!(feed = FEED_CTX, error = %e, "market context poll failed");
                health.fail(&store, &e);
                let delay = backoff.next_delay(healthy_since.elapsed());
                sched.retry_later(&job, Instant::now(), delay);
            }
        }
    }
}

async fn ctx_job(
    store: &Store,
    info: &InfoClient,
    job: &CtxJob,
    universe: &mut Universe,
    sched: &mut CtxSchedule,
) -> Result<(), SourceError> {
    match job {
        CtxJob::Dexes => {
            let dexes = info.perp_dexs().await?;
            let now = Instant::now();
            sched.set_dexes(&dexes, now);
            sched.next_dexes = now + DEXES_EVERY;
            universe
                .dexes
                .retain(|d, _| d.is_empty() || dexes.contains(d));
            for d in dexes {
                universe.dexes.entry(d).or_default();
            }
            Ok(())
        }
        CtxJob::Dex(dex) => {
            let ctxs = info.asset_ctxs(dex).await?;
            let coins = ctxs.iter().map(|c| c.coin.to_string()).collect();
            let active = !ctxs.is_empty();
            store.set_asset_ctxs(ctxs.into_iter().map(|mut c| {
                c.coin = store.intern(&c.coin);
                c
            }));
            universe.dexes.insert(dex.clone(), coins);
            sched.done(dex, active, Instant::now());
            Ok(())
        }
    }
}

// ------------------------------------------------------------- whales

/// Bounded set of recently seen keys (insertion order eviction).
#[derive(Debug)]
pub(crate) struct RecentKeys<K> {
    max: usize,
    order: VecDeque<K>,
    set: HashSet<K>,
}

impl<K: std::hash::Hash + Eq + Clone> RecentKeys<K> {
    pub(crate) fn new(max: usize) -> Self {
        Self {
            max: max.max(1),
            order: VecDeque::new(),
            set: HashSet::new(),
        }
    }

    /// `true` if the key was new.
    pub(crate) fn insert(&mut self, k: K) -> bool {
        if self.set.contains(&k) {
            return false;
        }
        if self.order.len() >= self.max {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        self.order.push_back(k.clone());
        self.set.insert(k);
        true
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.order.len()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct PrevPos {
    coin: Coin,
    side: Side,
    size: f64,
    near_liq: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct PrevAccount {
    updated: Millis,
    positions: Vec<PrevPos>,
}

fn near_liquidation(mark: Option<f64>, liq: Option<f64>) -> bool {
    match (mark, liq) {
        (Some(m), Some(l)) if m > 0.0 && l > 0.0 => ((m - l).abs() / m) * 100.0 <= NEAR_LIQ_PCT,
        _ => false,
    }
}

fn summarize(s: &AccountSnapshot) -> PrevAccount {
    PrevAccount {
        updated: s.updated,
        positions: s
            .positions
            .iter()
            .map(|p| PrevPos {
                coin: p.coin.clone(),
                side: p.side,
                size: p.size,
                near_liq: near_liquidation(p.mark_px, p.liquidation_px),
            })
            .collect(),
    }
}

/// `true` if a position that was near liquidation shrank or vanished.
fn liquidation_suspected(prev: &PrevAccount, now: &AccountSnapshot) -> bool {
    prev.positions.iter().filter(|p| p.near_liq).any(|p| {
        let cur = now
            .positions
            .iter()
            .find(|c| c.coin == p.coin && c.side == p.side)
            .map_or(0.0, |c| c.size);
        cur < p.size * 0.99
    })
}

#[derive(Debug)]
struct LiqDetector {
    vault: Option<Address>,
    vault_cursor: Option<Millis>,
    next_vault: Instant,
    seen: RecentKeys<(Arc<str>, u64)>,
    prev: HashMap<Address, PrevAccount>,
}

impl LiqDetector {
    fn new() -> Self {
        Self {
            vault: crate::parse::parse_address(LIQUIDATOR_VAULT),
            vault_cursor: None,
            next_vault: Instant::now(),
            seen: RecentKeys::new(SEEN_FILLS_MAX),
            prev: HashMap::new(),
        }
    }

    /// Ingest liquidation fills of `owner`; returns how many were new.
    /// With `only_self`, only fills where `owner` was the liquidated account count.
    fn ingest(&mut self, store: &Store, owner: Address, fills: &[Fill], only_self: bool) -> usize {
        let mut n = 0;
        for f in fills {
            let Some(l) = liquidation_from_fill(owner, f, &mut |s| store.intern(s)) else {
                continue;
            };
            if only_self && l.user != Some(owner) {
                continue;
            }
            if self.seen.insert((l.coin.clone(), f.fill.tid)) {
                store.ingest_liquidation(l);
                n += 1;
            }
        }
        n
    }

    async fn poll_vault(&mut self, store: &Store, info: &InfoClient) -> Result<(), SourceError> {
        let Some(vault) = self.vault else {
            return Ok(());
        };
        let now = hldl_core::now_ms();
        let start = self.vault_cursor.unwrap_or(now - 5 * 60_000);
        let fills = info.fills_by_time(vault, start, None).await?;
        if let Some(max_t) = fills.iter().map(|f| f.fill.time).max() {
            // Inclusive start: the boundary fill comes again and is deduplicated.
            self.vault_cursor = Some(max_t);
        } else if self.vault_cursor.is_none() {
            self.vault_cursor = Some(start);
        }
        let n = self.ingest(store, vault, &fills, false);
        if n > 0 {
            tracing::debug!(count = n, "backstop liquidations");
        }
        Ok(())
    }

    fn observe(&mut self, snap: &AccountSnapshot) -> Option<Millis> {
        let suspect = self
            .prev
            .get(&snap.address)
            .filter(|p| liquidation_suspected(p, snap))
            .map(|p| p.updated);
        if snap.positions.is_empty() {
            self.prev.remove(&snap.address);
        } else {
            if self.prev.len() >= PREV_MAX && !self.prev.contains_key(&snap.address) {
                self.prev.clear();
            }
            self.prev.insert(snap.address, summarize(snap));
        }
        suspect
    }
}

/// One wallet snapshot to take: the wallet and the HIP-3 dexes to merge in.
type SnapshotJob = (Address, Vec<Arc<str>>);

/// Weight of one wallet snapshot: the main dex plus one call per HIP-3 dex.
fn snapshot_weight(dexes: usize) -> u32 {
    SNAPSHOT_WEIGHT.saturating_mul(u32::try_from(dexes.saturating_add(1)).unwrap_or(u32::MAX))
}

/// Snapshots to take this tick: the due wallets in priority order while their
/// weight fits `remaining` minus the vault reserve, at most
/// [`MAX_SNAPSHOTS_PER_TICK`]. Stops at the first wallet that does not fit so
/// that a heavy wallet is not starved by lighter ones behind it.
fn plan_snapshots(due: Vec<SnapshotJob>, remaining: u32) -> Vec<SnapshotJob> {
    let mut usable = remaining.saturating_sub(VAULT_RESERVE);
    let mut out = Vec::new();
    for (addr, dexes) in due.into_iter().take(MAX_SNAPSHOTS_PER_TICK) {
        let w = snapshot_weight(dexes.len());
        if w > usable {
            break;
        }
        usable -= w;
        out.push((addr, dexes));
    }
    out
}

/// HIP-3 dexes to merge for `addr`: those it traded that still exist.
fn hip3_dexes(
    hip3: Option<&Hip3Wallets>,
    known: &HashSet<String>,
    addr: &Address,
) -> Vec<Arc<str>> {
    hip3.map(|h| {
        h.dexes_of(addr)
            .into_iter()
            .filter(|d| known.contains(&**d))
            .collect()
    })
    .unwrap_or_default()
}

/// Main-dex snapshot merged with the snapshot of every dex in `dexes`. Any
/// failed call fails the whole snapshot: a partial one would look like closed
/// positions.
async fn wallet_snapshot(
    info: &InfoClient,
    addr: Address,
    dexes: Vec<Arc<str>>,
) -> Result<AccountSnapshot, SourceError> {
    let main = info.account_snapshot(addr).await?;
    let mut extra = Vec::with_capacity(dexes.len());
    for dex in dexes {
        let raw = info.clearinghouse_state(addr, &dex).await?;
        let s = parse_clearinghouse(&raw, addr, hldl_core::now_ms()).ok_or(SourceError::Decode)?;
        extra.push((dex, s));
    }
    Ok(merge_snapshots(main, extra))
}

/// What the whale poller needs besides the store and its client.
#[derive(Debug)]
pub(crate) struct WhaleOptions {
    pub(crate) watchlist: Vec<Address>,
    pub(crate) min_interval_ms: Millis,
    /// HIP-3 traders; `None` = main-dex snapshots only.
    pub(crate) hip3: Option<Arc<Hip3Wallets>>,
    /// Current dexes (HIP-3 dexes not listed here are never queried).
    pub(crate) universe: UniverseRx,
}

/// Poll tracked wallets and detect Hyperliquid liquidations.
pub(crate) async fn run_whales(
    store: Arc<Store>,
    info: Arc<InfoClient>,
    opts: WhaleOptions,
    mut shutdown: watch::Receiver<bool>,
) {
    let WhaleOptions {
        watchlist,
        min_interval_ms,
        hip3,
        universe,
    } = opts;
    {
        let now = hldl_core::now_ms();
        let mut whales = store.whales.write();
        for a in &watchlist {
            whales.pin(*a, now);
        }
    }
    let mut det = LiqDetector::new();
    let mut health = PollHealth::new(FEED_WHALES);
    let mut backoff = Backoff::new();
    let mut healthy_since = Instant::now();
    let mut pause_until = Instant::now();
    loop {
        if sleep_or_shutdown(TICK, &mut shutdown).await {
            return;
        }
        if Instant::now() < pause_until {
            continue;
        }
        let known: HashSet<String> = universe
            .borrow()
            .dexes
            .keys()
            .filter(|d| !d.is_empty())
            .cloned()
            .collect();
        let ctx = RoundCtx {
            min_interval_ms,
            hip3: hip3.as_deref(),
            known_dexes: &known,
        };
        let round = tokio::select! {
            r = whale_round(&store, &info, &mut det, &ctx) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        match round {
            Round::Idle => {}
            Round::Ok => {
                if !health.healthy {
                    healthy_since = Instant::now();
                }
                health.ok(&store);
                backoff.reset();
            }
            Round::Budget => {
                pause_until = Instant::now() + Duration::from_secs(5);
            }
            Round::Failed(e) => {
                health.fail(&store, &e);
                pause_until = Instant::now() + backoff.next_delay(healthy_since.elapsed());
            }
        }
    }
}

#[derive(Debug)]
enum Round {
    Idle,
    Ok,
    Budget,
    Failed(SourceError),
}

#[derive(Debug)]
struct RoundCtx<'a> {
    min_interval_ms: Millis,
    hip3: Option<&'a Hip3Wallets>,
    known_dexes: &'a HashSet<String>,
}

async fn whale_round(
    store: &Store,
    info: &InfoClient,
    det: &mut LiqDetector,
    ctx: &RoundCtx<'_>,
) -> Round {
    let mut any_ok = false;
    let mut last_err = None;
    if Instant::now() >= det.next_vault {
        match det.poll_vault(store, info).await {
            Ok(()) => {
                det.next_vault = Instant::now() + VAULT_POLL_EVERY;
                any_ok = true;
            }
            Err(SourceError::BudgetExhausted) => return Round::Budget,
            Err(e) => {
                det.next_vault = Instant::now() + VAULT_POLL_EVERY;
                last_err = Some(e);
            }
        }
    }
    let remaining = info.budget_remaining();
    if remaining < VAULT_RESERVE + SNAPSHOT_WEIGHT {
        return finish(any_ok, last_err);
    }
    let now = hldl_core::now_ms();
    let due = store
        .whales
        .read()
        .due_for_poll(MAX_SNAPSHOTS_PER_TICK, now, ctx.min_interval_ms);
    let due: Vec<SnapshotJob> = due
        .into_iter()
        .map(|a| (a, hip3_dexes(ctx.hip3, ctx.known_dexes, &a)))
        .collect();
    let jobs = plan_snapshots(due, remaining);
    if jobs.is_empty() {
        return finish(any_ok, last_err);
    }
    let results: Vec<(Address, Result<AccountSnapshot, SourceError>)> =
        futures_util::stream::iter(jobs)
            .map(|(a, dexes)| async move { (a, wallet_snapshot(info, a, dexes).await) })
            .buffer_unordered(SNAPSHOT_CONCURRENCY)
            .collect()
            .await;
    let mut budget_hit = false;
    let mut suspects = Vec::new();
    for (addr, r) in results {
        match r {
            Ok(snap) => {
                if let Some(since) = det.observe(&snap) {
                    suspects.push((addr, since));
                }
                store.upsert_account(snap);
                store.whales.write().mark_polled(addr, hldl_core::now_ms());
                any_ok = true;
            }
            Err(SourceError::BudgetExhausted) => budget_hit = true,
            Err(e) => {
                tracing::debug!(feed = FEED_WHALES, error = %e, "snapshot failed");
                // Do not retry this wallet immediately.
                store.whales.write().mark_polled(addr, hldl_core::now_ms());
                last_err = Some(e);
            }
        }
    }
    for (addr, since) in suspects {
        match info
            .fills_by_time(addr, since.saturating_sub(5_000), None)
            .await
        {
            Ok(fills) => {
                let n = det.ingest(store, addr, &fills, true);
                if n > 0 {
                    tracing::debug!(count = n, "tracked wallet liquidations");
                }
            }
            Err(SourceError::BudgetExhausted) => budget_hit = true,
            Err(e) => last_err = Some(e),
        }
    }
    if budget_hit && !any_ok {
        return Round::Budget;
    }
    finish(any_ok, last_err)
}

fn finish(any_ok: bool, err: Option<SourceError>) -> Round {
    match (any_ok, err) {
        (_, Some(e)) if !any_ok => Round::Failed(e),
        (true, _) => Round::Ok,
        _ => Round::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::{
        parse_fills,
        tests::{FILLS, addr},
    };
    use hldl_core::{Position, StoreConfig};

    fn pos(coin: &str, side: Side, size: f64, mark: f64, liq: Option<f64>) -> Position {
        Position {
            address: addr("0x0000000000000000000000000000000000000001"),
            coin: Arc::from(coin),
            side,
            size,
            entry_px: mark,
            mark_px: Some(mark),
            notional: size * mark,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: liq,
            updated: 0,
        }
    }

    fn snap(updated: Millis, positions: Vec<Position>) -> AccountSnapshot {
        AccountSnapshot {
            address: addr("0x0000000000000000000000000000000000000001"),
            account_value: 1.0,
            total_notional: 1.0,
            positions,
            updated,
        }
    }

    #[test]
    fn schedule_prefers_main_then_dexes_then_overdue_hip3() {
        let t0 = Instant::now();
        let mut s = CtxSchedule::new(t0);
        assert_eq!(s.pick(t0), Some(CtxJob::Dex(String::new())));
        s.done("", true, t0);
        assert_eq!(s.pick(t0), Some(CtxJob::Dexes));
        s.set_dexes(&["xyz".into(), "flx".into()], t0);
        s.next_dexes = t0 + DEXES_EVERY;
        assert!(matches!(s.pick(t0), Some(CtxJob::Dex(d)) if !d.is_empty()));
        s.done("xyz", true, t0);
        s.done("flx", false, t0);
        assert_eq!(s.pick(t0), None);
        assert_eq!(s.pick(t0 + MAIN_EVERY), Some(CtxJob::Dex(String::new())));
        s.done("", true, t0 + HIP3_EVERY);
        assert_eq!(s.pick(t0 + HIP3_EVERY), Some(CtxJob::Dex("xyz".into())));
        // Removed dexes are forgotten.
        s.set_dexes(&["xyz".into()], t0);
        assert!(!s.next.contains_key("flx"));
        s.retry_later(&CtxJob::Dex("xyz".into()), t0, Duration::from_secs(5));
        assert_eq!(
            s.next.get("xyz").copied(),
            Some(t0 + Duration::from_secs(5))
        );
    }

    #[test]
    fn recent_keys_are_bounded() {
        let mut k = RecentKeys::new(3);
        assert!(k.insert(1));
        assert!(!k.insert(1));
        assert!(k.insert(2));
        assert!(k.insert(3));
        assert!(k.insert(4));
        assert_eq!(k.len(), 3);
        assert!(k.insert(1), "evicted key is new again");
    }

    #[test]
    fn suspects_only_near_liquidation_positions_that_shrank() {
        let near = snap(1, vec![pos("BTC", Side::Long, 2.0, 100.0, Some(95.0))]);
        let far = snap(1, vec![pos("BTC", Side::Long, 2.0, 100.0, Some(50.0))]);
        let gone = snap(2, vec![]);
        let same = snap(2, vec![pos("BTC", Side::Long, 2.0, 99.0, Some(95.0))]);
        let half = snap(2, vec![pos("BTC", Side::Long, 1.0, 96.0, Some(95.0))]);
        assert!(liquidation_suspected(&summarize(&near), &gone));
        assert!(liquidation_suspected(&summarize(&near), &half));
        assert!(!liquidation_suspected(&summarize(&near), &same));
        assert!(!liquidation_suspected(&summarize(&far), &gone));
        assert!(!near_liquidation(Some(100.0), None));
    }

    #[test]
    fn detector_tracks_previous_snapshots() {
        let mut d = LiqDetector::new();
        assert!(d.vault.is_some());
        let near = snap(10, vec![pos("BTC", Side::Short, 2.0, 100.0, Some(105.0))]);
        assert_eq!(d.observe(&near), None);
        assert_eq!(d.observe(&snap(20, vec![])), Some(10));
        assert!(d.prev.is_empty());
    }

    #[test]
    fn detector_deduplicates_and_filters_self() {
        let store = Store::new(StoreConfig::default());
        let mut d = LiqDetector::new();
        let vault = d.vault.expect("vault");
        let (fills, _) = parse_fills(FILLS.as_bytes()).expect("fills");
        // Fills 0 (market, counterparty), 1 (backstop) and 3 (own) carry liquidations.
        assert_eq!(d.ingest(&store, vault, &fills, false), 3);
        assert_eq!(d.ingest(&store, vault, &fills, false), 0);
        assert_eq!(store.liquidations.read().len(), 3);
        let mut d2 = LiqDetector::new();
        let liquidated = addr("0x0bdd0b4ff652937122c55c20b83d3587a63cf723");
        // As the liquidated wallet, only fills naming it (or no one) count.
        assert_eq!(d2.ingest(&store, liquidated, &fills, true), 2);
    }

    #[test]
    fn snapshot_plan_respects_budget_and_hip3_weight() {
        let w = |n: u8| Address([n; 20]);
        let plain = |n: usize| {
            (0..n)
                .map(|i| (w(u8::try_from(i).expect("small")), Vec::new()))
                .collect::<Vec<_>>()
        };
        assert!(plan_snapshots(plain(4), 0).is_empty());
        assert!(plan_snapshots(plain(4), 25).is_empty());
        assert_eq!(plan_snapshots(plain(4), 29).len(), 2);
        assert_eq!(
            plan_snapshots(plain(20), 10_000).len(),
            MAX_SNAPSHOTS_PER_TICK
        );
        // A wallet with two HIP-3 dexes costs 3 x 2 = 6.
        let xyz: Arc<str> = Arc::from("xyz");
        let flx: Arc<str> = Arc::from("flx");
        assert_eq!(snapshot_weight(2), 6);
        let due = vec![
            (w(1), Vec::new()),
            (w(2), vec![xyz.clone(), flx.clone()]),
            (w(3), Vec::new()),
        ];
        // 25 reserved + 2 + 6 = 33: the third wallet (2 more) does not fit at 34.
        assert_eq!(plan_snapshots(due.clone(), 33).len(), 2);
        assert_eq!(plan_snapshots(due.clone(), 34).len(), 2);
        assert_eq!(plan_snapshots(due.clone(), 35).len(), 3);
        // Order is kept: a heavy wallet that does not fit blocks the rest.
        assert_eq!(plan_snapshots(due, 31).len(), 1);
    }

    #[test]
    fn hip3_dexes_only_for_known_dexes() {
        let tracker = Hip3Wallets::new(10, 4);
        let a = Address([1; 20]);
        tracker.record(a, "xyz:TSLA");
        tracker.record(a, "gone:X");
        let known: HashSet<String> = ["xyz".to_owned(), "flx".to_owned()].into();
        let d: Vec<String> = hip3_dexes(Some(&tracker), &known, &a)
            .iter()
            .map(|d| d.to_string())
            .collect();
        assert_eq!(d, ["xyz"]);
        assert!(hip3_dexes(None, &known, &a).is_empty());
        assert!(hip3_dexes(Some(&tracker), &known, &Address([2; 20])).is_empty());
    }

    #[test]
    fn finish_rules() {
        assert!(matches!(finish(false, None), Round::Idle));
        assert!(matches!(
            finish(true, Some(SourceError::Timeout)),
            Round::Ok
        ));
        assert!(matches!(
            finish(false, Some(SourceError::Timeout)),
            Round::Failed(SourceError::Timeout)
        ));
    }
}
