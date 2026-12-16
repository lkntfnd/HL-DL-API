//! Engine: event and periodic loops, cooldowns, the recent-alert ring,
//! counters, and the per-channel queues.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use hldl_core::{Millis, Store, now_ms};
use parking_lot::Mutex;
use serde::Serialize;
use tokio::{
    sync::{broadcast, mpsc, watch},
    task::JoinHandle,
};

use crate::{
    config::{AlertsConfig, ChannelKind, Filters, Rule, RuleKind},
    deliver::{Counters, Outgoing, RetryPolicy, http_client, run_channel, shutdown_signal},
    rules::{Candidate, eval_event, eval_periodic},
};

/// Alerts kept for [`Alerts::recent`].
pub const RECENT_MAX: usize = 1_000;
/// Cooldown entries kept before the oldest are evicted.
const COOLDOWN_MAX: usize = 20_000;
/// Size a full cooldown map is cut back to (90 % of the cap), so the next
/// prune comes only after another `COOLDOWN_MAX - COOLDOWN_LOW` inserts.
const COOLDOWN_LOW: usize = COOLDOWN_MAX / 10 * 9;
/// Periodic rules run this often.
pub const PERIODIC_INTERVAL: Duration = Duration::from_secs(60);

/// One alert that passed its rule and cooldown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FiredAlert {
    /// Increasing per process.
    pub id: u64,
    pub rule: String,
    pub kind: RuleKind,
    /// Event time (stream rules) or evaluation time (periodic rules), epoch ms.
    pub time: Millis,
    /// Cooldown key within the rule, e.g. `BTC` or `0x…:ETH`.
    pub subject: String,
    /// Plain-text message.
    pub text: String,
    /// The matched event or state as JSON, plus wallet label and tags.
    pub data: serde_json::Value,
    /// Channel names the alert was queued to.
    pub channels: Vec<String>,
}

/// A rule as exposed read-only (no secrets, no URLs).
#[derive(Clone, Debug, Serialize)]
pub struct RuleSummary {
    pub name: String,
    pub kind: RuleKind,
    pub enabled: bool,
    /// `true` for rules evaluated every 60 s from store state.
    pub periodic: bool,
    pub channels: Vec<String>,
    pub cooldown_secs: u64,
    pub filters: Filters,
}

/// A channel as exposed read-only (name and kind only).
#[derive(Clone, Debug, Serialize)]
pub struct ChannelSummary {
    pub name: String,
    pub kind: ChannelKind,
    pub rate_per_min: u32,
    pub queue_size: usize,
}

/// Delivery counters of one channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ChannelStats {
    pub name: String,
    pub kind: ChannelKind,
    /// Alerts accepted into the queue.
    pub enqueued: u64,
    pub delivered: u64,
    /// Gave up after retries, or a non-retryable response.
    pub failed: u64,
    /// Queue full, or still queued at shutdown.
    pub dropped: u64,
    /// Retry attempts (429, 5xx, transport errors).
    pub retries: u64,
}

/// Engine counters.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AlertStats {
    /// Alerts that passed rule and cooldown.
    pub fired: u64,
    /// Matches held back by a cooldown.
    pub suppressed: u64,
    /// Stream events skipped because the subscriber fell behind.
    pub lagged: u64,
    /// Stream events evaluated.
    pub events: u64,
    /// Periodic evaluations run.
    pub periodic_runs: u64,
    pub channels: Vec<ChannelStats>,
}

/// Last fire time per rule and subject, bounded.
#[derive(Debug, Default)]
pub(crate) struct Cooldown {
    /// `(rule index, subject)` to the time the cooldown ends.
    until: HashMap<(usize, String), Millis>,
    /// Prunes run because the map went over the cap.
    full_prunes: u64,
}

