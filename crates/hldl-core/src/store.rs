//! Shared in-memory state; handlers take short read locks and never hold one across `.await`.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicI64, Ordering},
    },
};

use parking_lot::RwLock;
use serde::Serialize;
use tokio::sync::broadcast;

use crate::{
    AccountSnapshot, Address, AssetCtx, BarStore, Coin, Exchange, FlowBuckets, HlpFlip, HlpState,
    HlpStrategy, Liquidation, Millis, NearLiqSnapshot, NewsItem, NewsStore, OiHistory, PolyTrade,
    PolyTrader, PositionBook, PositionChange, PredictedFunding, PriceBucketLimits, PriceBuckets,
    RingWindow, SmartMoney, SmartRankings, Tags, Trade, WhaleRegistry, XFeed, XPost, now_ms,
};

const MIN: Millis = 60_000;
const HOUR: Millis = 60 * MIN;
const DAY: Millis = 24 * HOUR;

#[derive(Clone, Debug, PartialEq)]
pub struct StoreConfig {
    /// USD.
    pub whale_trade_usd: f64,
    /// USD.
    pub large_trade_usd: f64,
    pub liquidation_retention_ms: Millis,
    pub liquidation_max: usize,               // 1_000_000
    pub trade_retention_ms: Millis,           // 15m
    pub trade_max: usize,                     // 200_000
    pub whale_trade_retention_ms: Millis,     // 24h
    pub whale_trade_max: usize,               // 100_000
    pub large_trade_retention_ms: Millis,     // 24h
    pub large_trade_max: usize,               // 50_000
    pub flow_retention_ms: Millis,            // 24h
    pub whale_registry_max: usize,            // 5_000
    pub position_max_age_ms: Millis,          // 1h
    pub poly_retention_ms: Millis,            // 7d
    pub poly_max: usize,                      // 100_000
    pub stream_capacity: usize,               // 4_096
    pub bar_retention_ms: Millis,             // 48h
    pub oi_retention_ms: Millis,              // 48h
    pub hlp_retention_ms: Millis,             // 7d
    pub smart_retention_ms: Millis,           // 48h
    pub position_change_retention_ms: Millis, // 24h
    pub position_change_max: usize,           // 100_000
    pub near_liq_retention_ms: Millis,        // 24h
    pub near_liq_max: usize,                  // 300_000
    /// Percent.
    pub near_liq_max_pct: f64,
    /// USD.
    pub near_liq_min_usd: f64,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            whale_trade_usd: 25_000.0,
            large_trade_usd: 100_000.0,
            liquidation_retention_ms: 7 * DAY,
            liquidation_max: 1_000_000,
            trade_retention_ms: 15 * MIN,
            trade_max: 200_000,
            whale_trade_retention_ms: DAY,
            whale_trade_max: 100_000,
            large_trade_retention_ms: DAY,
            large_trade_max: 50_000,
            flow_retention_ms: DAY,
            whale_registry_max: 5_000,
            position_max_age_ms: HOUR,
            poly_retention_ms: 7 * DAY,
            poly_max: 100_000,
            stream_capacity: 4_096,
            bar_retention_ms: 2 * DAY,
            oi_retention_ms: 2 * DAY,
            hlp_retention_ms: 7 * DAY,
            smart_retention_ms: 2 * DAY,
            position_change_retention_ms: DAY,
            position_change_max: 100_000,
            near_liq_retention_ms: DAY,
            near_liq_max: 300_000,
            near_liq_max_pct: 15.0,
            near_liq_min_usd: 10_000.0,
        }
    }
}

/// Serializes as `{"type":"liquidation","data":{...}}`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum StreamEvent {
    Liquidation(Liquidation),
    WhaleTrade(Trade),
    /// Trade at or above `large_trade_usd` (also published as `WhaleTrade` when whale-sized).
    LargeTrade(Trade),
    PolyWhale(PolyTrade),
    PositionChange(PositionChange),
    HlpFlip(HlpFlip),
    News(NewsItem),
    XPost(XPost),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FeedHealth {
    pub name: &'static str,
    pub connected: bool,
    pub last_message: Option<Millis>,
    pub messages: u64,
    pub reconnects: u64,
    pub errors: u64,
    /// Sanitized: never contains secrets or URLs with keys.
    pub last_error: Option<String>,
}

#[derive(Debug, Default)]
pub struct FeedStatusBoard {
    feeds: RwLock<HashMap<&'static str, FeedHealth>>,
}

impl FeedStatusBoard {
    fn update(&self, name: &'static str, f: impl FnOnce(&mut FeedHealth)) {
        let mut feeds = self.feeds.write();
        f(feeds.entry(name).or_insert_with(|| FeedHealth {
            name,
            ..FeedHealth::default()
        }));
    }

