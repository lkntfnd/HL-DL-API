//! Alert rules for HL-DL-API: TOML rules run against a live [`hldl_core::Store`] and go to Telegram, Discord or signed webhooks.
//!
//! ```no_run
//! # async fn run(store: std::sync::Arc<hldl_core::Store>) -> Result<(), hldl_alerts::ConfigError> {
//! let cfg = hldl_alerts::AlertsConfig::from_file(std::path::Path::new("alerts.toml"))?;
//! let (tx, rx) = tokio::sync::watch::channel(false);
//! let alerts = hldl_alerts::spawn(store, cfg, rx);
//! let tasks = alerts.clone().handles();
//! // ... serve alerts.rules(), alerts.recent(50), alerts.stats() read-only ...
//! let _ = tx.send(true);
//! for t in tasks {
//!     let _ = t.await;
//! }
//! # Ok(()) }
//! ```

mod config;
mod deliver;
mod engine;
mod format;
pub mod price;
mod rules;
mod secret;
pub mod ui;

pub use config::{
    AlertsConfig, ChannelConfig, ChannelKind, ConfigError, DEFAULT_COOLDOWN_SECS, Filters,
    MAX_CHANNELS, MAX_FILE_BYTES, MAX_RULES, Rule, RuleKind, SideFilter,
};
pub use engine::{
    AlertStats, Alerts, ChannelStats, ChannelSummary, FiredAlert, PERIODIC_INTERVAL, RECENT_MAX,
    RuleSummary, spawn,
};
pub use secret::Secret;

pub const ALERTS_FILE_ENV: &str = "HLDL_ALERTS_FILE";
