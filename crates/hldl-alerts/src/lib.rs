//! Alert rules for HL-DL-API.
//!
//! Traders describe rules in a TOML file ([`AlertsConfig`]); [`spawn`] runs
//! them against a live [`hldl_core::Store`] and delivers messages to
//! Telegram, Discord or signed generic webhooks. See the crate README for
//! the file format.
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
mod rules;
mod secret;

pub use config::{
    AlertsConfig, ChannelConfig, ChannelKind, ConfigError, DEFAULT_COOLDOWN_SECS, Filters,
    MAX_CHANNELS, MAX_FILE_BYTES, MAX_RULES, Rule, RuleKind, SideFilter,
};
pub use engine::{
    AlertStats, Alerts, ChannelStats, ChannelSummary, FiredAlert, PERIODIC_INTERVAL, RECENT_MAX,
    RuleSummary, spawn,
};
pub use secret::Secret;

/// Environment variable the server reads for the rules file path.
pub const ALERTS_FILE_ENV: &str = "HLDL_ALERTS_FILE";