    pub fn connected(&self, name: &'static str) {
        self.update(name, |h| h.connected = true);
    }
    pub fn disconnected(&self, name: &'static str) {
        self.update(name, |h| {
            h.connected = false;
            h.reconnects = h.reconnects.saturating_add(1);
        });
    }
    pub fn message(&self, name: &'static str, now: Millis) {
        self.update(name, |h| {
            h.last_message = Some(now);
            h.messages = h.messages.saturating_add(1);
        });
    }
    /// Records an error; `err` is truncated to 200 chars.
    pub fn error(&self, name: &'static str, err: &str) {
        let text: String = err.chars().take(200).collect();
        self.update(name, |h| {
            h.errors = h.errors.saturating_add(1);
            h.last_error = Some(text);
        });
    }
    #[must_use]
    pub fn snapshot(&self) -> Vec<FeedHealth> {
        let mut all: Vec<FeedHealth> = self.feeds.read().values().cloned().collect();
        all.sort_by_key(|h| h.name);
        all
    }
}

#[derive(Debug)]
pub struct Store {
    pub cfg: StoreConfig,
    pub started: Millis,
    pub liquidations: RwLock<RingWindow<Liquidation>>,
    pub trades: RwLock<RingWindow<Trade>>,
    pub whale_trades: RwLock<RingWindow<Trade>>,
    pub large_trades: RwLock<RingWindow<Trade>>,
    pub flow: RwLock<FlowBuckets>,
    /// All dexes; HIP-3 coins are `dex:TICKER`.
    pub mids: RwLock<HashMap<Coin, f64>>,
    /// Epoch ms of the last `set_mids`; 0 before the first.
    mids_ms: AtomicI64,
    pub asset_ctxs: RwLock<HashMap<Coin, AssetCtx>>,
    pub positions: RwLock<PositionBook>,
    pub whales: RwLock<WhaleRegistry>,
    pub poly_trades: RwLock<RingWindow<PolyTrade>>,
    pub poly_leaders: RwLock<Vec<PolyTrader>>,
    pub bars: RwLock<BarStore>,
    pub oi: RwLock<OiHistory>,
    pub funding: RwLock<HashMap<Coin, PredictedFunding>>,
    pub hlp: RwLock<HlpState>,
    pub smart: RwLock<SmartMoney>,
    pub position_changes: RwLock<RingWindow<PositionChange>>,
    pub near_liq: RwLock<RingWindow<NearLiqSnapshot>>,
    pub labels: RwLock<HashMap<Address, Arc<str>>>,
    pub feeds: FeedStatusBoard,
    /// Newest Hyperliquid liquidation by `time`, kept apart so finding it never scans other venues.
    pub last_hl_liquidation: RwLock<Option<Liquidation>>,
    pub price_buckets: RwLock<PriceBuckets>,
    pub news: RwLock<NewsStore>,
    pub x: RwLock<XFeed>,
    last_minute: RwLock<Millis>,
    events: broadcast::Sender<StreamEvent>,
    /// Interned coin symbols; never shrinks, so imports intern only kept records.
    pub(crate) symbols: RwLock<HashSet<Coin>>,
}

