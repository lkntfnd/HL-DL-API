//! Event and periodic loops, cooldowns, the recent-alert ring, counters and per-channel queues.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use hldl_core::{Millis, Store, now_ms};
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::JoinHandle,
};

use crate::{
    config::{AlertsConfig, ChannelConfig, ChannelKind, Filters, Rule, RuleKind},
    deliver::{Counters, Outgoing, RetryPolicy, http_client, run_channel, shutdown_signal},
    format::Message,
    price::{PRICE_INTERVAL, PRICE_RULE, PriceAlert, PriceAlertState, PriceFire},
    rules::{Candidate, eval_event, eval_periodic},
};

pub const RECENT_MAX: usize = 1_000;
const COOLDOWN_MAX: usize = 20_000;
/// Size a full cooldown map is pruned to (90 % of the cap).
const COOLDOWN_LOW: usize = COOLDOWN_MAX / 10 * 9;
pub const PERIODIC_INTERVAL: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FiredAlert {
    /// Increasing per process.
    pub id: u64,
    pub rule: String,
    pub kind: RuleKind,
    /// Event time (stream rules) or evaluation time (periodic rules), epoch ms.
    pub time: Millis,
    /// Cooldown key within the rule, e.g. `BTC` or `0x...:ETH`.
    pub subject: String,
    pub text: String,
    /// The matched event or state as JSON, plus wallet label and tags.
    pub data: serde_json::Value,
    pub channels: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RuleSummary {
    pub name: String,
    pub kind: RuleKind,
    pub enabled: bool,
    pub periodic: bool,
    pub channels: Vec<String>,
    pub cooldown_secs: u64,
    pub filters: Filters,
}

#[derive(Clone, Debug, Serialize)]
pub struct ChannelSummary {
    pub name: String,
    pub kind: ChannelKind,
    pub rate_per_min: u32,
    pub queue_size: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChannelStats {
    pub name: String,
    pub kind: ChannelKind,
    pub enqueued: u64,
    pub delivered: u64,
    /// Gave up after retries, or a non-retryable response.
    pub failed: u64,
    /// Queue full, or still queued at shutdown.
    pub dropped: u64,
    /// Retry attempts (429, 5xx, transport errors).
    pub retries: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AlertStats {
    pub fired: u64,
    pub suppressed: u64,
    /// Stream events skipped because the subscriber fell behind.
    pub lagged: u64,
    pub events: u64,
    pub periodic_runs: u64,
    pub channels: Vec<ChannelStats>,
}

#[derive(Debug, Default)]
pub(crate) struct Cooldown {
    /// `(rule name, subject)` to the time the cooldown ends; names survive a reconfigure, indexes do not.
    until: HashMap<(String, String), Millis>,
    full_prunes: u64,
}

impl Cooldown {
    /// `true` (and start the cooldown) if `rule`/`subject` may fire at `now`.
    pub fn allow(&mut self, rule: &str, subject: &str, now: Millis, cooldown_ms: Millis) -> bool {
        if cooldown_ms <= 0 {
            return true;
        }
        let key = (rule.to_owned(), subject.to_owned());
        if self.until.get(&key).is_some_and(|u| now < *u) {
            return false;
        }
        self.until.insert(key, now.saturating_add(cooldown_ms));
        if self.until.len() > COOLDOWN_MAX {
            self.full_prunes += 1;
            self.prune(now);
        }
        true
    }

    /// Drops expired entries, then the soonest-ending ones down to `COOLDOWN_LOW` if still over the cap.
    pub fn prune(&mut self, now: Millis) {
        let over = self.until.len() > COOLDOWN_MAX;
        self.until.retain(|_, u| *u > now);
        let n = self.until.len();
        if over && n > COOLDOWN_LOW {
            let mut ends: Vec<Millis> = self.until.values().copied().collect();
            let (_, cut, _) = ends.select_nth_unstable(n - COOLDOWN_LOW - 1);
            let cut = *cut;
            self.until.retain(|_, u| *u > cut);
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.until.len()
    }
}

/// Dropping the last handle closes the queue; its worker delivers what is queued, then stops.
#[derive(Debug)]
struct ChannelHandle {
    cfg: ChannelConfig,
    tx: mpsc::Sender<Arc<Outgoing>>,
    counters: Arc<Counters>,
}

/// A channel that needs a worker: its config, queue receiver and counters.
pub(crate) type NewChannel = (ChannelConfig, mpsc::Receiver<Arc<Outgoing>>, Arc<Counters>);

/// One configuration; `Rule::channel_idx` indexes `channels`.
#[derive(Debug, Default)]
struct Active {
    rules: Vec<Rule>,
    channels: Vec<Arc<ChannelHandle>>,
}

impl Active {
    /// Reuses the handle (queue and worker) of every channel whose name and config are unchanged.
    fn build(cfg: &AlertsConfig, old: &[Arc<ChannelHandle>]) -> (Self, Vec<NewChannel>) {
        let mut fresh = Vec::new();
        let channels = cfg
            .channels
            .iter()
            .map(|c| {
                if let Some(h) = old.iter().find(|h| h.cfg == *c) {
                    return Arc::clone(h);
                }
                let (tx, rx) = mpsc::channel(c.queue_size);
                let counters = Arc::new(Counters::default());
                fresh.push((c.clone(), rx, Arc::clone(&counters)));
                Arc::new(ChannelHandle {
                    cfg: c.clone(),
                    tx,
                    counters,
                })
            })
            .collect();
        let active = Self {
            rules: cfg.rules.clone(),
            channels,
        };
        (active, fresh)
    }

    fn any_enabled(&self, periodic: bool) -> bool {
        self.rules
            .iter()
            .any(|r| r.enabled && r.kind.is_periodic() == periodic)
    }
}

/// One arming of one alert: a re-arm moves `armed_ms`, so it is a new key.
type Generation = (String, Millis);

fn generation(a: &PriceAlert) -> Generation {
    (a.id.clone(), a.armed_ms)
}

#[derive(Debug, Default)]
struct PriceBook {
    armed: Vec<PriceAlert>,
    /// Fired here but maybe not yet saved as triggered; never armed again.
    fired: HashSet<Generation>,
}

/// What a reconfigure needs to start workers for new channels.
#[derive(Debug)]
struct Spawner {
    client: Option<reqwest::Client>,
    retry: RetryPolicy,
    shutdown: watch::Receiver<bool>,
}

impl Spawner {
    fn start(&self, (cfg, rx, counters): NewChannel) -> JoinHandle<()> {
        tokio::spawn(run_channel(
            cfg,
            rx,
            counters,
            self.client.clone(),
            self.retry,
            self.shutdown.clone(),
        ))
    }
}

#[derive(Debug)]
pub(crate) struct Engine {
    active: RwLock<Arc<Active>>,
    spawner: Option<Spawner>,
    cooldown: Mutex<Cooldown>,
    recent: Mutex<VecDeque<FiredAlert>>,
    next_id: AtomicU64,
    fired: AtomicU64,
    suppressed: AtomicU64,
    lagged: AtomicU64,
    events: AtomicU64,
    periodic_runs: AtomicU64,
    handles: Mutex<Vec<JoinHandle<()>>>,
    prices: Mutex<PriceBook>,
    /// Dropped when the price loop stops, which ends the receiver after the last fire.
    price_tx: Mutex<Option<mpsc::UnboundedSender<PriceFire>>>,
    price_rx: Mutex<Option<mpsc::UnboundedReceiver<PriceFire>>>,
}

fn load(c: &AtomicU64) -> u64 {
    c.load(Ordering::Relaxed)
}

fn add(c: &AtomicU64, n: u64) {
    c.fetch_add(n, Ordering::Relaxed);
}

impl Engine {
    /// One new channel per entry of `cfg.channels`, same order.
    pub(crate) fn new(cfg: &AlertsConfig) -> (Self, Vec<NewChannel>) {
        let (active, fresh) = Active::build(cfg, &[]);
        let (price_tx, price_rx) = mpsc::unbounded_channel();
        let engine = Self {
            active: RwLock::new(Arc::new(active)),
            spawner: None,
            cooldown: Mutex::new(Cooldown::default()),
            recent: Mutex::new(VecDeque::with_capacity(64)),
            next_id: AtomicU64::new(1),
            fired: AtomicU64::new(0),
            suppressed: AtomicU64::new(0),
            lagged: AtomicU64::new(0),
            events: AtomicU64::new(0),
            periodic_runs: AtomicU64::new(0),
            handles: Mutex::new(Vec::new()),
            prices: Mutex::new(PriceBook::default()),
            price_tx: Mutex::new(Some(price_tx)),
            price_rx: Mutex::new(Some(price_rx)),
        };
        (engine, fresh)
    }

    fn snapshot(&self) -> Arc<Active> {
        Arc::clone(&self.active.read())
    }

    /// Swaps in `cfg`; returns the channels that need a worker.
    pub(crate) fn reconfigure(&self, cfg: &AlertsConfig) -> Vec<NewChannel> {
        let mut active = self.active.write();
        let (next, fresh) = Active::build(cfg, &active.channels);
        *active = Arc::new(next);
        fresh
    }

    fn wants(&self, periodic: bool) -> bool {
        self.active.read().any_enabled(periodic)
    }

    pub(crate) fn handle_event(&self, store: &Store, ev: &hldl_core::StreamEvent, now: Millis) {
        let active = self.snapshot();
        if !active.any_enabled(false) {
            return;
        }
        add(&self.events, 1);
        let found = eval_event(&active.rules, ev, store);
        self.fire(&active, found, now);
    }

    pub(crate) fn run_periodic(&self, store: &Store, now: Millis) {
        let active = self.snapshot();
        add(&self.periodic_runs, 1);
        let found = eval_periodic(&active.rules, store, now);
        self.fire(&active, found, now);
        self.cooldown.lock().prune(now);
    }

    /// Never blocks.
    fn fire(&self, active: &Active, found: Vec<Candidate>, now: Millis) {
        for c in found {
            let Some(rule) = active.rules.get(c.rule) else {
                continue;
            };
            let cooldown_ms = Millis::try_from(rule.cooldown_secs)
                .unwrap_or(Millis::MAX)
                .saturating_mul(1_000);
            if !self
                .cooldown
                .lock()
                .allow(&rule.name, &c.subject, now, cooldown_ms)
            {
                add(&self.suppressed, 1);
                continue;
            }
            let alert = FiredAlert {
                id: self.next_id.fetch_add(1, Ordering::Relaxed),
                rule: rule.name.clone(),
                kind: rule.kind,
                time: c.time,
                subject: c.subject,
                text: c.message.plain(),
                data: c.data,
                channels: rule.channels.clone(),
            };
            tracing::debug!(rule = %alert.rule, subject = %alert.subject, "alert fired");
            add(&self.fired, 1);
            {
                let mut recent = self.recent.lock();
                if recent.len() >= RECENT_MAX {
                    recent.pop_front();
                }
                recent.push_back(alert.clone());
            }
            let out = Arc::new(Outgoing::new(alert, c.message));
            for &i in &rule.channel_idx {
                let Some(ch) = active.channels.get(i) else {
                    continue;
                };
                match ch.tx.try_send(Arc::clone(&out)) {
                    Ok(()) => add(&ch.counters.enqueued, 1),
                    Err(_) => {
                        add(&ch.counters.dropped, 1);
                        tracing::warn!(channel = %ch.cfg.name, rule = %out.alert.rule, "alert queue full or closed; alert dropped");
                    }
                }
            }
        }
    }

    /// Arms the armed alerts of `list`, except generations that already fired.
    pub(crate) fn set_price_alerts(&self, list: &[PriceAlert]) {
        let mut book = self.prices.lock();
        let live: HashSet<Generation> = list
            .iter()
            .filter(|a| a.is_armed())
            .map(generation)
            .collect();
        book.fired.retain(|g| live.contains(g));
        let armed = list
            .iter()
            .filter(|a| a.is_armed() && !book.fired.contains(&generation(a)))
            .cloned()
            .collect();
        book.armed = armed;
    }

    fn has_price_alerts(&self) -> bool {
        !self.prices.lock().armed.is_empty()
    }

    /// Fires every armed alert whose level the mid reached; each generation fires once.
    pub(crate) fn run_prices(&self, store: &Store, now: Millis) {
        let due: Vec<(PriceAlert, f64)> = {
            let mut book = self.prices.lock();
            if book.armed.is_empty() {
                return;
            }
            let mut due = Vec::new();
            {
                let mids = store.mids.read();
                book.armed.retain(|a| {
                    let mid = mids
                        .get(a.coin.as_str())
                        .copied()
                        .filter(|m| m.is_finite() && *m > 0.0);
                    match mid {
                        Some(px) if a.direction.reached(a.price, px) => {
                            due.push((a.clone(), px));
                            false
                        }
                        _ => true,
                    }
                });
            }
            for (a, _) in &due {
                book.fired.insert(generation(a));
            }
            due
        };
        if due.is_empty() {
            return;
        }
        let active = self.snapshot();
        for (mut a, px) in due {
            let message = Message {
                title: a.text(px),
                lines: Vec::new(),
            };
            a.state = PriceAlertState::Triggered;
            a.triggered_ms = Some(now);
            a.triggered_px = Some(px);
            tracing::debug!(coin = %a.coin, "price alert fired");
            let targets: Vec<&Arc<ChannelHandle>> = a
                .channels
                .iter()
                .filter_map(|c| {
                    active
                        .channels
                        .iter()
                        .find(|h| h.cfg.name == c.channel_name())
                })
                .collect();
            if !targets.is_empty() {
                let out = Arc::new(Outgoing::new(
                    FiredAlert {
                        id: self.next_id.fetch_add(1, Ordering::Relaxed),
                        rule: PRICE_RULE.to_owned(),
                        kind: RuleKind::PriceAlert,
                        time: now,
                        subject: a.coin.clone(),
                        text: message.plain(),
                        data: serde_json::Value::Null,
                        channels: targets.iter().map(|h| h.cfg.name.clone()).collect(),
                    },
                    message,
                ));
                for ch in targets {
                    match ch.tx.try_send(Arc::clone(&out)) {
                        Ok(()) => add(&ch.counters.enqueued, 1),
                        Err(_) => {
                            add(&ch.counters.dropped, 1);
                            tracing::warn!(channel = %ch.cfg.name, "alert queue full or closed; price alert dropped");
                        }
                    }
                }
            }
            if let Some(tx) = self.price_tx.lock().as_ref() {
                let _ = tx.send(PriceFire {
                    alert: a,
                    px,
                    time: now,
                });
            }
        }
    }

    fn recent(&self, n: usize) -> Vec<FiredAlert> {
        self.recent
            .lock()
            .iter()
            .rev()
            .take(n.min(RECENT_MAX))
            .cloned()
            .collect()
    }

    fn stats(&self) -> AlertStats {
        AlertStats {
            fired: load(&self.fired),
            suppressed: load(&self.suppressed),
            lagged: load(&self.lagged),
            events: load(&self.events),
            periodic_runs: load(&self.periodic_runs),
            channels: self
                .snapshot()
                .channels
                .iter()
                .map(|c| ChannelStats {
                    name: c.cfg.name.clone(),
                    kind: c.cfg.kind,
                    enqueued: load(&c.counters.enqueued),
                    delivered: load(&c.counters.delivered),
                    failed: load(&c.counters.failed),
                    dropped: load(&c.counters.dropped),
                    retries: load(&c.counters.retries),
                })
                .collect(),
        }
    }
}

/// Cheap to clone; every clone reads the same state.
#[derive(Clone, Debug)]
pub struct Alerts {
    engine: Arc<Engine>,
}

impl Alerts {
    /// A second call on any clone returns an empty list.
    #[must_use]
    pub fn handles(self) -> Vec<JoinHandle<()>> {
        std::mem::take(&mut *self.engine.handles.lock())
    }

    /// Newest first, at most `n` (and at most [`RECENT_MAX`]).
    #[must_use]
    pub fn recent(&self, n: usize) -> Vec<FiredAlert> {
        self.engine.recent(n)
    }

    /// Holds no secret and no URL.
    #[must_use]
    pub fn rules(&self) -> Vec<RuleSummary> {
        self.engine
            .snapshot()
            .rules
            .iter()
            .map(|r| RuleSummary {
                name: r.name.clone(),
                kind: r.kind,
                enabled: r.enabled,
                periodic: r.kind.is_periodic(),
                channels: r.channels.clone(),
                cooldown_secs: r.cooldown_secs,
                filters: r.filters.clone(),
            })
            .collect()
    }

    #[must_use]
    pub fn channels(&self) -> Vec<ChannelSummary> {
        self.engine
            .snapshot()
            .channels
            .iter()
            .map(|c| ChannelSummary {
                name: c.cfg.name.clone(),
                kind: c.cfg.kind,
                rate_per_min: c.cfg.rate_per_min,
                queue_size: c.cfg.queue_size,
            })
            .collect()
    }

    /// Applies a new configuration without a restart. Channels whose name and settings are
    /// unchanged keep their queue and worker; a removed or changed channel's worker delivers
    /// what it already holds, then stops. Cooldowns are kept per rule name. Must be called
    /// inside a Tokio runtime.
    pub fn reconfigure(&self, cfg: &AlertsConfig) {
        let fresh = self.engine.reconfigure(cfg);
        if let Some(sp) = &self.engine.spawner {
            for ch in fresh {
                // Detached: the worker stops on the shutdown signal or when its queue closes.
                drop(sp.start(ch));
            }
        }
        let active = self.engine.snapshot();
        tracing::info!(
            rules = active.rules.len(),
            enabled = active.rules.iter().filter(|r| r.enabled).count(),
            channels = active.channels.len(),
            "alerts reconfigured"
        );
    }

    #[must_use]
    pub fn stats(&self) -> AlertStats {
        self.engine.stats()
    }

    /// Replaces the price alerts the engine watches. A generation that already fired is never
    /// armed again, even while its `triggered` state is not yet saved.
    pub fn set_price_alerts(&self, list: &[PriceAlert]) {
        self.engine.set_price_alerts(list);
    }

    /// Every fired price alert, in order; it ends once the price loop stopped on shutdown and
    /// every fire was read. The first call on any clone takes it.
    #[must_use]
    pub fn take_price_fires(&self) -> Option<mpsc::UnboundedReceiver<PriceFire>> {
        self.engine.price_rx.lock().take()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    pub periodic: Duration,
    pub price: Duration,
    pub retry: RetryPolicy,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            periodic: PERIODIC_INTERVAL,
            price: PRICE_INTERVAL,
            retry: RetryPolicy::default(),
        }
    }
}

/// Must be called inside a Tokio runtime; subscribes to `store` before returning.
#[must_use]
pub fn spawn(store: Arc<Store>, cfg: AlertsConfig, shutdown: watch::Receiver<bool>) -> Alerts {
    spawn_with(store, &cfg, shutdown, Timing::default())
}

pub(crate) fn spawn_with(
    store: Arc<Store>,
    cfg: &AlertsConfig,
    shutdown: watch::Receiver<bool>,
    timing: Timing,
) -> Alerts {
    let (mut engine, fresh) = Engine::new(cfg);
    let client = match http_client() {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::error!(error = %e, "alerts: HTTP client unavailable; every delivery will fail");
            None
        }
    };
    let spawner = Spawner {
        client,
        retry: timing.retry,
        shutdown: shutdown.clone(),
    };
    let mut handles: Vec<JoinHandle<()>> = fresh.into_iter().map(|c| spawner.start(c)).collect();
    engine.spawner = Some(spawner);
    let engine = Arc::new(engine);
    // Both loops always run so a reconfigure can add either kind of rule; each skips work while it has no rule.
    let rx = store.subscribe();
    handles.push(tokio::spawn(event_loop(
        Arc::clone(&engine),
        Arc::clone(&store),
        rx,
        shutdown.clone(),
    )));
    handles.push(tokio::spawn(periodic_loop(
        Arc::clone(&engine),
        Arc::clone(&store),
        timing.periodic,
        shutdown.clone(),
    )));
    handles.push(tokio::spawn(price_loop(
        Arc::clone(&engine),
        Arc::clone(&store),
        timing.price,
        shutdown,
    )));
    {
        let active = engine.snapshot();
        tracing::info!(
            rules = active.rules.len(),
            enabled = active.rules.iter().filter(|r| r.enabled).count(),
            channels = active.channels.len(),
            "alerts engine started"
        );
    }
    *engine.handles.lock() = handles;
    Alerts { engine }
}

async fn event_loop(
    engine: Arc<Engine>,
    store: Arc<Store>,
    mut rx: broadcast::Receiver<hldl_core::StreamEvent>,
    mut shutdown: watch::Receiver<bool>,
) {
    loop {
        let ev = tokio::select! {
            biased;
            () = shutdown_signal(&mut shutdown) => return,
            ev = rx.recv() => ev,
        };
        match ev {
            Ok(ev) => engine.handle_event(&store, &ev, now_ms()),
            Err(broadcast::error::RecvError::Lagged(n)) => {
                add(&engine.lagged, n);
                tracing::warn!(skipped = n, "alerts: event stream lagged; events skipped");
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

async fn periodic_loop(
    engine: Arc<Engine>,
    store: Arc<Store>,
    period: Duration,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            biased;
            () = shutdown_signal(&mut shutdown) => return,
            _ = tick.tick() => {}
        }
        if !engine.wants(true) {
            continue;
        }
        let (e, s) = (Arc::clone(&engine), Arc::clone(&store));
        if let Err(err) = tokio::task::spawn_blocking(move || e.run_periodic(&s, now_ms())).await {
            tracing::error!(error = %err, "alerts: periodic evaluation panicked");
        }
    }
}

async fn price_loop(
    engine: Arc<Engine>,
    store: Arc<Store>,
    period: Duration,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut tick = tokio::time::interval(period);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            () = shutdown_signal(&mut shutdown) => break,
            _ = tick.tick() => {}
        }
        if engine.has_price_alerts() {
            engine.run_prices(&store, now_ms());
        }
    }
    engine.price_tx.lock().take();
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::time::Instant;

    use hldl_core::{Exchange, Side, StreamEvent};

    use super::*;
    use crate::{
        config::tests::{env, parse},
        deliver::tests::stub,
        rules::tests::{liq, store},
    };

    fn engine(rules: &str) -> (Engine, Vec<mpsc::Receiver<Arc<Outgoing>>>) {
        let (e, fresh) = Engine::new(&parse(rules).unwrap());
        (e, fresh.into_iter().map(|(_, rx, _)| rx).collect())
    }

    const LIQ_RULE: &str = "[[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"tg\", \"hook\"]\ncooldown_secs = 60\n";

    fn ev(coin: &str) -> StreamEvent {
        StreamEvent::Liquidation(liq(coin, Side::Long, 1e6, Exchange::Hyperliquid))
    }

    #[test]
    fn cooldown_is_per_rule_and_subject() {
        let mut c = Cooldown::default();
        assert!(c.allow("a", "BTC", 0, 1_000));
        assert!(!c.allow("a", "BTC", 999, 1_000));
        assert!(c.allow("a", "ETH", 999, 1_000), "other subject");
        assert!(c.allow("b", "BTC", 999, 1_000), "other rule");
        assert!(c.allow("a", "BTC", 1_000, 1_000), "cooldown over");
        assert!(
            c.allow("c", "X", 0, 0) && c.allow("c", "X", 0, 0),
            "zero cooldown"
        );
        assert_eq!(c.len(), 3, "zero-cooldown fires are not stored");
        c.prune(10_000);
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn cooldown_map_is_bounded() {
        let mut c = Cooldown::default();
        for i in 0..(COOLDOWN_MAX + 500) {
            let now = Millis::try_from(i).unwrap();
            assert!(c.allow("r", &i.to_string(), now, 1_000_000));
        }
        assert!(c.len() <= COOLDOWN_MAX, "{}", c.len());
    }

    #[test]
    fn cooldown_pruning_is_amortised() {
        let mut c = Cooldown::default();
        let mut i: usize = 0;
        let mut insert = |c: &mut Cooldown| {
            let now = Millis::try_from(i).unwrap();
            assert!(c.allow("r", &i.to_string(), now, 10_000_000));
            i += 1;
        };
        for _ in 0..COOLDOWN_MAX {
            insert(&mut c);
        }
        assert_eq!(c.full_prunes, 0);
        insert(&mut c);
        assert_eq!(c.full_prunes, 1);
        assert_eq!(c.len(), COOLDOWN_LOW);
        for _ in 0..(COOLDOWN_MAX - COOLDOWN_LOW) {
            insert(&mut c);
        }
        assert_eq!(c.full_prunes, 1);
        assert_eq!(c.len(), COOLDOWN_MAX);
        insert(&mut c);
        assert_eq!(c.full_prunes, 2);
        assert_eq!(c.len(), COOLDOWN_LOW);
        let last = (i - 1).to_string();
        assert!(c.until.contains_key(&("r".to_owned(), last)));
        assert!(!c.until.contains_key(&("r".to_owned(), "0".to_owned())));
    }

    #[test]
    fn engine_applies_cooldown_records_and_queues() {
        let (e, mut rx) = engine(LIQ_RULE);
        let s = store();
        e.handle_event(&s, &ev("BTC"), 0);
        e.handle_event(&s, &ev("BTC"), 30_000);
        e.handle_event(&s, &ev("ETH"), 30_000);
        e.handle_event(&s, &ev("BTC"), 60_000);
        let st = e.stats();
        assert_eq!((st.fired, st.suppressed, st.events), (3, 1, 4));
        let recent = e.recent(10);
        assert_eq!(recent.len(), 3);
        assert!(recent[0].id > recent[1].id, "newest first");
        assert_eq!(recent[1].subject, "hyperliquid:ETH:long");
        assert_eq!(recent[0].channels, ["tg", "hook"]);
        assert!(
            recent[0]
                .text
                .starts_with("Liquidation: BTC long $1,000,000")
        );
        assert_eq!(e.recent(1).len(), 1);
        assert_eq!(rx[0].try_recv().unwrap().alert.rule, "l");
        assert!(rx[1].try_recv().is_err());
        assert!(rx[2].try_recv().is_ok());
        assert_eq!(st.channels[0].enqueued, 3);
        assert_eq!(st.channels[1].enqueued, 0);
    }

    #[test]
    fn recent_ring_is_bounded() {
        let (e, _rx) = engine(
            "[[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"discord\"]\ncooldown_secs = 0\n",
        );
        let s = store();
        for _ in 0..(RECENT_MAX + 10) {
            e.handle_event(&s, &ev("BTC"), 0);
        }
        assert_eq!(e.recent(usize::MAX).len(), RECENT_MAX);
        assert_eq!(
            e.recent(usize::MAX)[0].id,
            u64::try_from(RECENT_MAX + 10).unwrap()
        );
    }

    #[test]
    fn full_queue_drops_and_counts() {
        let text = "[[channel]]\nname = \"tiny\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\nqueue_size = 2\n\
             [[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"tiny\"]\ncooldown_secs = 0\n";
        let cfg = AlertsConfig::parse_with_env(text, env).unwrap();
        let (e, _rx) = Engine::new(&cfg);
        let s = store();
        for _ in 0..5 {
            e.handle_event(&s, &ev("BTC"), 0);
        }
        let st = e.stats();
        assert_eq!(st.fired, 5);
        assert_eq!(st.channels[0].enqueued, 2);
        assert_eq!(st.channels[0].dropped, 3);
    }

    #[test]
    fn summaries_hold_no_secrets() {
        let cfg = parse(&format!(
            "{LIQ_RULE}[[rule]]\nname = \"f\"\nkind = \"funding\"\nchannels = [\"discord\"]\nmin_abs_hourly = 0.001\nenabled = false\n"
        ))
        .unwrap();
        let (e, _rx) = Engine::new(&cfg);
        let alerts = Alerts {
            engine: Arc::new(e),
        };
        let rules = serde_json::to_string(&alerts.rules()).unwrap();
        let channels = serde_json::to_string(&alerts.channels()).unwrap();
        let stats = serde_json::to_string(&alerts.stats()).unwrap();
        let dbg = format!("{alerts:?}");
        for text in [&rules, &channels, &stats, &dbg] {
            for secret in [
                crate::config::tests::TOKEN,
                crate::config::tests::HOOK_SECRET,
                "secret-path",
                "hunter2",
                "discord.com",
                "hooks.example.com",
            ] {
                assert!(!text.contains(secret), "{secret} leaked: {text}");
            }
        }
        let v: serde_json::Value = serde_json::from_str(&rules).unwrap();
        assert_eq!(v[0]["name"], "l");
        assert_eq!(v[0]["periodic"], false);
        assert_eq!(v[1]["periodic"], true);
        assert_eq!(v[1]["enabled"], false);
        assert_eq!(v[1]["filters"]["min_abs_hourly"], 0.001);
        assert!(v[0]["filters"].as_object().unwrap().is_empty());
    }

    fn fast_timing() -> Timing {
        Timing {
            periodic: Duration::from_millis(50),
            price: Duration::from_millis(20),
            retry: RetryPolicy {
                attempts: 2,
                base: Duration::from_millis(5),
                max_wait: Duration::from_millis(20),
            },
        }
    }

    async fn wait_for(mut f: impl FnMut() -> bool) {
        let t0 = Instant::now();
        while !f() {
            assert!(
                t0.elapsed() < Duration::from_secs(5),
                "condition not met in 5 s"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn end_to_end_event_to_webhook_and_shutdown() {
        let (base, seen) = stub(vec![(200, vec![], "{}".to_owned())]);
        let url = format!("{base}/hook");
        let text = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"URL\"\n\
                    [[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"w\"]\n";
        let cfg =
            AlertsConfig::parse_with_env(text, |k| (k == "URL").then(|| url.clone())).unwrap();
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let alerts = spawn_with(Arc::clone(&s), &cfg, rx, fast_timing());
        s.ingest_liquidation(liq("BTC", Side::Short, 3e6, Exchange::Bybit));
        wait_for(|| alerts.stats().channels[0].delivered == 1).await;
        let body: serde_json::Value = serde_json::from_str(&seen.lock().unwrap()[0].body).unwrap();
        assert_eq!(body["rule"], "l");
        assert_eq!(body["subject"], "bybit:BTC:short");
        assert_eq!(alerts.recent(5).len(), 1);

        let handles = alerts.clone().handles();
        assert_eq!(
            handles.len(),
            4,
            "one channel worker, the event, periodic and price loops"
        );
        assert!(alerts.clone().handles().is_empty(), "taken once");
        tx.send(true).unwrap();
        for h in handles {
            tokio::time::timeout(Duration::from_secs(2), h)
                .await
                .expect("task stops on shutdown")
                .unwrap();
        }
    }

    #[tokio::test]
    async fn reconfigure_adds_a_channel_and_keeps_unchanged_ones() {
        let (a, seen_a) = stub(vec![(200, vec![], "{}".to_owned())]);
        let (b, seen_b) = stub(vec![(200, vec![], "{}".to_owned())]);
        let env = |k: &str| match k {
            "A" => Some(format!("{a}/a")),
            "B" => Some(format!("{b}/b")),
            _ => None,
        };
        let one = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"A\"\n\
                   [[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"w\"]\ncooldown_secs = 0\n";
        let two = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"A\"\n\
                   [[channel]]\nname = \"w2\"\nkind = \"webhook\"\nurl_env = \"B\"\n\
                   [[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"w\", \"w2\"]\ncooldown_secs = 0\n";
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let alerts = spawn_with(
            Arc::clone(&s),
            &AlertsConfig::parse_with_env(one, env).unwrap(),
            rx,
            fast_timing(),
        );
        s.ingest_liquidation(liq("BTC", Side::Long, 1e6, Exchange::Hyperliquid));
        wait_for(|| alerts.stats().channels[0].delivered == 1).await;

        alerts.reconfigure(&AlertsConfig::parse_with_env(two, env).unwrap());
        let names: Vec<String> = alerts.channels().into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["w", "w2"]);
        assert_eq!(
            alerts.stats().channels[0].enqueued,
            1,
            "the unchanged channel keeps its queue, worker and counters"
        );
        s.ingest_liquidation(liq("ETH", Side::Long, 1e6, Exchange::Hyperliquid));
        wait_for(|| {
            let st = alerts.stats();
            st.channels[0].delivered == 2 && st.channels[1].delivered == 1
        })
        .await;
        assert_eq!(seen_a.lock().unwrap().len(), 2);
        let body: serde_json::Value =
            serde_json::from_str(&seen_b.lock().unwrap()[0].body).unwrap();
        assert_eq!(body["subject"], "hyperliquid:ETH:long");

        alerts.reconfigure(&AlertsConfig::default());
        assert!(alerts.rules().is_empty() && alerts.stats().channels.is_empty());
        s.ingest_liquidation(liq("SOL", Side::Long, 1e6, Exchange::Hyperliquid));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(alerts.stats().fired, 2, "no rule left to fire");
        tx.send(true).unwrap();
    }

    #[tokio::test]
    async fn periodic_rules_run_on_a_timer_and_stop_on_sender_drop() {
        let cfg = parse(
            "[[rule]]\nname = \"f\"\nkind = \"funding\"\nchannels = [\"discord\"]\nmin_abs_hourly = 0.001\n",
        )
        .unwrap();
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let alerts = spawn_with(Arc::clone(&s), &cfg, rx, fast_timing());
        wait_for(|| alerts.stats().periodic_runs >= 2).await;
        let handles = alerts.clone().handles();
        assert_eq!(
            handles.len(),
            6,
            "three channel workers, the event, periodic and price loops"
        );
        drop(tx);
        for h in handles {
            tokio::time::timeout(Duration::from_secs(2), h)
                .await
                .expect("task stops when the sender is dropped")
                .unwrap();
        }
    }

    #[tokio::test]
    async fn lagged_subscriber_counts_and_continues() {
        let cfg = parse(LIQ_RULE).unwrap();
        let s = Arc::new(Store::new(hldl_core::StoreConfig {
            stream_capacity: 2,
            ..hldl_core::StoreConfig::default()
        }));
        let (engine, _rx) = Engine::new(&cfg);
        let engine = Arc::new(engine);
        let rx = s.subscribe();
        for i in 0..10 {
            s.ingest_liquidation(liq(
                &format!("C{i}"),
                Side::Long,
                1e6,
                Exchange::Hyperliquid,
            ));
        }
        let (tx, shutdown) = watch::channel(false);
        let task = tokio::spawn(event_loop(
            Arc::clone(&engine),
            Arc::clone(&s),
            rx,
            shutdown,
        ));
        wait_for(|| engine.stats().events == 2).await;
        assert_eq!(engine.stats().lagged, 8);
        s.ingest_liquidation(liq("LATE", Side::Long, 1e6, Exchange::Hyperliquid));
        wait_for(|| engine.stats().events == 3).await;
        tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn queued_alerts_are_counted_dropped_at_shutdown() {
        // Port 9 on loopback refuses connections.
        let text = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"URL\"\n\
                    [[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"w\"]\ncooldown_secs = 0\n";
        let cfg = AlertsConfig::parse_with_env(text, |k| {
            (k == "URL").then(|| "http://127.0.0.1:9/x".to_owned())
        })
        .unwrap();
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let timing = Timing {
            periodic: Duration::from_secs(60),
            price: Duration::from_secs(1),
            retry: RetryPolicy {
                attempts: 2,
                base: Duration::from_secs(30),
                max_wait: Duration::from_secs(30),
            },
        };
        let alerts = spawn_with(Arc::clone(&s), &cfg, rx, timing);
        for _ in 0..4 {
            s.ingest_liquidation(liq("BTC", Side::Long, 1e6, Exchange::Hyperliquid));
        }
        wait_for(|| alerts.stats().channels[0].retries == 1).await;
        tx.send(true).unwrap();
        for h in alerts.clone().handles() {
            tokio::time::timeout(Duration::from_secs(2), h)
                .await
                .unwrap()
                .unwrap();
        }
        let st = &alerts.stats().channels[0];
        assert_eq!(st.enqueued, 4);
        assert_eq!(st.dropped, 4, "in-flight one plus three queued");
        assert_eq!(st.delivered + st.failed, 0);
    }

    fn btc_eth() -> (PriceAlert, PriceAlert) {
        use crate::price::{Direction, tests::alert};
        (
            alert("0123456789abcdef", "BTC", 45_000.0, Direction::Above),
            alert("1111111111111111", "ETH", 3_000.0, Direction::Below),
        )
    }

    #[test]
    fn price_alert_fires_once_at_the_level_and_never_on_the_wrong_side() {
        use hldl_core::Coin;
        let (e, _rx) = Engine::new(&AlertsConfig::default());
        let mut fires = e.price_rx.lock().take().unwrap();
        let s = store();
        let (btc, eth) = btc_eth();
        e.set_price_alerts(&[btc.clone(), eth.clone()]);
        s.set_mids([(Coin::from("BTC"), 44_999.5), (Coin::from("ETH"), 3_000.5)]);
        e.run_prices(&s, 10);
        assert!(fires.try_recv().is_err(), "neither level reached");

        s.set_mids([(Coin::from("BTC"), 45_000.0), (Coin::from("ETH"), 3_500.0)]);
        e.run_prices(&s, 20);
        let f = fires.try_recv().unwrap();
        assert_eq!(
            (f.alert.id.as_str(), f.px, f.time),
            ("0123456789abcdef", 45_000.0, 20)
        );
        assert_eq!(f.alert.state, PriceAlertState::Triggered);
        assert_eq!(
            (f.alert.triggered_ms, f.alert.triggered_px),
            (Some(20), Some(45_000.0))
        );
        assert!(fires.try_recv().is_err(), "ETH moved away from its level");

        s.set_mids([(Coin::from("BTC"), 46_000.0)]);
        e.run_prices(&s, 30);
        e.set_price_alerts(&[btc.clone(), eth.clone()]);
        e.run_prices(&s, 40);
        assert!(
            fires.try_recv().is_err(),
            "an unsaved fire is not armed again"
        );
        assert_eq!(
            e.stats().fired,
            0,
            "price alerts stay out of the rule counters"
        );
        assert!(e.recent(10).is_empty());

        let mut again = btc;
        again.arm(Some(46_000.0), 50).unwrap();
        assert_eq!(again.direction, crate::price::Direction::Below);
        e.set_price_alerts(&[again, eth]);
        e.run_prices(&s, 60);
        assert!(
            fires.try_recv().is_err(),
            "re-armed below; the mid is above"
        );
        s.set_mids([(Coin::from("BTC"), 44_000.0), (Coin::from("ETH"), 3_000.0)]);
        e.run_prices(&s, 70);
        let ids: Vec<String> = std::iter::from_fn(|| fires.try_recv().ok())
            .map(|f| f.alert.id)
            .collect();
        assert_eq!(ids, ["0123456789abcdef", "1111111111111111"]);
    }

    #[test]
    fn price_alerts_ignore_mids_that_are_not_finite_or_not_above_zero() {
        use hldl_core::Coin;
        let (e, _rx) = Engine::new(&AlertsConfig::default());
        let mut fires = e.price_rx.lock().take().unwrap();
        let s = store();
        let (btc, eth) = btc_eth();
        e.set_price_alerts(&[btc, eth]);
        for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            s.set_mids([(Coin::from("BTC"), bad), (Coin::from("ETH"), bad)]);
            e.run_prices(&s, 10);
            assert!(fires.try_recv().is_err(), "mid {bad}");
        }
        s.set_mids([(Coin::from("ETH"), 2_999.5)]);
        e.run_prices(&s, 20);
        let f = fires.try_recv().unwrap();
        assert_eq!((f.alert.id.as_str(), f.px), ("1111111111111111", 2_999.5));
        assert_eq!(f.alert.state, PriceAlertState::Triggered);
    }

    #[tokio::test]
    async fn price_fires_end_after_the_last_fire_once_the_price_loop_stops() {
        use hldl_core::Coin;
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let alerts = spawn_with(Arc::clone(&s), &AlertsConfig::default(), rx, fast_timing());
        let mut fires = alerts.take_price_fires().unwrap();
        let (btc, _) = btc_eth();
        alerts.set_price_alerts(&[btc]);
        s.set_mids([(Coin::from("BTC"), 45_100.0)]);
        wait_for(|| !alerts.engine.prices.lock().fired.is_empty()).await;
        tx.send(true).unwrap();
        for h in alerts.clone().handles() {
            h.await.unwrap();
        }
        let f = tokio::time::timeout(Duration::from_secs(1), fires.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!((f.alert.id.as_str(), f.px), ("0123456789abcdef", 45_100.0));
        let end = tokio::time::timeout(Duration::from_secs(1), fires.recv())
            .await
            .unwrap();
        assert!(end.is_none(), "the receiver ends after the last fire");
    }

    #[tokio::test]
    async fn price_alert_reaches_configured_channels_only() {
        use hldl_core::Coin;

        use crate::{
            secret::Secret,
            ui::{Endpoints, UiChannel, UiDiscord, UiSettings, merge},
        };
        let (base, seen) = stub(vec![(204, vec![], String::new())]);
        let ui = UiSettings {
            discord: Some(UiDiscord {
                webhook_url: Secret::new(
                    "https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_-0123456789",
                ),
                mention_user_id: None,
            }),
            ..UiSettings::default()
        };
        let cfg = merge(&AlertsConfig::default(), &ui, &Endpoints::with_base(&base));
        let s = Arc::new(store());
        let (tx, rx) = watch::channel(false);
        let alerts = spawn_with(Arc::clone(&s), &cfg, rx, fast_timing());
        let mut fires = alerts.take_price_fires().unwrap();
        assert!(alerts.take_price_fires().is_none(), "taken once");
        let (mut btc, _) = btc_eth();
        btc.note = Some("breakout".to_owned());
        assert_eq!(btc.channels, [UiChannel::Telegram, UiChannel::Discord]);
        alerts.set_price_alerts(&[btc]);
        s.set_mids([(Coin::from("BTC"), 45_012.5)]);
        wait_for(|| alerts.stats().channels[0].delivered == 1).await;
        let got = seen.lock().unwrap().clone();
        assert_eq!(got.len(), 1, "Telegram is not configured, so it is skipped");
        let body: serde_json::Value = serde_json::from_str(&got[0].body).unwrap();
        assert_eq!(
            body["content"],
            "**BTC crossed above 45,000 (now 45,012.5) · breakout**\nrule: price-alert"
        );
        assert_eq!(body["allowed_mentions"], serde_json::json!({"parse": []}));
        let f = fires.recv().await.unwrap();
        assert_eq!(f.px, 45_012.5);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(fires.try_recv().is_err(), "fires once");
        assert_eq!(alerts.stats().channels[0].enqueued, 1);
        tx.send(true).unwrap();
    }
}