impl Cooldown {
    /// `true` (and start the cooldown) if `rule`/`subject` may fire at `now`.
    pub fn allow(&mut self, rule: usize, subject: &str, now: Millis, cooldown_ms: Millis) -> bool {
        if cooldown_ms <= 0 {
            return true;
        }
        let key = (rule, subject.to_owned());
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

    /// Drop expired entries; if more than [`COOLDOWN_LOW`] remain and the map
    /// was over the cap, drop those ending soonest down to it. Linear time,
    /// and at most once per `COOLDOWN_MAX - COOLDOWN_LOW` inserts.
    pub fn prune(&mut self, now: Millis) {
        let over = self.until.len() > COOLDOWN_MAX;
        self.until.retain(|_, u| *u > now);
        let n = self.until.len();
        if over && n > COOLDOWN_LOW {
            let mut ends: Vec<Millis> = self.until.values().copied().collect();
            let (_, cut, _) = ends.select_nth_unstable(n - COOLDOWN_LOW - 1);
            let cut = *cut;
            // Entries ending at `cut` all go: the map may end a little below LOW.
            self.until.retain(|_, u| *u > cut);
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.until.len()
    }
}

#[derive(Debug)]
struct ChannelHandle {
    name: String,
    kind: ChannelKind,
    rate_per_min: u32,
    queue_size: usize,
    tx: mpsc::Sender<Arc<Outgoing>>,
    counters: Arc<Counters>,
}

#[derive(Debug)]
pub(crate) struct Engine {
    rules: Vec<Rule>,
    channels: Vec<ChannelHandle>,
    cooldown: Mutex<Cooldown>,
    recent: Mutex<VecDeque<FiredAlert>>,
    next_id: AtomicU64,
    fired: AtomicU64,
    suppressed: AtomicU64,
    lagged: AtomicU64,
    events: AtomicU64,
    periodic_runs: AtomicU64,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

fn load(c: &AtomicU64) -> u64 {
    c.load(Ordering::Relaxed)
}

fn add(c: &AtomicU64, n: u64) {
    c.fetch_add(n, Ordering::Relaxed);
}

impl Engine {
    /// Engine plus one queue receiver per channel (same order as `cfg.channels`).
    pub(crate) fn new(cfg: &AlertsConfig) -> (Self, Vec<mpsc::Receiver<Arc<Outgoing>>>) {
        let mut receivers = Vec::with_capacity(cfg.channels.len());
        let channels = cfg
            .channels
            .iter()
            .map(|c| {
                let (tx, rx) = mpsc::channel(c.queue_size);
                receivers.push(rx);
                ChannelHandle {
                    name: c.name.clone(),
                    kind: c.kind,
                    rate_per_min: c.rate_per_min,
                    queue_size: c.queue_size,
                    tx,
                    counters: Arc::new(Counters::default()),
                }
            })
            .collect();
        let engine = Self {
            rules: cfg.rules.clone(),
            channels,
            cooldown: Mutex::new(Cooldown::default()),
            recent: Mutex::new(VecDeque::with_capacity(64)),
            next_id: AtomicU64::new(1),
            fired: AtomicU64::new(0),
            suppressed: AtomicU64::new(0),
            lagged: AtomicU64::new(0),
            events: AtomicU64::new(0),
            periodic_runs: AtomicU64::new(0),
            handles: Mutex::new(Vec::new()),
        };
        (engine, receivers)
    }

    pub(crate) fn handle_event(&self, store: &Store, ev: &hldl_core::StreamEvent, now: Millis) {
        add(&self.events, 1);
        let found = eval_event(&self.rules, ev, store);
        self.fire(found, now);
    }

    pub(crate) fn run_periodic(&self, store: &Store, now: Millis) {
        add(&self.periodic_runs, 1);
        let found = eval_periodic(&self.rules, store, now);
        self.fire(found, now);
        self.cooldown.lock().prune(now);
    }

    /// Apply cooldowns, record, and queue to channels (never blocks).
    pub(crate) fn fire(&self, found: Vec<Candidate>, now: Millis) {
        for c in found {
            let Some(rule) = self.rules.get(c.rule) else {
                continue;
            };
            let cooldown_ms = Millis::try_from(rule.cooldown_secs)
                .unwrap_or(Millis::MAX)
                .saturating_mul(1_000);
            if !self
                .cooldown
                .lock()
                .allow(c.rule, &c.subject, now, cooldown_ms)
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
                let Some(ch) = self.channels.get(i) else {
                    continue;
                };
                match ch.tx.try_send(Arc::clone(&out)) {
                    Ok(()) => add(&ch.counters.enqueued, 1),
                    Err(_) => {
                        add(&ch.counters.dropped, 1);
                        tracing::warn!(channel = %ch.name, rule = %out.alert.rule, "alert queue full or closed; alert dropped");
                    }
                }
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
                .channels
                .iter()
                .map(|c| ChannelStats {
                    name: c.name.clone(),
                    kind: c.kind,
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

/// Handle to a running alerts engine. Cheap to clone; every clone reads the
/// same state.
#[derive(Clone, Debug)]
pub struct Alerts {
    engine: Arc<Engine>,
}

impl Alerts {
    /// The engine's task handles (event loop, periodic loop, one per channel)
    /// for the caller to await after signalling shutdown. A second call on
    /// any clone returns an empty list.
    #[must_use]
    pub fn handles(self) -> Vec<JoinHandle<()>> {
        std::mem::take(&mut *self.engine.handles.lock())
    }

    /// Newest first, at most `n` (and at most [`RECENT_MAX`]).
    #[must_use]
    pub fn recent(&self, n: usize) -> Vec<FiredAlert> {
        self.engine.recent(n)
    }

    /// Every configured rule, in file order. Holds no secret and no URL.
    #[must_use]
    pub fn rules(&self) -> Vec<RuleSummary> {
        self.engine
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

    /// Every configured channel: name, kind and limits only.
    #[must_use]
    pub fn channels(&self) -> Vec<ChannelSummary> {
        self.engine
            .channels
            .iter()
            .map(|c| ChannelSummary {
                name: c.name.clone(),
                kind: c.kind,
                rate_per_min: c.rate_per_min,
                queue_size: c.queue_size,
            })
            .collect()
    }

    #[must_use]
    pub fn stats(&self) -> AlertStats {
        self.engine.stats()
    }
}

/// Timing knobs; tests shorten them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    pub periodic: Duration,
    pub retry: RetryPolicy,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            periodic: PERIODIC_INTERVAL,
            retry: RetryPolicy::default(),
        }
    }
}

/// Start the engine. Must be called inside a Tokio runtime.
///
/// Subscribes to `store` before returning, so no event published after this
/// call is missed. Every task stops when `shutdown` turns `true` or its
/// sender is dropped; alerts still queued then are counted as dropped.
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
    let (engine, receivers) = Engine::new(cfg);
    let engine = Arc::new(engine);
    let client = match http_client() {
        Ok(c) => Some(c),
        Err(e) => {
            tracing::error!(error = %e, "alerts: HTTP client unavailable; every delivery will fail");
            None
        }
    };
    let mut handles = Vec::new();
    for (ch, rx) in cfg.channels.iter().zip(receivers) {
        let counters = Arc::clone(&engine.channels[handles.len()].counters);
        handles.push(tokio::spawn(run_channel(
            ch.clone(),
            rx,
            counters,
            client.clone(),
            timing.retry,
            shutdown.clone(),
        )));
    }
    let enabled = || engine.rules.iter().filter(|r| r.enabled);
    if enabled().any(|r| !r.kind.is_periodic()) {
        let rx = store.subscribe();
        handles.push(tokio::spawn(event_loop(
            Arc::clone(&engine),
            Arc::clone(&store),
            rx,
            shutdown.clone(),
        )));
    }
    if enabled().any(|r| r.kind.is_periodic()) {
        handles.push(tokio::spawn(periodic_loop(
            Arc::clone(&engine),
            Arc::clone(&store),
            timing.periodic,
            shutdown,
        )));
    }
    tracing::info!(
        rules = engine.rules.len(),
        enabled = enabled().count(),
        channels = engine.channels.len(),
        "alerts engine started"
    );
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
        let (e, s) = (Arc::clone(&engine), Arc::clone(&store));
        // Store scans run on the blocking pool, like the server's housekeeping.
        if let Err(err) = tokio::task::spawn_blocking(move || e.run_periodic(&s, now_ms())).await {
            tracing::error!(error = %err, "alerts: periodic evaluation panicked");
        }
    }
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
        Engine::new(&parse(rules).unwrap())
    }

    const LIQ_RULE: &str = "[[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"tg\", \"hook\"]\ncooldown_secs = 60\n";

    fn ev(coin: &str) -> StreamEvent {
        StreamEvent::Liquidation(liq(coin, Side::Long, 1e6, Exchange::Hyperliquid))
    }

    #[test]
    fn cooldown_is_per_rule_and_subject() {
        let mut c = Cooldown::default();
        assert!(c.allow(0, "BTC", 0, 1_000));
        assert!(!c.allow(0, "BTC", 999, 1_000));
        assert!(c.allow(0, "ETH", 999, 1_000), "other subject");
        assert!(c.allow(1, "BTC", 999, 1_000), "other rule");
        assert!(c.allow(0, "BTC", 1_000, 1_000), "cooldown over");
        assert!(
            c.allow(2, "X", 0, 0) && c.allow(2, "X", 0, 0),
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
            assert!(c.allow(0, &i.to_string(), now, 1_000_000));
        }
        assert!(c.len() <= COOLDOWN_MAX, "{}", c.len());
    }

    #[test]
    fn cooldown_pruning_is_amortised() {
        let mut c = Cooldown::default();
        let mut i: usize = 0;
        let mut insert = |c: &mut Cooldown| {
            let now = Millis::try_from(i).unwrap();
            assert!(c.allow(0, &i.to_string(), now, 10_000_000));
            i += 1;
        };
        for _ in 0..COOLDOWN_MAX {
            insert(&mut c);
        }
        assert_eq!(c.full_prunes, 0);
        // One more crosses the cap: one prune cuts the map to 90 %.
        insert(&mut c);
        assert_eq!(c.full_prunes, 1);
        assert_eq!(c.len(), COOLDOWN_LOW);
        // The next prune waits for another tenth of the cap.
        for _ in 0..(COOLDOWN_MAX - COOLDOWN_LOW) {
            insert(&mut c);
        }
        assert_eq!(c.full_prunes, 1);
        assert_eq!(c.len(), COOLDOWN_MAX);
        insert(&mut c);
        assert_eq!(c.full_prunes, 2);
        assert_eq!(c.len(), COOLDOWN_LOW);
        // The newest entries are the ones kept.
        let last = (i - 1).to_string();
        assert!(c.until.contains_key(&(0, last)));
        assert!(!c.until.contains_key(&(0, "0".to_owned())));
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
        // Queued to tg (index 0) and hook (index 2), not discord.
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
        assert_eq!(handles.len(), 2, "one channel worker and the event loop");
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
            4,
            "three channel workers and the periodic loop"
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
        // Port 9 on loopback refuses connections; with one slow retry the
        // worker is busy while more alerts queue up.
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
}