impl Store {
    #[must_use]
    pub fn new(cfg: StoreConfig) -> Self {
        let (events, _) = broadcast::channel(cfg.stream_capacity.max(1));
        Self {
            started: now_ms(),
            liquidations: RwLock::new(RingWindow::new(
                cfg.liquidation_retention_ms,
                cfg.liquidation_max,
            )),
            trades: RwLock::new(RingWindow::new(cfg.trade_retention_ms, cfg.trade_max)),
            whale_trades: RwLock::new(RingWindow::new(
                cfg.whale_trade_retention_ms,
                cfg.whale_trade_max,
            )),
            large_trades: RwLock::new(RingWindow::new(
                cfg.large_trade_retention_ms,
                cfg.large_trade_max,
            )),
            flow: RwLock::new(FlowBuckets::new(cfg.flow_retention_ms)),
            mids: RwLock::new(HashMap::new()),
            mids_ms: AtomicI64::new(0),
            asset_ctxs: RwLock::new(HashMap::new()),
            positions: RwLock::new(PositionBook::new()),
            whales: RwLock::new(WhaleRegistry::new(cfg.whale_registry_max)),
            poly_trades: RwLock::new(RingWindow::new(cfg.poly_retention_ms, cfg.poly_max)),
            poly_leaders: RwLock::new(Vec::new()),
            bars: RwLock::new(BarStore::new(cfg.bar_retention_ms)),
            oi: RwLock::new(OiHistory::new(cfg.oi_retention_ms)),
            funding: RwLock::new(HashMap::new()),
            hlp: RwLock::new(HlpState::new(cfg.hlp_retention_ms)),
            smart: RwLock::new(SmartMoney::new(cfg.smart_retention_ms)),
            position_changes: RwLock::new(RingWindow::new(
                cfg.position_change_retention_ms,
                cfg.position_change_max,
            )),
            near_liq: RwLock::new(RingWindow::new(cfg.near_liq_retention_ms, cfg.near_liq_max)),
            labels: RwLock::new(HashMap::new()),
            feeds: FeedStatusBoard::default(),
            last_hl_liquidation: RwLock::new(None),
            price_buckets: RwLock::new(PriceBuckets::new(PriceBucketLimits::default())),
            news: RwLock::new(NewsStore::default()),
            x: RwLock::new(XFeed::default()),
            last_minute: RwLock::new(0),
            events,
            symbols: RwLock::new(HashSet::new()),
            cfg,
        }
    }
    pub fn intern(&self, s: &str) -> Coin {
        if let Some(c) = self.symbols.read().get(s) {
            return Arc::clone(c);
        }
        let mut symbols = self.symbols.write();
        if let Some(c) = symbols.get(s) {
            return Arc::clone(c);
        }
        let coin: Coin = Arc::from(s);
        symbols.insert(Arc::clone(&coin));
        coin
    }
    /// Routes to recent trades, flow, large trades and, if whale-sized, whale trades, registry and a `WhaleTrade` event.
    pub fn ingest_trade(&self, t: Trade) {
        let is_large = t.notional >= self.cfg.large_trade_usd;
        let is_whale = t.notional >= self.cfg.whale_trade_usd;
        self.trades.write().push(t.clone());
        self.flow.write().record(&t);
        self.bars.write().record(&t);
        self.price_buckets.write().record(&t);
        if is_large {
            self.large_trades.write().push(t.clone());
            self.publish(StreamEvent::LargeTrade(t.clone()));
        }
        if is_whale {
            self.whale_trades.write().push(t.clone());
            self.observe_whales(&t);
            self.publish(StreamEvent::WhaleTrade(t));
        }
    }

    fn observe_whales(&self, t: &Trade) {
        let mut whales = self.whales.write();
        for addr in [t.buyer, t.seller].into_iter().flatten() {
            whales.observe(addr, t.notional, t.time);
        }
    }

