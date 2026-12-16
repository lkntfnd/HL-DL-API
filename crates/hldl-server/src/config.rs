//! Command line and environment configuration.

use std::{
    fmt,
    net::SocketAddr,
    num::NonZeroU32,
    path::{Path, PathBuf},
    time::Duration,
};

use axum::http::HeaderValue;
use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum, builder::BoolishValueParser};
use hldl_alerts::AlertsConfig;
use hldl_core::{Address, StoreConfig};
use hldl_sources::SourcesConfig;

use crate::{
    auth::parse_hash_hex,
    labels::LabelsFile,
    net::{Cidr, default_trusted_proxies},
    persist::PersistConfig,
};

/// Largest `HLDL_SMART_TOP_N`.
pub const MAX_SMART_TOP_N: usize = 500;
/// Bounds of `HLDL_SNAPSHOT_SECS`.
pub const MIN_SNAPSHOT_SECS: u64 = 10;
pub const MAX_SNAPSHOT_SECS: u64 = 3_600;

fn non_empty_str(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

/// An empty path (for example `HLDL_DATA_DIR=` in an env file) means unset.
fn non_empty_path(p: Option<PathBuf>) -> Option<PathBuf> {
    p.filter(|p| !p.as_os_str().is_empty())
}

#[derive(Debug, Parser)]
#[command(
    name = "hldl-server",
    version,
    about = "HL-DL-API: self-hosted Hyperliquid data layer (HTTP API)",
    args_conflicts_with_subcommands = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
    #[command(flatten)]
    pub serve: ServeArgs,
}

