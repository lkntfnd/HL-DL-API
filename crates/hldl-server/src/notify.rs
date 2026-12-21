//! Notification settings managed from the terminal: `$HLDL_DATA_DIR/notify.json` and the live alerts engine.

use std::{
    fs::{self, OpenOptions},
    io::{self, Read as _, Write as _},
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
};

use axum::http::StatusCode;
use governor::{DefaultKeyedRateLimiter, Quota, RateLimiter};
use hldl_alerts::{
    Alerts, AlertsConfig,
    price::{PriceAlert, PriceAlertState, PriceFire},
    ui::{self, Endpoints, MAX_STORE_BYTES, UiSettings},
};
use hldl_core::{Millis, now_ms};
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use tokio::{
    sync::{broadcast, mpsc},
    task::JoinHandle,
};

use crate::{auth::Identity, error::ApiError};

pub const NOTIFY_FILE: &str = "notify.json";
/// Writes, discovery and test messages per admin key.
pub const WRITES_PER_MIN: u32 = 10;
/// Price alert creates, edits and deletes per admin key.
pub const PRICE_WRITES_PER_MIN: u32 = 60;
const EVENT_BUFFER: usize = 64;

/// The `price_alerts` stream topic.
#[derive(Clone, Debug, PartialEq)]
pub enum NotifyEvent {
    PriceAlert(PriceFire),
    PriceAlertsChanged { time: Millis },
}

/// `notify.json` as read at startup.
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Missing,
    Ok(UiSettings),
    /// Unreadable or invalid; the file is left untouched and writes are refused.
    Error(String),
}

impl Loaded {
    #[must_use]
    pub fn settings(&self) -> UiSettings {
        match self {
            Self::Ok(s) => s.clone(),
            Self::Missing | Self::Error(_) => UiSettings::default(),
        }
    }
}

#[must_use]
pub fn path_in(dir: &Path) -> PathBuf {
    dir.join(NOTIFY_FILE)
}

/// Never fails: problems become [`Loaded::Error`] with a message that holds no secret and no path.
#[must_use]
pub fn load(dir: &Path) -> Loaded {
    let path = path_in(dir);
    // Checked before opening: opening a FIFO would block.
    let meta = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
        Err(e) => return Loaded::Error(format!("{NOTIFY_FILE} could not be read: {}", e.kind())),
    };
    if !meta.is_file() {
        return Loaded::Error(format!("{NOTIFY_FILE} is not a regular file"));
    }
    let mut bytes = Vec::new();
    let read =
        fs::File::open(&path).and_then(|f| f.take(MAX_STORE_BYTES + 1).read_to_end(&mut bytes));
    if let Err(e) = read {
        return Loaded::Error(format!("{NOTIFY_FILE} could not be read: {}", e.kind()));
    }
    if bytes.len() as u64 > MAX_STORE_BYTES {
        return Loaded::Error(format!(
            "{NOTIFY_FILE} is larger than {MAX_STORE_BYTES} bytes"
        ));
    }
    match UiSettings::from_json(&bytes) {
        Ok(s) => Loaded::Ok(s),
        Err(e) => Loaded::Error(format!("{NOTIFY_FILE}: {e}")),
    }
}