    /// No subscribers is normal, so a failed send is not an error.
    fn publish(&self, event: StreamEvent) {
        let _ = self.events.send(event);
    }
    pub fn ingest_liquidation(&self, l: Liquidation) {
        if l.exchange == Exchange::Hyperliquid {
            let mut last = self.last_hl_liquidation.write();
            if last.as_ref().is_none_or(|x| l.time >= x.time) {
                *last = Some(l.clone());
            }
        }
        self.liquidations.write().push(l.clone());
        self.publish(StreamEvent::Liquidation(l));
    }
    /// The caller deduplicates.
    pub fn ingest_poly_trade(&self, p: PolyTrade) {
        self.poly_trades.write().push(p.clone());
        self.publish(StreamEvent::PolyWhale(p));
    }
    /// Publishes a `News` event when the item is new.
    pub fn ingest_news(&self, item: NewsItem, now: Millis) -> bool {
        let new = self.news.write().insert(item.clone(), now);
        if new {
            self.publish(StreamEvent::News(item));
        }
        new
    }
    /// Publishes an `XPost` event the first time a post is kept; later calls update its metrics.
    pub fn ingest_x_post(&self, post: XPost, now: Millis) -> bool {
        let new = self.x.write().upsert(post.clone(), now);
        if new {
            self.publish(StreamEvent::XPost(post));
        }
        new
    }
    /// Does not remove absent coins.
    pub fn set_mids<I: IntoIterator<Item = (Coin, f64)>>(&self, mids: I) {
        self.set_mids_at(mids, now_ms());
    }
    pub fn set_mids_at<I: IntoIterator<Item = (Coin, f64)>>(&self, mids: I, now: Millis) {
        self.mids.write().extend(mids);
        self.mids_ms.store(now, Ordering::Relaxed);
    }
    /// When mids were last updated; `None` before the first update.
    #[must_use]
    pub fn mids_updated_ms(&self) -> Option<Millis> {
        Some(self.mids_ms.load(Ordering::Relaxed)).filter(|t| *t > 0)
    }
    pub fn set_asset_ctxs<I: IntoIterator<Item = AssetCtx>>(&self, ctxs: I) {
        let ctxs: Vec<AssetCtx> = ctxs.into_iter().collect();
        {
            let mut oi = self.oi.write();
            for c in &ctxs {
                oi.record(c);
            }
        }
        self.asset_ctxs
            .write()
            .extend(ctxs.into_iter().map(|c| (c.coin.clone(), c)));
    }
    pub fn set_predicted_funding<I: IntoIterator<Item = PredictedFunding>>(&self, items: I) {
        self.funding
            .write()
            .extend(items.into_iter().map(|f| (f.coin.clone(), f)));
    }
    /// Fills `mark_px` from mids when absent.
    pub fn upsert_hlp_strategy(&self, mut s: HlpStrategy) {
        {
            let mids = self.mids.read();
            for p in s.positions.iter_mut().filter(|p| p.mark_px.is_none()) {
                p.mark_px = mids.get(&p.coin).copied();
            }
        }
        self.hlp.write().upsert_strategy(s);
    }
    pub fn retain_hlp_strategies(&self, current: &[Address]) {
        self.hlp.write().retain_strategies(current);
    }
    /// Retags ranked wallets `SMART` / `DUMB` so their positions are polled.
    pub fn set_smart_rankings(&self, r: SmartRankings) {
        let now = now_ms();
        let smart: Vec<Address> = r.smart.iter().map(|t| t.address).collect();
        let dumb: Vec<Address> = r.dumb.iter().map(|t| t.address).collect();
        {
            let mut whales = self.whales.write();
            whales.retag(Tags::SMART, &smart, now);
            whales.retag(Tags::DUMB, &dumb, now);
        }
        self.smart.write().set_rankings(r);
    }
    pub fn set_labels(&self, labels: HashMap<Address, Arc<str>>) {
        *self.labels.write() = labels;
    }
    #[must_use]
    pub fn label(&self, addr: &Address) -> Option<Arc<str>> {
        self.labels.read().get(addr).cloned()
    }
    /// No-op except once per wall-clock minute: HLP sample (publishes `HlpFlip`), smart-money sample, near-liquidation snapshots; call about once per second.
    pub fn minute_tick(&self, now: Millis) {
        let minute = now - now.rem_euclid(MIN);
        {
            let mut last = self.last_minute.write();
            if *last >= minute {
                return;
            }
            *last = minute;
        }
        let (btc, eth) = {
            let mids = self.mids.read();
            (mids.get("BTC").copied(), mids.get("ETH").copied())
        };
        let flip = self.hlp.write().sample(now, btc, eth);
        if let Some(f) = flip {
            self.publish(StreamEvent::HlpFlip(f));
        }
        let snaps = {
            let book = self.positions.read();
            self.smart.write().sample(now, &book);
            book.near_liq_snapshots(now, self.cfg.near_liq_max_pct, self.cfg.near_liq_min_usd)
        };
        let mut near = self.near_liq.write();
        for s in snaps {
            near.push(s);
        }
    }
    pub fn set_poly_leaders(&self, leaders: Vec<PolyTrader>) {
        *self.poly_leaders.write() = leaders;
    }
    /// Fills `mark_px` from mids when absent.
    pub fn upsert_account(&self, mut snapshot: AccountSnapshot) {
        {
            let mids = self.mids.read();
            for p in snapshot
                .positions
                .iter_mut()
                .filter(|p| p.mark_px.is_none())
            {
                p.mark_px = mids.get(&p.coin).copied();
            }
        }
        let changes = self.positions.write().upsert(snapshot);
        if changes.is_empty() {
            return;
        }
        {
            let mut ring = self.position_changes.write();
            for c in &changes {
                ring.push(c.clone());
            }
        }
        for c in changes {
            self.publish(StreamEvent::PositionChange(c));
        }
    }
    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<StreamEvent> {
        self.events.subscribe()
    }
    /// Apply every retention bound. Call about once per second.
    pub fn prune(&self, now: Millis) {
        self.liquidations.write().prune(now);
        self.trades.write().prune(now);
        self.whale_trades.write().prune(now);
        self.large_trades.write().prune(now);
        self.flow.write().prune(now);
        self.poly_trades.write().prune(now);
        self.bars.write().prune(now);
        self.oi.write().prune(now);
        self.position_changes.write().prune(now);
        self.near_liq.write().prune(now);
        self.price_buckets.write().prune(now);
        self.news.write().prune(now);
        self.x.write().prune(now);
        self.positions
            .write()
            .prune(now, self.cfg.position_max_age_ms);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{Address, Position, Side, TradeSide, Window};

    fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    fn cfg() -> StoreConfig {
        StoreConfig {
            whale_trade_usd: 1_000.0,
            large_trade_usd: 10_000.0,
            ..StoreConfig::default()
        }
    }

    fn trade(notional: f64, time: Millis) -> Trade {
        Trade {
            coin: Coin::from("BTC"),
            side: TradeSide::Buy,
            px: 1.0,
            sz: notional,
            notional,
            time,
            tid: 1,
            hash: None,
            buyer: Some(addr(1)),
            seller: Some(addr(2)),
        }
    }

    fn liquidation(time: Millis) -> Liquidation {
        Liquidation {
            exchange: Exchange::Hyperliquid,
            coin: Coin::from("ETH"),
            side: Side::Long,
            px: 2_000.0,
            sz: 1.0,
            notional: 2_000.0,
            time,
            user: None,
        }
    }

    fn lens(s: &Store) -> (usize, usize, usize, usize) {
        (
            s.trades.read().len(),
            s.whale_trades.read().len(),
            s.large_trades.read().len(),
            s.whales.read().len(),
        )
    }

    #[test]
    fn new_sets_started_and_builds_from_cfg() {
        let before = now_ms();
        let s = Store::new(StoreConfig {
            trade_max: 1,
            stream_capacity: 0,
            ..cfg()
        });
        assert!(s.started >= before);
        s.ingest_trade(trade(1.0, 1));
        s.ingest_trade(trade(1.0, 2));
        assert_eq!(s.trades.read().len(), 1);
        // Capacity 0 is clamped to 1 rather than panicking in the channel.
        let _rx = s.subscribe();
        s.ingest_liquidation(liquidation(1));
    }

    #[test]
    fn trade_below_whale_threshold_is_only_recent_and_flow() {
        let s = Store::new(cfg());
        s.ingest_trade(trade(999.0, 60_000));
        assert_eq!(lens(&s), (1, 0, 0, 0));
        let summary = s.flow.read().summary(Window::H1, 60_000, None);
        assert!((summary.total.buy_usd - 999.0).abs() < 1e-9);
    }

    #[test]
    fn whale_sized_trade_routes_to_whales_not_large() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        s.ingest_trade(trade(1_000.0, 5));
        assert_eq!(lens(&s), (1, 1, 0, 2));
        let whales = s.whales.read();
        assert!(whales.contains(&addr(1)) && whales.contains(&addr(2)));
        drop(whales);
        match rx.try_recv().unwrap() {
            StreamEvent::WhaleTrade(t) => assert!((t.notional - 1_000.0).abs() < 1e-9),
            other => panic!("unexpected event {other:?}"),
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn large_trade_routes_everywhere() {
        let s = Store::new(cfg());
        s.ingest_trade(trade(10_000.0, 5));
        assert_eq!(lens(&s), (1, 1, 1, 2));
    }

    #[test]
    fn whale_trade_with_one_counterparty_known() {
        let s = Store::new(cfg());
        let mut t = trade(5_000.0, 5);
        t.seller = None;
        s.ingest_trade(t);
        assert_eq!(s.whales.read().len(), 1);
        assert!(s.whales.read().contains(&addr(1)));
    }

    #[test]
    fn no_subscribers_is_not_an_error() {
        let s = Store::new(cfg());
        s.ingest_trade(trade(5_000.0, 5));
        s.ingest_liquidation(liquidation(5));
        assert_eq!(s.liquidations.read().len(), 1);
    }

    #[test]
    fn last_hl_liquidation_tracks_newest_hyperliquid_only() {
        let s = Store::new(cfg());
        assert!(s.last_hl_liquidation.read().is_none());
        s.ingest_liquidation(liquidation(10));
        s.ingest_liquidation(liquidation(5));
        let mut other = liquidation(20);
        other.exchange = Exchange::Binance;
        s.ingest_liquidation(other);
        assert_eq!(
            s.last_hl_liquidation.read().as_ref().map(|l| l.time),
            Some(10)
        );
        s.ingest_liquidation(liquidation(11));
        assert_eq!(
            s.last_hl_liquidation.read().as_ref().map(|l| l.time),
            Some(11)
        );
    }

    #[test]
    fn liquidation_event_has_documented_json_shape() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        s.ingest_liquidation(liquidation(7));
        let ev = rx.try_recv().unwrap();
        let json = serde_json::to_value(&ev).unwrap();
        assert_eq!(json["type"], "liquidation");
        assert_eq!(json["data"]["coin"], "ETH");
        assert_eq!(json["data"]["exchange"], "hyperliquid");
        assert_eq!(json["data"]["time"], 7);
        assert_eq!(s.liquidations.read().len(), 1);
    }

    #[test]
    fn whale_trade_event_has_documented_json_shape() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        s.ingest_trade(trade(2_000.0, 9));
        let json = serde_json::to_value(rx.try_recv().unwrap()).unwrap();
        assert_eq!(json["type"], "whale_trade");
        assert_eq!(json["data"]["coin"], "BTC");
        assert_eq!(json["data"]["buyer"], addr(1).to_string());
    }