impl Cli {
    #[must_use]
    pub fn into_command(self) -> Command {
        self.command.unwrap_or(Command::Serve(self.serve))
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
pub enum Command {
    Serve(ServeArgs),
    Keygen,
    HashKey,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum LogFormat {
    #[default]
    Pretty,
    Json,
}

#[derive(Clone, Debug, Args)]
#[allow(clippy::struct_excessive_bools)]
pub struct ServeArgs {
    #[arg(long, env = "HLDL_BIND", default_value = "127.0.0.1:8080")]
    pub bind: SocketAddr,
    #[arg(long, env = "HLDL_API_KEY_HASHES")]
    pub api_key_hashes: Option<String>,
    #[arg(long, env = "HLDL_API_KEYS_FILE")]
    pub api_keys_file: Option<PathBuf>,
    /// Keys that may change notification settings; each is also a normal API key.
    #[arg(long, env = "HLDL_ADMIN_KEY_HASHES")]
    pub admin_key_hashes: Option<String>,
    #[arg(long, env = "HLDL_ALLOW_NO_AUTH", default_value = "false", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub allow_no_auth: bool,
    #[arg(long, env = "HLDL_ALLOW_QUERY_KEY", default_value = "false", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub allow_query_key: bool,
    #[arg(long, env = "HLDL_RATE_PER_MIN", default_value_t = 3600)]
    pub rate_per_min: u32,
    #[arg(long, env = "HLDL_RATE_BURST", default_value_t = 120)]
    pub rate_burst: u32,
    #[arg(long, env = "HLDL_PUBLIC_RATE_PER_MIN", default_value_t = 300)]
    pub public_rate_per_min: u32,
    #[arg(long, env = "HLDL_PUBLIC_RATE_BURST", default_value_t = 60)]
    pub public_rate_burst: u32,
    #[arg(long, env = "HLDL_AUTH_FAIL_PER_MIN", default_value_t = 10)]
    pub auth_fail_per_min: u32,
    #[arg(long, env = "HLDL_AUTH_FAIL_GLOBAL_PER_MIN", default_value_t = 600)]
    pub auth_fail_global_per_min: u32,
    #[arg(long, env = "HLDL_API_IP_RATE_PER_MIN", default_value_t = 12_000)]
    pub api_ip_rate_per_min: u32,
    #[arg(long, env = "HLDL_API_IP_RATE_BURST", default_value_t = 1_000)]
    pub api_ip_rate_burst: u32,
    #[arg(long, env = "HLDL_UPSTREAM_SHARE_PER_KEY", default_value_t = 0.5)]
    pub upstream_share_per_key: f64,
    #[arg(long, env = "HLDL_WHALE_POLL_SHARE", default_value_t = 0.25)]
    pub whale_poll_share: f64,
    /// Use `X-Forwarded-For` when the TCP peer is in HLDL_TRUSTED_PROXIES.
    #[arg(long, env = "HLDL_TRUST_PROXY", default_value = "false", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub trust_proxy: bool,
    #[arg(
        long,
        env = "HLDL_TRUSTED_PROXIES",
        default_value = "127.0.0.1/32,::1/128"
    )]
    pub trusted_proxies: String,
    #[arg(long, env = "HLDL_MAX_CONNECTIONS", default_value_t = 4096)]
    pub max_connections: usize,
    #[arg(long, env = "HLDL_CORS_ORIGINS")]
    pub cors_origins: Option<String>,
    #[arg(long, env = "HLDL_WATCHLIST")]
    pub watchlist: Option<String>,
    /// Trades at or above this USD notional are whale trades.
    #[arg(long, env = "HLDL_WHALE_USD", default_value_t = 25_000.0)]
    pub whale_usd: f64,
    /// Trades at or above this USD notional are large trades.
    #[arg(long, env = "HLDL_LARGE_TRADE_USD", default_value_t = 100_000.0)]
    pub large_trade_usd: f64,
    /// Polymarket fills at or above this USD value are recorded.
    #[arg(long, env = "HLDL_POLY_MIN_USD", default_value_t = 1_000.0)]
    pub poly_min_usd: f64,
    #[arg(long, env = "HLDL_BINANCE", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub binance: bool,
    #[arg(long, env = "HLDL_BYBIT", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub bybit: bool,
    #[arg(long, env = "HLDL_OKX", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub okx: bool,
    #[arg(long, env = "HLDL_POLYMARKET", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub polymarket: bool,
    #[arg(long, env = "HLDL_HLP", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub hlp: bool,
    #[arg(long, env = "HLDL_SMART_MONEY", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub smart_money: bool,
    #[arg(long, env = "HLDL_SMART_TOP_N", default_value_t = 100)]
    pub smart_top_n: usize,
    #[arg(long, env = "HLDL_FUNDING", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub funding: bool,
    /// Also poll HIP-3 dex positions of tracked wallets.
    #[arg(long, env = "HLDL_HIP3_POSITIONS", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub hip3_positions: bool,
    /// Poll RSS and Atom news feeds.
    #[arg(long, env = "HLDL_NEWS", default_value = "true", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub news: bool,
    /// `name|crypto|url;name|markets|url`; replaces the default feeds.
    #[arg(long, env = "HLDL_NEWS_FEEDS")]
    pub news_feeds: Option<String>,
    /// Enables the X feed; never logged.
    #[arg(long, env = "HLDL_X_BEARER_TOKEN", hide_env_values = true)]
    pub x_bearer_token: Option<String>,
    #[arg(long, env = "HLDL_X_QUERY")]
    pub x_query: Option<String>,
    /// Minutes between X searches (5..=60); each search is billed per post returned.
    #[arg(long, env = "HLDL_X_POLL_MINS", default_value_t = 30)]
    pub x_poll_mins: u64,
    #[arg(long, env = "HLDL_LABELS_FILE")]
    pub labels_file: Option<PathBuf>,
    #[arg(long, env = "HLDL_METRICS", default_value = "false", action = ArgAction::Set,
          num_args = 0..=1, default_missing_value = "true", value_parser = BoolishValueParser::new())]
    pub metrics: bool,
    #[arg(long, env = "HLDL_DATA_DIR")]
    pub data_dir: Option<PathBuf>,
    /// Seconds between state snapshots (10..=3600).
    #[arg(long, env = "HLDL_SNAPSHOT_SECS", default_value_t = 60)]
    pub snapshot_secs: u64,
    #[arg(long, env = "HLDL_ALERTS_FILE")]
    pub alerts_file: Option<PathBuf>,
    /// Serve the built web terminal from this directory at `/`.
    #[arg(long, env = "HLDL_TERMINAL_DIR")]
    pub terminal_dir: Option<PathBuf>,
    /// Hyperliquid REST weight this server may spend per minute (upstream limit is 1200 per IP).
    #[arg(long, env = "HLDL_HL_WEIGHT_PER_MIN", default_value_t = 800)]
    pub hl_weight_per_min: u32,
    #[arg(long, env = "HLDL_MAX_STREAMS_PER_KEY", default_value_t = 4)]
    pub max_streams_per_key: usize,
    #[arg(long, env = "HLDL_MAX_STREAMS", default_value_t = 512)]
    pub max_streams: usize,
    #[arg(long, env = "HLDL_MAX_CONCURRENCY", default_value_t = 1024)]
    pub max_concurrency: usize,
    #[arg(long, env = "HLDL_LOG_FORMAT", value_enum, default_value_t = LogFormat::Pretty)]
    pub log_format: LogFormat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ConfigError> {
    Err(ConfigError(msg.into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RateConfig {
    pub per_min: NonZeroU32,
    pub burst: NonZeroU32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CorsOrigins {
    #[default]
    None,
    Any,
    List(Vec<HeaderValue>),
}

#[derive(Clone)]
pub struct ServerConfig {
    pub bind: SocketAddr,
    pub key_hashes: Vec<[u8; 32]>,
    /// Also in `key_hashes`.
    pub admin_key_hashes: Vec<[u8; 32]>,
    pub allow_no_auth: bool,
    pub allow_query_key: bool,
    pub rate: RateConfig,
    pub public_rate: RateConfig,
    pub auth_fail_per_min: NonZeroU32,
    pub auth_fail_global_per_min: NonZeroU32,
    pub api_ip_rate: RateConfig,
    /// Fraction of the proxy upstream budget one identity may spend per minute.
    pub upstream_share_per_key: f64,
    pub trust_proxy: bool,
    pub trusted_proxies: Vec<Cidr>,
    pub max_connections: usize,
    pub cors: CorsOrigins,
    pub max_streams_per_key: usize,
    pub max_streams: usize,
    pub max_concurrency: usize,
    pub log_format: LogFormat,
    pub store: StoreConfig,
    pub sources: SourcesConfig,
    pub labels: Option<LabelsFile>,
    pub metrics: bool,
    pub persist: Option<PersistConfig>,
    pub alerts: Option<AlertsConfig>,
    /// Canonical path of the web terminal build; `None` leaves `/` unserved.
    pub terminal_dir: Option<PathBuf>,
}

// Hand-written so key digests never end up in logs.
impl fmt::Debug for ServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerConfig")
            .field("bind", &self.bind)
            .field("keys", &self.key_hashes.len())
            .field("admin_keys", &self.admin_key_hashes.len())
            .field("allow_no_auth", &self.allow_no_auth)
            .field("allow_query_key", &self.allow_query_key)
            .field("rate", &self.rate)
            .field("public_rate", &self.public_rate)
            .field("trust_proxy", &self.trust_proxy)
            .field("trusted_proxies", &self.trusted_proxies)
            .field("cors", &self.cors)
            .field("labels", &self.labels.as_ref().map(|l| l.labels.len()))
            .field("metrics", &self.metrics)
            .field("persist", &self.persist)
            .field(
                "alerts",
                &self
                    .alerts
                    .as_ref()
                    .map(|a| (a.rules().len(), a.channels().len())),
            )
            .field("terminal_dir", &self.terminal_dir)
            .finish_non_exhaustive()
    }
}

const fn nz(v: u32) -> NonZeroU32 {
    match NonZeroU32::new(v) {
        Some(n) => n,
        None => NonZeroU32::MIN,
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from(([127, 0, 0, 1], 8080)),
            key_hashes: Vec::new(),
            admin_key_hashes: Vec::new(),
            allow_no_auth: false,
            allow_query_key: false,
            rate: RateConfig {
                per_min: nz(3600),
                burst: nz(120),
            },
            public_rate: RateConfig {
                per_min: nz(300),
                burst: nz(60),
            },
            auth_fail_per_min: nz(10),
            auth_fail_global_per_min: nz(600),
            api_ip_rate: RateConfig {
                per_min: nz(12_000),
                burst: nz(1_000),
            },
            upstream_share_per_key: 0.5,
            trust_proxy: false,
            trusted_proxies: default_trusted_proxies(),
            max_connections: 4096,
            cors: CorsOrigins::None,
            max_streams_per_key: 4,
            max_streams: 512,
            max_concurrency: 1024,
            log_format: LogFormat::Pretty,
            store: StoreConfig::default(),
            sources: SourcesConfig::default(),
            labels: None,
            metrics: false,
            persist: None,
            alerts: None,
            terminal_dir: None,
        }
    }
}

impl ServerConfig {
    #[must_use]
    pub fn no_auth(&self) -> bool {
        self.allow_no_auth && self.key_hashes.is_empty() && self.admin_key_hashes.is_empty()
    }
}

fn split_list(s: Option<&str>) -> impl Iterator<Item = &str> {
    s.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
}

fn nonzero(name: &str, v: u32, max: u32) -> Result<NonZeroU32, ConfigError> {
    match NonZeroU32::new(v) {
        Some(n) if v <= max => Ok(n),
        _ => err(format!("{name} must be between 1 and {max}")),
    }
}

fn positive_usd(name: &str, v: f64) -> Result<f64, ConfigError> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        err(format!("{name} must be a positive number"))
    }
}