/// Atomic replace: a 0600 temporary file, fsync, rename, directory fsync.
pub fn save(dir: &Path, settings: &UiSettings) -> io::Result<()> {
    crate::persist::ensure_dir(dir)?;
    let tmp = dir.join(format!("{NOTIFY_FILE}.tmp"));
    crate::persist::remove_if_present(&tmp)?;
    let result = (|| {
        let mut opts = OpenOptions::new();
        // `create_new` refuses an existing file or symlink at the path.
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        file.write_all(&settings.to_json())?;
        file.sync_all()?;
        fs::rename(&tmp, path_in(dir))?;
        crate::persist::sync_dir(dir);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreState {
    Missing,
    Ok,
    Error,
}

/// The `notify` block of `/api/status.json`.
#[derive(Clone, Debug, Serialize)]
pub struct NotifyStatus {
    pub enabled: bool,
    pub store: Option<StoreState>,
    pub error: Option<String>,
    pub telegram: bool,
    pub discord: bool,
    pub rules: usize,
}

impl NotifyStatus {
    #[must_use]
    pub fn of(n: Option<&Notify>) -> Self {
        let Some(n) = n else {
            return Self {
                enabled: false,
                store: None,
                error: None,
                telegram: false,
                discord: false,
                rules: 0,
            };
        };
        let cur = n.0.current.read();
        Self {
            enabled: true,
            store: Some(cur.state),
            error: n.0.load_error.clone(),
            telegram: cur.settings.telegram.is_some(),
            discord: cur.settings.discord.is_some(),
            rules: cur.settings.rules.len(),
        }
    }
}

#[derive(Debug)]
struct Current {
    settings: UiSettings,
    state: StoreState,
}

#[derive(Debug)]
struct Inner {
    dir: PathBuf,
    load_error: Option<String>,
    base: AlertsConfig,
    alerts: Option<Alerts>,
    endpoints: Endpoints,
    current: RwLock<Current>,
    /// Serialises writers across the file write and the engine reconfigure.
    writer: tokio::sync::Mutex<()>,
    limiter: DefaultKeyedRateLimiter<Identity>,
    price_limiter: DefaultKeyedRateLimiter<Identity>,
    events: broadcast::Sender<NotifyEvent>,
    /// Fired alerts whose triggered state is not saved yet; every later write applies them.
    unsaved: Mutex<Vec<PriceAlert>>,
}

/// Marks the armed generation `fired` came from as triggered. False when it was deleted or
/// re-armed since it fired.
fn mark_triggered(cfg: &mut UiSettings, fired: &PriceAlert) -> bool {
    let Some(a) = cfg
        .price_alerts
        .iter_mut()
        .find(|a| a.id == fired.id && a.armed_ms == fired.armed_ms && a.is_armed())
    else {
        return false;
    };
    a.state = PriceAlertState::Triggered;
    a.triggered_ms = fired.triggered_ms;
    a.triggered_px = fired.triggered_px;
    true
}

/// Cheap to clone. Present only with `HLDL_DATA_DIR`.
#[derive(Clone, Debug)]
pub struct Notify(Arc<Inner>);

impl Notify {
    /// `base` is the TOML configuration; `alerts` the engine running `merge(base, loaded)`.
    #[must_use]
    pub fn new(
        dir: PathBuf,
        loaded: Loaded,
        base: AlertsConfig,
        alerts: Option<Alerts>,
        endpoints: Endpoints,
    ) -> Self {
        let (settings, state, load_error) = match loaded {
            Loaded::Missing => (UiSettings::default(), StoreState::Missing, None),
            Loaded::Ok(s) => (s, StoreState::Ok, None),
            Loaded::Error(e) => (UiSettings::default(), StoreState::Error, Some(e)),
        };
        let quota = |n: u32| Quota::per_minute(NonZeroU32::new(n).unwrap_or(NonZeroU32::MIN));
        if let Some(a) = &alerts {
            a.set_price_alerts(&settings.price_alerts);
        }
        Self(Arc::new(Inner {
            dir,
            load_error,
            base,
            alerts,
            endpoints,
            current: RwLock::new(Current { settings, state }),
            writer: tokio::sync::Mutex::new(()),
            limiter: RateLimiter::keyed(quota(WRITES_PER_MIN)),
            price_limiter: RateLimiter::keyed(quota(PRICE_WRITES_PER_MIN)),
            events: broadcast::channel(EVENT_BUFFER).0,
            unsaved: Mutex::new(Vec::new()),
        }))
    }

    #[must_use]
    pub fn settings(&self) -> UiSettings {
        self.0.current.read().settings.clone()
    }

    #[must_use]
    pub fn endpoints(&self) -> &Endpoints {
        &self.0.endpoints
    }

    /// `notify.json` was unusable at startup; it stays as it is until an operator fixes it.
    #[must_use]
    pub fn load_error(&self) -> Option<&str> {
        self.0.load_error.as_deref()
    }

    pub fn check_rate(&self, id: &Identity) -> Result<(), ApiError> {
        self.0.limiter.check_key(id).map_err(|_| {
            ApiError::too_many(
                "rate_limited",
                "at most 10 notification changes or tests per minute",
                std::time::Duration::from_secs(6),
            )
        })
    }

    pub fn check_price_rate(&self, id: &Identity) -> Result<(), ApiError> {
        self.0.price_limiter.check_key(id).map_err(|_| {
            ApiError::too_many(
                "rate_limited",
                "at most 60 price alert changes per minute",
                std::time::Duration::from_secs(1),
            )
        })
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<NotifyEvent> {
        self.0.events.subscribe()
    }

    /// Tells open streams to fetch the price alert list again.
    pub fn price_alerts_changed(&self) {
        let _ = self
            .0
            .events
            .send(NotifyEvent::PriceAlertsChanged { time: now_ms() });
    }

    /// Saves each fired price alert as triggered through the serialized writer, then publishes
    /// it. Returns once the engine stopped and every fire was recorded. `None` without an engine
    /// or when another call already took the fires.
    #[must_use]
    pub fn spawn_price_fires(&self) -> Option<JoinHandle<()>> {
        let fires = self.0.alerts.as_ref()?.take_price_fires()?;
        Some(tokio::spawn(self.clone().record_fires(fires)))
    }

    async fn record_fires(self, mut fires: mpsc::UnboundedReceiver<PriceFire>) {
        while let Some(fire) = fires.recv().await {
            self.record_fire(fire).await;
        }
    }

    /// Shows the alert as triggered at once, even when saving fails; an unsaved fire is saved
    /// with the next write. A fire whose alert was deleted or re-armed meanwhile is dropped.
    async fn record_fire(&self, fire: PriceFire) {
        let _writer = self.0.writer.lock().await;
        if !mark_triggered(&mut self.0.current.write().settings, &fire.alert) {
            tracing::debug!("a fired price alert was deleted or re-armed meanwhile");
            return;
        }
        self.0.unsaved.lock().push(fire.alert.clone());
        if self.write(|_| Ok(())).await.is_err() {
            tracing::error!(
                "a fired price alert could not be saved; it shows as triggered and is saved with the next change"
            );
        }
        let _ = self.0.events.send(NotifyEvent::PriceAlert(fire));
        self.price_alerts_changed();
    }

    /// Applies `change` to a copy, saves it, then reconfigures the engine. Nothing changes if saving fails.
    pub async fn update(
        &self,
        change: impl FnOnce(&mut UiSettings) -> Result<(), ApiError>,
    ) -> Result<UiSettings, ApiError> {
        let _writer = self.0.writer.lock().await;
        self.write(change).await
    }

    /// [`Self::update`] for a caller that holds the writer lock.
    async fn write(
        &self,
        change: impl FnOnce(&mut UiSettings) -> Result<(), ApiError>,
    ) -> Result<UiSettings, ApiError> {
        let prev = self.settings();
        let mut next = prev.clone();
        change(&mut next)?;
        for fired in self.0.unsaved.lock().iter() {
            mark_triggered(&mut next, fired);
        }
        let (dir, bytes_of) = (self.0.dir.clone(), next.clone());
        let saved = tokio::task::spawn_blocking(move || save(&dir, &bytes_of)).await;
        match saved {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::error!(error = %e.kind(), "could not save notify.json");
                return Err(ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "store_write_failed",
                    "notification settings could not be saved; see the server log",
                ));
            }
            Err(_) => return Err(ApiError::internal()),
        }
        self.0.unsaved.lock().clear();
        if let Some(a) = &self.0.alerts {
            if (&prev.telegram, &prev.discord, &prev.rules)
                != (&next.telegram, &next.discord, &next.rules)
            {
                a.reconfigure(&ui::merge(&self.0.base, &next, &self.0.endpoints));
            }
            a.set_price_alerts(&next.price_alerts);
        }
        let mut cur = self.0.current.write();
        cur.settings = next.clone();
        cur.state = StoreState::Ok;
        Ok(next)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use hldl_alerts::price::Direction;

    use super::*;

    fn armed(id: &str, armed_ms: Millis) -> PriceAlert {
        PriceAlert {
            id: id.to_owned(),
            coin: "BTC".to_owned(),
            price: 45_000.0,
            direction: Direction::Above,
            note: None,
            channels: Vec::new(),
            state: PriceAlertState::Armed,
            created_ms: 1_000,
            armed_ms,
            triggered_ms: None,
            triggered_px: None,
        }
    }

    fn fire(id: &str, armed_ms: Millis, px: f64) -> PriceFire {
        PriceFire {
            alert: PriceAlert {
                state: PriceAlertState::Triggered,
                triggered_ms: Some(5_000),
                triggered_px: Some(px),
                ..armed(id, armed_ms)
            },
            px,
            time: 5_000,
        }
    }

    async fn notify_with(dir: &Path, alerts: Vec<PriceAlert>) -> Notify {
        let n = Notify::new(
            dir.to_path_buf(),
            Loaded::Missing,
            AlertsConfig::default(),
            None,
            Endpoints::default(),
        );
        n.update(move |cfg| {
            cfg.price_alerts = alerts;
            Ok(())
        })
        .await
        .unwrap();
        n
    }

    fn saved_states(dir: &Path) -> Vec<(String, PriceAlertState, Option<f64>)> {
        let Loaded::Ok(s) = load(dir) else {
            panic!("notify.json did not load")
        };
        s.price_alerts
            .into_iter()
            .map(|a| (a.id, a.state, a.triggered_px))
            .collect()
    }

    #[tokio::test]
    async fn every_queued_fire_is_recorded_before_the_task_returns() {
        let dir = tempfile::tempdir().unwrap();
        let n = notify_with(
            dir.path(),
            vec![
                armed("0123456789abcdef", 1_000),
                armed("1111111111111111", 1_000),
            ],
        )
        .await;
        let mut events = n.subscribe();
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send(fire("0123456789abcdef", 1_000, 45_010.0)).unwrap();
        tx.send(fire("1111111111111111", 1_000, 45_020.0)).unwrap();
        drop(tx);
        n.clone().record_fires(rx).await;
        assert_eq!(
            saved_states(dir.path()),
            [
                (
                    "0123456789abcdef".to_owned(),
                    PriceAlertState::Triggered,
                    Some(45_010.0)
                ),
                (
                    "1111111111111111".to_owned(),
                    PriceAlertState::Triggered,
                    Some(45_020.0)
                ),
            ]
        );
        let fired: Vec<f64> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                NotifyEvent::PriceAlert(f) => Some(f.px),
                NotifyEvent::PriceAlertsChanged { .. } => None,
            })
            .collect();
        assert_eq!(fired, [45_010.0, 45_020.0]);
    }

    #[tokio::test]
    async fn a_fire_that_matches_no_alert_is_not_published() {
        let dir = tempfile::tempdir().unwrap();
        let n = notify_with(dir.path(), vec![armed("0123456789abcdef", 2_000)]).await;
        let mut events = n.subscribe();
        n.record_fire(fire("1111111111111111", 2_000, 45_010.0))
            .await;
        n.record_fire(fire("0123456789abcdef", 1_000, 45_010.0))
            .await;
        assert!(
            events.try_recv().is_err(),
            "deleted and re-armed alerts publish nothing"
        );
        assert_eq!(
            saved_states(dir.path()),
            [("0123456789abcdef".to_owned(), PriceAlertState::Armed, None)]
        );

        n.record_fire(fire("0123456789abcdef", 2_000, 45_010.0))
            .await;
        assert!(matches!(
            events.try_recv(),
            Ok(NotifyEvent::PriceAlert(f)) if f.alert.id == "0123456789abcdef"
        ));
        assert!(matches!(
            events.try_recv(),
            Ok(NotifyEvent::PriceAlertsChanged { .. })
        ));
    }
}