    #[test]
    fn poly_trade_is_stored_and_published() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        s.ingest_poly_trade(PolyTrade {
            wallet: "w".into(),
            name: None,
            market: "m".into(),
            slug: None,
            outcome: "Yes".into(),
            side: TradeSide::Buy,
            price: 0.5,
            size: 10.0,
            usd: 5.0,
            time: 3,
            tx: "0x1".into(),
        });
        assert_eq!(s.poly_trades.read().len(), 1);
        let json = serde_json::to_value(rx.try_recv().unwrap()).unwrap();
        assert_eq!(json["type"], "poly_whale");
    }

    #[test]
    fn intern_returns_shared_arc() {
        let s = Store::new(cfg());
        let a = s.intern("BTC");
        let b = s.intern("BTC");
        assert!(Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &s.intern("ETH")));
        assert_eq!(&*a, "BTC");
    }

    #[test]
    fn mids_merge_and_ctxs_upsert() {
        let s = Store::new(cfg());
        assert_eq!(s.mids_updated_ms(), None);
        s.set_mids([(Coin::from("BTC"), 1.0), (Coin::from("ETH"), 2.0)]);
        s.set_mids([(Coin::from("BTC"), 3.0)]);
        assert!(s.mids_updated_ms().is_some());
        s.set_mids_at([(Coin::from("BTC"), 3.0)], 1_700_000_000_000);
        assert_eq!(s.mids_updated_ms(), Some(1_700_000_000_000));
        let mids = s.mids.read();
        assert_eq!(mids.get("BTC"), Some(&3.0));
        assert_eq!(mids.get("ETH"), Some(&2.0));
        drop(mids);
        s.set_poly_leaders(vec![PolyTrader {
            wallet: "w".into(),
            name: None,
            pnl: 1.0,
            volume: 2.0,
            rank: 1,
        }]);
        assert_eq!(s.poly_leaders.read().len(), 1);
        s.set_poly_leaders(Vec::new());
        assert!(s.poly_leaders.read().is_empty());
    }

    fn ctx(coin: &str, mark: f64) -> AssetCtx {
        AssetCtx {
            coin: Coin::from(coin),
            dex: "".into(),
            mark_px: mark,
            mid_px: None,
            oracle_px: mark,
            funding: 0.0,
            open_interest: 0.0,
            open_interest_usd: 0.0,
            day_volume_usd: 0.0,
            prev_day_px: None,
            max_leverage: 10,
            updated: 0,
        }
    }

    #[test]
    fn asset_ctxs_upsert_by_coin() {
        let s = Store::new(cfg());
        s.set_asset_ctxs([ctx("BTC", 1.0), ctx("ETH", 2.0)]);
        s.set_asset_ctxs([ctx("BTC", 5.0)]);
        let ctxs = s.asset_ctxs.read();
        assert_eq!(ctxs.len(), 2);
        assert!((ctxs["BTC"].mark_px - 5.0).abs() < 1e-9);
    }

    fn position(coin: &str, mark: Option<f64>) -> Position {
        Position {
            address: addr(1),
            coin: Coin::from(coin),
            side: Side::Long,
            size: 1.0,
            entry_px: 100.0,
            mark_px: mark,
            notional: 100.0,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: Some(90.0),
            updated: 0,
        }
    }

    #[test]
    fn upsert_account_fills_missing_mark_from_mids() {
        let s = Store::new(cfg());
        s.set_mids([(Coin::from("BTC"), 123.0)]);
        s.upsert_account(AccountSnapshot {
            address: addr(1),
            account_value: 0.0,
            total_notional: 0.0,
            positions: vec![
                position("BTC", None),
                position("ETH", None),
                position("SOL", Some(7.0)),
            ],
            updated: 10,
        });
        let book = s.positions.read();
        let acct = book.account(&addr(1)).unwrap();
        let marks: Vec<Option<f64>> = acct.positions.iter().map(|p| p.mark_px).collect();
        assert_eq!(marks, [Some(123.0), None, Some(7.0)]);
    }

    #[test]
    fn prune_applies_every_bound() {
        let cfg = StoreConfig {
            trade_retention_ms: 1_000,
            whale_trade_retention_ms: 1_000,
            large_trade_retention_ms: 1_000,
            liquidation_retention_ms: 1_000,
            poly_retention_ms: 1_000,
            flow_retention_ms: 60_000,
            position_max_age_ms: 1_000,
            ..cfg()
        };
        let s = Store::new(cfg);
        s.ingest_trade(trade(50_000.0, 0));
        s.ingest_liquidation(liquidation(0));
        s.upsert_account(AccountSnapshot {
            address: addr(1),
            account_value: 0.0,
            total_notional: 0.0,
            positions: vec![position("BTC", Some(1.0))],
            updated: 0,
        });
        s.prune(500);
        assert_eq!(lens(&s).0, 1);
        assert_eq!(s.liquidations.read().len(), 1);
        assert_eq!(s.positions.read().len(), 1);
        s.prune(10 * 60_000);
        assert_eq!(lens(&s).0 + lens(&s).1 + lens(&s).2, 0);
        assert!(s.liquidations.read().is_empty());
        assert!(s.positions.read().is_empty());
        assert!(
            s.flow
                .read()
                .summary(Window::H24, 10 * 60_000, None)
                .coins
                .is_empty()
        );
    }

    #[test]
    fn feed_board_counters() {
        let b = FeedStatusBoard::default();
        assert!(b.snapshot().is_empty());
        b.message("hl_ws", 100);
        b.message("hl_ws", 200);
        b.connected("hl_ws");
        b.error("hl_ws", &"x".repeat(500));
        b.disconnected("hl_ws");
        b.disconnected("hl_ws");
        b.connected("binance");
        let snap = b.snapshot();
        let names: Vec<&str> = snap.iter().map(|h| h.name).collect();
        assert_eq!(names, ["binance", "hl_ws"]);
        let hl = &snap[1];
        assert!(!hl.connected);
        assert_eq!((hl.messages, hl.reconnects, hl.errors), (2, 2, 1));
        assert_eq!(hl.last_message, Some(200));
        assert_eq!(hl.last_error.as_deref().map(str::len), Some(200));
        assert!(snap[0].connected);
        assert_eq!(snap[0].messages, 0);
    }

    #[test]
    fn feed_error_truncates_on_char_boundary() {
        let b = FeedStatusBoard::default();
        b.error("f", &"é".repeat(300));
        assert_eq!(
            b.snapshot()[0]
                .last_error
                .as_deref()
                .map(|e| e.chars().count()),
            Some(200)
        );
    }

    fn snapshot(updated: Millis, size: f64) -> AccountSnapshot {
        let mut p = position("BTC", Some(100.0));
        p.size = size;
        AccountSnapshot {
            address: addr(1),
            account_value: 0.0,
            total_notional: 0.0,
            positions: vec![p],
            updated,
        }
    }

    #[test]
    fn upsert_account_publishes_position_change_on_second_snapshot() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        s.upsert_account(snapshot(10, 1.0));
        assert!(
            rx.try_recv().is_err(),
            "first snapshot has nothing to compare"
        );
        assert!(s.position_changes.read().is_empty());
        s.upsert_account(snapshot(20, 3.0));
        match rx.try_recv().unwrap() {
            StreamEvent::PositionChange(c) => {
                assert_eq!(c.kind, crate::ChangeKind::Increased);
                assert_eq!((c.size_before, c.size_after, c.time), (1.0, 3.0, 20));
                assert_eq!(c.address, addr(1));
            }
            other => panic!("unexpected event {other:?}"),
        }
        assert!(rx.try_recv().is_err());
        assert_eq!(s.position_changes.read().len(), 1);
        s.upsert_account(snapshot(30, 3.0));
        assert!(
            rx.try_recv().is_err(),
            "unchanged snapshot publishes nothing"
        );
        assert_eq!(s.position_changes.read().len(), 1);
    }

    #[test]
    fn minute_tick_runs_once_per_minute() {
        let s = Store::new(StoreConfig {
            near_liq_min_usd: 0.0,
            ..cfg()
        });
        let mut p = position("BTC", Some(100.0));
        p.liquidation_px = Some(99.0);
        s.upsert_account(AccountSnapshot {
            address: addr(1),
            account_value: 0.0,
            total_notional: 0.0,
            positions: vec![p],
            updated: 0,
        });
        s.minute_tick(5 * MIN + 1);
        assert_eq!(s.near_liq.read().len(), 1);
        s.minute_tick(5 * MIN + 59_999);
        s.minute_tick(5 * MIN + 2);
        assert_eq!(s.near_liq.read().len(), 1, "same minute is a no-op");
        s.minute_tick(6 * MIN);
        assert_eq!(s.near_liq.read().len(), 2);
        s.minute_tick(5 * MIN);
        assert_eq!(s.near_liq.read().len(), 2, "earlier minute is a no-op");
    }

    #[test]
    fn minute_tick_samples_hlp_and_publishes_flip() {
        let s = Store::new(cfg());
        s.set_mids([(Coin::from("BTC"), 60_000.0), (Coin::from("ETH"), 3_000.0)]);
        let strategy = |side: Side| HlpStrategy {
            address: addr(9),
            name: None,
            account_value: 1.0,
            positions: vec![Position {
                side,
                ..position("BTC", None)
            }],
            updated: 0,
        };
        let mut rx = s.subscribe();
        s.upsert_hlp_strategy(strategy(Side::Long));
        s.minute_tick(MIN);
        assert!(rx.try_recv().is_err());
        s.upsert_hlp_strategy(strategy(Side::Short));
        s.minute_tick(2 * MIN);
        match rx.try_recv().unwrap() {
            StreamEvent::HlpFlip(f) => {
                assert_eq!(
                    (f.time, f.btc_px, f.eth_px),
                    (2 * MIN, Some(60_000.0), Some(3_000.0))
                );
            }
            other => panic!("unexpected event {other:?}"),
        }
        assert_eq!(s.hlp.read().history(0).len(), 2);
    }

    #[test]
    fn smart_rankings_tag_wallets_and_feed_the_minute_sample() {
        let s = Store::new(cfg());
        let stats = |n: u8| crate::TraderStats {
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
        };
        s.set_smart_rankings(SmartRankings {
            smart: vec![stats(1)],
            dumb: vec![stats(2)],
            updated: 0,
        });
        assert!(s.whales.read().tags_of(&addr(1)).contains(Tags::SMART));
        assert!(s.whales.read().tags_of(&addr(2)).contains(Tags::DUMB));
        s.set_smart_rankings(SmartRankings {
            smart: vec![stats(3)],
            dumb: vec![stats(2)],
            updated: 0,
        });
        assert!(
            !s.whales.read().contains(&addr(1)),
            "unranked wallet is dropped"
        );
        s.set_smart_rankings(SmartRankings {
            smart: vec![stats(1)],
            dumb: Vec::new(),
            updated: 0,
        });
        let mut first = snapshot(1, 1.0);
        first.positions[0].notional = 100.0;
        s.upsert_account(first);
        s.minute_tick(MIN);
        let mut second = snapshot(2, 1.0);
        second.positions[0].notional = 300.0;
        s.upsert_account(second);
        s.minute_tick(6 * MIN);
        let sig = s.smart.read().signals(Window::M5, 6 * MIN);
        assert_eq!(sig.len(), 1);
        assert!((sig[0].smart_net_change_usd - 200.0).abs() < 1e-9);
        assert_eq!(sig[0].signal, "accumulating");
    }

    #[test]
    fn asset_ctxs_feed_oi_history() {
        let s = Store::new(cfg());
        let mut c = ctx("BTC", 10.0);
        c.open_interest_usd = 5.0;
        c.updated = 2 * MIN;
        s.set_asset_ctxs([c]);
        assert_eq!(s.oi.read().series("BTC", 0, 10 * MIN).len(), 1);
    }

    #[test]
    fn trades_feed_price_buckets() {
        let s = Store::new(cfg());
        s.ingest_trade(trade(10.0, 5 * MIN));
        let p = s.price_buckets.read().profile("BTC", 15 * MIN, 6 * MIN, 10);
        assert_eq!(p.rows.len(), 10);
        let buy: f64 = p.rows.iter().map(|r| r.buy_usd).sum();
        assert!((buy - 10.0).abs() < 1e-9);
        s.prune(30 * HOUR);
        assert_eq!(s.price_buckets.read().cells(), 0);
    }

    #[test]
    fn news_and_x_posts_publish_once() {
        let s = Store::new(cfg());
        let mut rx = s.subscribe();
        let now = 100 * HOUR;
        let item = crate::NewsItem {
            id: "1".into(),
            source: "CoinDesk".into(),
            category: crate::NewsCategory::Crypto,
            title: "BTC".into(),
            url: "https://example.com/a".into(),
            published: now,
            summary: None,
        };
        assert!(s.ingest_news(item.clone(), now));
        assert!(!s.ingest_news(item, now));
        let json = serde_json::to_value(rx.try_recv().unwrap()).unwrap();
        assert_eq!(json["type"], "news");
        assert_eq!(json["data"]["category"], "crypto");
        assert!(rx.try_recv().is_err());
        let post = XPost {
            id: "9".into(),
            author: "A".into(),
            handle: "a".into(),
            text: "t".into(),
            url: "https://x.com/a/status/9".into(),
            created: now,
            likes: 1,
            reposts: 0,
            replies: 0,
            quotes: 0,
            views: None,
            engagement: 1,
        };
        assert!(s.ingest_x_post(post.clone(), now));
        assert!(!s.ingest_x_post(post, now));
        let json = serde_json::to_value(rx.try_recv().unwrap()).unwrap();
        assert_eq!(json["type"], "x_post");
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn trades_feed_bars_and_prune_drops_them() {
        let s = Store::new(StoreConfig {
            bar_retention_ms: MIN,
            oi_retention_ms: MIN,
            ..cfg()
        });
        s.ingest_trade(trade(10.0, 0));
        assert_eq!(s.bars.read().coins().len(), 1);
        s.prune(10 * MIN);
        assert!(s.bars.read().coins().is_empty());
    }
}