pub fn read_keys_file(path: &Path) -> Result<Vec<[u8; 32]>, ConfigError> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        ConfigError(format!(
            "HLDL_API_KEYS_FILE could not be read: {}",
            e.kind()
        ))
    })?;
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let content = line.split('#').next().unwrap_or("").trim();
        if content.is_empty() {
            continue;
        }
        match parse_hash_hex(content) {
            Some(h) => out.push(h),
            None => {
                return err(format!(
                    "HLDL_API_KEYS_FILE line {} is not a 64-character SHA-256 hex digest",
                    i + 1
                ));
            }
        }
    }
    Ok(out)
}

impl ServeArgs {
    pub fn into_config(self) -> Result<ServerConfig, ConfigError> {
        let mut hashes = Vec::new();
        for (i, part) in split_list(self.api_key_hashes.as_deref()).enumerate() {
            match parse_hash_hex(part) {
                Some(h) => hashes.push(h),
                // The value is not echoed: it may be a plaintext key pasted by mistake.
                None => {
                    return err(format!(
                        "HLDL_API_KEY_HASHES entry {} is not a 64-character SHA-256 hex digest \
                         (configure hashes from `hldl-server hash-key`, never plaintext keys)",
                        i + 1
                    ));
                }
            }
        }
        if let Some(path) = &self.api_keys_file {
            hashes.extend(read_keys_file(path)?);
        }
        let mut admin = Vec::new();
        for (i, part) in split_list(self.admin_key_hashes.as_deref()).enumerate() {
            match parse_hash_hex(part) {
                Some(h) => admin.push(h),
                None => {
                    return err(format!(
                        "HLDL_ADMIN_KEY_HASHES entry {} is not a 64-character SHA-256 hex digest \
                         (configure hashes from `hldl-server hash-key`, never plaintext keys)",
                        i + 1
                    ));
                }
            }
        }
        admin.sort_unstable();
        admin.dedup();
        hashes.extend_from_slice(&admin);
        hashes.sort_unstable();
        hashes.dedup();
        if hashes.is_empty() && !self.allow_no_auth {
            return err(
                "no API keys configured: set HLDL_API_KEY_HASHES or HLDL_API_KEYS_FILE \
                 (generate one with `hldl-server keygen`), or set HLDL_ALLOW_NO_AUTH=true",
            );
        }

        let rate = RateConfig {
            per_min: nonzero("HLDL_RATE_PER_MIN", self.rate_per_min, 1_000_000)?,
            burst: nonzero("HLDL_RATE_BURST", self.rate_burst, 100_000)?,
        };
        let public_rate = RateConfig {
            per_min: nonzero(
                "HLDL_PUBLIC_RATE_PER_MIN",
                self.public_rate_per_min,
                1_000_000,
            )?,
            burst: nonzero("HLDL_PUBLIC_RATE_BURST", self.public_rate_burst, 100_000)?,
        };
        let auth_fail_per_min = nonzero("HLDL_AUTH_FAIL_PER_MIN", self.auth_fail_per_min, 10_000)?;
        let auth_fail_global_per_min = nonzero(
            "HLDL_AUTH_FAIL_GLOBAL_PER_MIN",
            self.auth_fail_global_per_min,
            1_000_000,
        )?;
        let api_ip_rate = RateConfig {
            per_min: nonzero(
                "HLDL_API_IP_RATE_PER_MIN",
                self.api_ip_rate_per_min,
                10_000_000,
            )?,
            burst: nonzero("HLDL_API_IP_RATE_BURST", self.api_ip_rate_burst, 1_000_000)?,
        };
        let share = self.upstream_share_per_key;
        if !(share.is_finite() && share > 0.0 && share <= 1.0) {
            return err("HLDL_UPSTREAM_SHARE_PER_KEY must be greater than 0 and at most 1");
        }
        if !(self.whale_poll_share.is_finite() && (0.0..=1.0).contains(&self.whale_poll_share)) {
            return err("HLDL_WHALE_POLL_SHARE must be between 0 and 1");
        }
        let mut trusted_proxies = Vec::new();
        for (i, part) in split_list(Some(&self.trusted_proxies)).enumerate() {
            match part.parse::<Cidr>() {
                Ok(c) => trusted_proxies.push(c),
                Err(_) => {
                    return err(format!(
                        "HLDL_TRUSTED_PROXIES entry {} is not an address or CIDR like 10.0.0.0/8",
                        i + 1
                    ));
                }
            }
        }
        if !(1..=1_000_000).contains(&self.max_connections) {
            return err("HLDL_MAX_CONNECTIONS must be between 1 and 1000000");
        }

        let cors = parse_cors(self.cors_origins.as_deref())?;

        let mut watchlist = Vec::new();
        for (i, part) in split_list(self.watchlist.as_deref()).enumerate() {
            match part.parse::<Address>() {
                Ok(a) => watchlist.push(a),
                Err(_) => {
                    return err(format!(
                        "HLDL_WATCHLIST entry {} is not a 0x-prefixed 40-hex-digit address",
                        i + 1
                    ));
                }
            }
        }
        watchlist.sort_unstable();
        watchlist.dedup();

        let whale = positive_usd("HLDL_WHALE_USD", self.whale_usd)?;
        let large = positive_usd("HLDL_LARGE_TRADE_USD", self.large_trade_usd)?;
        let poly_min = positive_usd("HLDL_POLY_MIN_USD", self.poly_min_usd)?;
        let weight = nonzero("HLDL_HL_WEIGHT_PER_MIN", self.hl_weight_per_min, 1200)?;

        if !(1..=1_000).contains(&self.max_streams_per_key) {
            return err("HLDL_MAX_STREAMS_PER_KEY must be between 1 and 1000");
        }
        if !(1..=100_000).contains(&self.max_streams) {
            return err("HLDL_MAX_STREAMS must be between 1 and 100000");
        }
        if !(1..=100_000).contains(&self.max_concurrency) {
            return err("HLDL_MAX_CONCURRENCY must be between 1 and 100000");
        }
        if !(1..=MAX_SMART_TOP_N).contains(&self.smart_top_n) {
            return err(format!(
                "HLDL_SMART_TOP_N must be between 1 and {MAX_SMART_TOP_N}"
            ));
        }
        if !(MIN_SNAPSHOT_SECS..=MAX_SNAPSHOT_SECS).contains(&self.snapshot_secs) {
            return err(format!(
                "HLDL_SNAPSHOT_SECS must be between {MIN_SNAPSHOT_SECS} and {MAX_SNAPSHOT_SECS}"
            ));
        }
        let persist = non_empty_path(self.data_dir).map(|dir| PersistConfig {
            interval: Duration::from_secs(self.snapshot_secs),
            ..PersistConfig::new(dir)
        });
        // The error names the file, a line or a variable, never a secret value.
        let alerts = match non_empty_path(self.alerts_file) {
            Some(path) => Some(
                AlertsConfig::from_file(&path)
                    .map_err(|e| ConfigError(format!("HLDL_ALERTS_FILE is invalid: {e}")))?,
            ),
            None => None,
        };
        let labels = match non_empty_path(self.labels_file) {
            Some(path) => Some(
                LabelsFile::load(path).map_err(|e| ConfigError(format!("HLDL_LABELS_FILE {e}")))?,
            ),
            None => None,
        };

        let terminal_dir = non_empty_path(self.terminal_dir)
            .map(|d| terminal_dir(&d))
            .transpose()?;

        let store = StoreConfig {
            whale_trade_usd: whale,
            large_trade_usd: large,
            ..StoreConfig::default()
        };
        let news_feeds = match non_empty_str(self.news_feeds.as_deref()) {
            Some(raw) => {
                hldl_sources::parse_news_feeds(raw).map_err(|e| ConfigError(e.to_string()))?
            }
            None => hldl_sources::default_news_feeds(),
        };
        let x = match non_empty_str(self.x_bearer_token.as_deref()) {
            Some(token) => Some(
                hldl_sources::XConfig::new(token, self.x_query.as_deref(), self.x_poll_mins)
                    .map_err(|e| ConfigError(e.to_string()))?,
            ),
            None => None,
        };
        let sources = SourcesConfig {
            hl_weight_per_min: weight.get(),
            watchlist,
            binance: self.binance,
            bybit: self.bybit,
            okx: self.okx,
            polymarket: self.polymarket,
            poly_min_usd: poly_min,
            whale_poll_share: self.whale_poll_share,
            hlp: self.hlp,
            smart_money: self.smart_money,
            smart_top_n: self.smart_top_n,
            funding: self.funding,
            hip3_positions: self.hip3_positions,
            news: self.news,
            news_feeds,
            x,
            ..SourcesConfig::default()
        };
        if let Err(e) = sources.validate() {
            return err(format!("invalid source settings: {e}"));
        }

        Ok(ServerConfig {
            bind: self.bind,
            key_hashes: hashes,
            admin_key_hashes: admin,
            allow_no_auth: self.allow_no_auth,
            allow_query_key: self.allow_query_key,
            rate,
            public_rate,
            auth_fail_per_min,
            auth_fail_global_per_min,
            api_ip_rate,
            upstream_share_per_key: share,
            trust_proxy: self.trust_proxy,
            trusted_proxies,
            max_connections: self.max_connections,
            cors,
            max_streams_per_key: self.max_streams_per_key,
            max_streams: self.max_streams,
            max_concurrency: self.max_concurrency,
            log_format: self.log_format,
            store,
            sources,
            labels,
            metrics: self.metrics,
            persist,
            alerts,
            terminal_dir,
        })
    }
}

/// The directory must exist and hold a regular `index.html`.
fn terminal_dir(dir: &Path) -> Result<PathBuf, ConfigError> {
    let dir = std::fs::canonicalize(dir).map_err(|e| {
        ConfigError(format!(
            "HLDL_TERMINAL_DIR could not be opened: {}",
            e.kind()
        ))
    })?;
    if !dir.is_dir() {
        return err("HLDL_TERMINAL_DIR is not a directory");
    }
    if !dir.join("index.html").is_file() {
        return err("HLDL_TERMINAL_DIR has no index.html file");
    }
    Ok(dir)
}

fn parse_cors(raw: Option<&str>) -> Result<CorsOrigins, ConfigError> {
    let parts: Vec<&str> = split_list(raw).collect();
    if parts.is_empty() {
        return Ok(CorsOrigins::None);
    }
    if parts == ["*"] {
        return Ok(CorsOrigins::Any);
    }
    let mut out = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let valid_scheme = p.starts_with("https://") || p.starts_with("http://");
        let host = p.split_once("://").map_or("", |(_, h)| h);
        if !valid_scheme || host.is_empty() || host.contains('/') || p.contains('*') {
            return err(format!(
                "HLDL_CORS_ORIGINS entry {} must be an origin like https://example.com (no path), or a lone *",
                i + 1
            ));
        }
        match HeaderValue::from_str(p) {
            Ok(v) => out.push(v),
            Err(_) => {
                return err(format!(
                    "HLDL_CORS_ORIGINS entry {} is not a valid header value",
                    i + 1
                ));
            }
        }
    }
    Ok(CorsOrigins::List(out))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn cors_parsing() {
        assert_eq!(parse_cors(None).unwrap(), CorsOrigins::None);
        assert_eq!(parse_cors(Some(" ")).unwrap(), CorsOrigins::None);
        assert_eq!(parse_cors(Some("*")).unwrap(), CorsOrigins::Any);
        assert!(matches!(
            parse_cors(Some("https://a.example, http://localhost:3000")).unwrap(),
            CorsOrigins::List(v) if v.len() == 2
        ));
        for bad in [
            "example.com",
            "https://",
            "https://a.example/path",
            "*, https://a.example",
            "ftp://x",
        ] {
            assert!(parse_cors(Some(bad)).is_err(), "{bad}");
        }
    }
}
