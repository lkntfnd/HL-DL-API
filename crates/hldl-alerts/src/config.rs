//! Rules file: parsing, validation and secret resolution.
//!
//! The file names environment variables; it never holds a token, a webhook
//! URL or a signing key. Every error names the file key or the variable,
//! never a resolved value.

use std::{
    collections::HashSet,
    fmt,
    io::Read as _,
    net::IpAddr,
    path::{Path, PathBuf},
    str::FromStr,
};

use hldl_core::{Address, ChangeKind, Exchange, Tags, Window};
use serde::{Deserialize, Serialize};

use crate::secret::Secret;

/// Largest accepted rules file.
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Most `[[rule]]` entries in one file.
pub const MAX_RULES: usize = 200;
/// Most `[[channel]]` entries in one file.
pub const MAX_CHANNELS: usize = 20;
/// Cooldown when a rule sets none.
pub const DEFAULT_COOLDOWN_SECS: u64 = 300;

const MAX_COOLDOWN_SECS: u64 = 7 * 24 * 3600;
const MAX_LIST: usize = 1_000;
const MAX_NAME: usize = 64;
const MAX_COIN: usize = 40;
const MIN_WEBHOOK_SECRET: usize = 16;
const MAX_QUEUE: usize = 10_000;
const DEFAULT_QUEUE: usize = 256;
const TELEGRAM_API: &str = "https://api.telegram.org";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read alerts file {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("alerts file {} is not a regular file", path.display())]
    NotRegularFile { path: PathBuf },
    #[error("alerts file is {size} bytes; the limit is {MAX_FILE_BYTES}")]
    TooLarge { size: u64 },
    #[error("alerts file: {0}")]
    Parse(String),
    #[error("alerts file: {0}")]
    Invalid(String),
    /// The variable is unset or blank. Carries the name only.
    #[error("alerts file: environment variable {var} is not set or empty ({context})")]
    MissingEnv { var: String, context: String },
    /// The variable is set but unusable. Carries the name and a fixed reason only.
    #[error("alerts file: environment variable {var} {reason} ({context})")]
    InvalidEnv {
        var: String,
        reason: &'static str,
        context: String,
    },
}

/// What a rule watches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    Liquidation,
    WhaleTrade,
    LargeTrade,
    PositionChange,
    NearLiquidation,
    Funding,
    OiChange,
    HlpFlip,
    HlpSentiment,
    PolyWhale,
}

impl RuleKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Liquidation => "liquidation",
            Self::WhaleTrade => "whale_trade",
            Self::LargeTrade => "large_trade",
            Self::PositionChange => "position_change",
            Self::NearLiquidation => "near_liquidation",
            Self::Funding => "funding",
            Self::OiChange => "oi_change",
            Self::HlpFlip => "hlp_flip",
            Self::HlpSentiment => "hlp_sentiment",
            Self::PolyWhale => "poly_whale",
        }
    }

    /// Evaluated on a 60 s timer from store state rather than from the event stream.
    #[must_use]
    pub const fn is_periodic(self) -> bool {
        matches!(
            self,
            Self::NearLiquidation | Self::Funding | Self::OiChange | Self::HlpSentiment
        )
    }

    /// Filter keys a rule of this kind may set.
    const fn allowed(self) -> &'static [&'static str] {
        match self {
            Self::Liquidation => &["min_usd", "coins", "exchanges", "side"],
            Self::WhaleTrade | Self::LargeTrade => &["min_usd", "coins", "side", "tags"],
            Self::PositionChange => &["kinds", "min_usd", "coins", "tags", "wallets"],
            Self::NearLiquidation => &["max_distance_pct", "min_usd", "coins", "tags"],
            Self::Funding => &["min_abs_hourly", "coins"],
            Self::OiChange => &["window", "min_pct", "min_oi_usd", "coins"],
            Self::HlpFlip => &[],
            Self::HlpSentiment => &["min_abs_z", "hours"],
            Self::PolyWhale => &["min_usd"],
        }
    }
}

/// Delivery target type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Telegram,
    Discord,
    Webhook,
}

impl ChannelKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Discord => "discord",
            Self::Webhook => "webhook",
        }
    }
    /// Default and maximum messages per minute.
    const fn rate_limits(self) -> (u32, u32) {
        match self {
            Self::Telegram => (20, 20),
            Self::Discord => (25, 25),
            Self::Webhook => (60, 600),
        }
    }
}

/// `side` filter: `long`/`short` for liquidations, `buy`/`sell` (aggressor) for trades.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SideFilter {
    Long,
    Short,
    Buy,
    Sell,
}

/// Validated filters of one rule. Unset keys stay `None` here; the engine
/// applies the documented defaults.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Filters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coins: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exchanges: Option<Vec<Exchange>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side: Option<SideFilter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kinds: Option<Vec<ChangeKind>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallets: Option<Vec<Address>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_distance_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_abs_hourly: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_oi_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_abs_z: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<u32>,
    #[serde(skip)]
    pub(crate) tag_mask: Option<Tags>,
}

/// Defaults applied when a filter key is absent.
pub(crate) mod defaults {
    pub const MAX_DISTANCE_PCT: f64 = 5.0;
    pub const MIN_ABS_Z: f64 = 2.0;
    pub const HOURS: u32 = 24;
}

/// One validated `[[rule]]`.
#[derive(Clone, Debug)]
pub struct Rule {
    pub name: String,
    pub kind: RuleKind,
    pub channels: Vec<String>,
    pub cooldown_secs: u64,
    pub enabled: bool,
    pub filters: Filters,
    pub(crate) channel_idx: Vec<usize>,
}

/// Resolved delivery target. Every token and URL is a [`Secret`]. `Debug`
/// shows the kind only: `chat_id` and `api_base` are redacted too.
#[derive(Clone)]
pub(crate) enum Target {
    Telegram {
        token: Secret,
        chat_id: String,
        api_base: String,
    },
    Discord {
        url: Secret,
    },
    Webhook {
        url: Secret,
        secret: Option<Secret>,
    },
}

impl fmt::Debug for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const R: &str = "***";
        match self {
            Self::Telegram { .. } => f
                .debug_struct("Telegram")
                .field("token", &R)
                .field("chat_id", &R)
                .field("api_base", &R)
                .finish(),
            Self::Discord { .. } => f.debug_struct("Discord").field("url", &R).finish(),
            Self::Webhook { secret, .. } => f
                .debug_struct("Webhook")
                .field("url", &R)
                .field("signed", &secret.is_some())
                .finish(),
        }
    }
}

/// One validated `[[channel]]` with its secrets resolved from the environment.
#[derive(Clone, Debug)]
pub struct ChannelConfig {
    pub name: String,
    pub kind: ChannelKind,
    pub rate_per_min: u32,
    pub queue_size: usize,
    pub(crate) target: Target,
}

/// A validated rules file. `Debug` output carries no secret.
#[derive(Clone, Debug, Default)]
pub struct AlertsConfig {
    pub(crate) channels: Vec<ChannelConfig>,
    pub(crate) rules: Vec<Rule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(default)]
    channel: Vec<RawChannel>,
    #[serde(default)]
    rule: Vec<RawRule>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ChatId {
    Int(i64),
    Str(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChannel {
    name: String,
    kind: ChannelKind,
    bot_token_env: Option<String>,
    chat_id: Option<ChatId>,
    chat_id_env: Option<String>,
    url_env: Option<String>,
    secret_env: Option<String>,
    rate_per_min: Option<u32>,
    queue_size: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    name: String,
    kind: RuleKind,
    channels: Vec<String>,
    cooldown_secs: Option<u64>,
    enabled: Option<bool>,
    min_usd: Option<f64>,
    coins: Option<Vec<String>>,
    exchanges: Option<Vec<Exchange>>,
    side: Option<String>,
    tags: Option<Vec<String>>,
    kinds: Option<Vec<ChangeKind>>,
    wallets: Option<Vec<String>>,
    max_distance_pct: Option<f64>,
    min_abs_hourly: Option<f64>,
    window: Option<String>,
    min_pct: Option<f64>,
    min_oi_usd: Option<f64>,
    min_abs_z: Option<f64>,
    hours: Option<u32>,
}

impl RawRule {
    fn present_filters(&self) -> Vec<&'static str> {
        [
            ("min_usd", self.min_usd.is_some()),
            ("coins", self.coins.is_some()),
            ("exchanges", self.exchanges.is_some()),
            ("side", self.side.is_some()),
            ("tags", self.tags.is_some()),
            ("kinds", self.kinds.is_some()),
            ("wallets", self.wallets.is_some()),
            ("max_distance_pct", self.max_distance_pct.is_some()),
            ("min_abs_hourly", self.min_abs_hourly.is_some()),
            ("window", self.window.is_some()),
            ("min_pct", self.min_pct.is_some()),
            ("min_oi_usd", self.min_oi_usd.is_some()),
            ("min_abs_z", self.min_abs_z.is_some()),
            ("hours", self.hours.is_some()),
        ]
        .into_iter()
        .filter_map(|(k, set)| set.then_some(k))
        .collect()
    }
}

impl AlertsConfig {
    /// Read and validate a rules file, resolving secrets from the process environment.
    ///
    /// The path must name a regular file (a symlink to one is fine) of at most
    /// [`MAX_FILE_BYTES`].
    ///
    /// # Errors
    /// Any IO, size, TOML, validation or environment problem.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let text = read_bounded(path)?;
        Self::parse_with_env(&text, |k| std::env::var(k).ok())
    }

    /// Parse and validate `text`, resolving secrets through `env` instead of
    /// the process environment.
    ///
    /// # Errors
    /// Any TOML, validation or environment problem.
    pub fn parse_with_env(
        text: &str,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<Self, ConfigError> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(ConfigError::TooLarge {
                size: text.len() as u64,
            });
        }
        let raw: RawFile = toml::from_str(text).map_err(|e| ConfigError::Parse(e.to_string()))?;
        if raw.channel.len() > MAX_CHANNELS {
            return Err(invalid(format!(
                "{} channels; at most {MAX_CHANNELS} are allowed",
                raw.channel.len()
            )));
        }
        if raw.rule.len() > MAX_RULES {
            return Err(invalid(format!(
                "{} rules; at most {MAX_RULES} are allowed",
                raw.rule.len()
            )));
        }
        let mut seen = HashSet::new();
        let mut channels = Vec::with_capacity(raw.channel.len());
        for c in raw.channel {
            check_name("channel", &c.name)?;
            if !seen.insert(c.name.clone()) {
                return Err(invalid(format!("duplicate channel name `{}`", c.name)));
            }
            channels.push(channel(c, &env)?);
        }
        let mut seen = HashSet::new();
        let mut rules = Vec::with_capacity(raw.rule.len());
        for r in raw.rule {
            check_name("rule", &r.name)?;
            if !seen.insert(r.name.clone()) {
                return Err(invalid(format!("duplicate rule name `{}`", r.name)));
            }
            rules.push(rule(r, &channels)?);
        }
        Ok(Self { channels, rules })
    }

    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }

    #[must_use]
    pub fn channels(&self) -> &[ChannelConfig] {
        &self.channels
    }
}

/// Parse with secrets from the process environment.
impl FromStr for AlertsConfig {
    type Err = ConfigError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse_with_env(s, |k| std::env::var(k).ok())
    }
}

fn invalid(msg: String) -> ConfigError {
    ConfigError::Invalid(msg)
}

fn read_bounded(path: &Path) -> Result<String, ConfigError> {
    let io = |source| ConfigError::Io {
        path: path.to_path_buf(),
        source,
    };
    // Check before opening: opening a FIFO would block.
    let meta = std::fs::metadata(path).map_err(io)?;
    if !meta.is_file() {
        return Err(ConfigError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(ConfigError::TooLarge { size: meta.len() });
    }
    let file = std::fs::File::open(path).map_err(io)?;
    // Re-check on the handle in case the path was swapped after the first check.
    let meta = file.metadata().map_err(io)?;
    if !meta.is_file() {
        return Err(ConfigError::NotRegularFile {
            path: path.to_path_buf(),
        });
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ConfigError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    String::from_utf8(bytes).map_err(|_| ConfigError::Parse("file is not valid UTF-8".to_owned()))
}

fn check_name(what: &str, name: &str) -> Result<(), ConfigError> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok {
        Ok(())
    } else {
        Err(invalid(format!(
            "{what} name {name:?} must be 1-{MAX_NAME} characters of A-Z, a-z, 0-9, `_`, `-`, `.`"
        )))
    }
}

fn valid_env_name(var: &str) -> bool {
    let mut bytes = var.bytes();
    let first_ok = bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
    first_ok && var.len() <= 128 && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Look up `var`; the error carries the variable name, never the value.
fn env_value(
    env: &impl Fn(&str) -> Option<String>,
    var: &str,
    context: &str,
) -> Result<String, ConfigError> {
    if !valid_env_name(var) {
        return Err(invalid(format!(
            "{context}: {var:?} is not a valid environment variable name"
        )));
    }
    match env(var) {
        Some(v) if !v.trim().is_empty() => Ok(v.trim().to_owned()),
        _ => Err(ConfigError::MissingEnv {
            var: var.to_owned(),
            context: context.to_owned(),
        }),
    }
}

fn bad_env(var: &str, reason: &'static str, context: &str) -> ConfigError {
    ConfigError::InvalidEnv {
        var: var.to_owned(),
        reason,
        context: context.to_owned(),
    }
}

/// https only; plain http is accepted for loopback hosts (local tests).
pub(crate) fn url_allowed(value: &str) -> Result<(), &'static str> {
    let url = reqwest::Url::parse(value).map_err(|_| "is not a valid URL")?;
    let host = url.host_str().ok_or("is not a URL with a host")?;
    match url.scheme() {
        "https" => Ok(()),
        "http" if is_loopback(host) => Ok(()),
        "http" => Err("is an http URL; only https is allowed (http only for loopback hosts)"),
        _ => Err("must be an https URL"),
    }
}

fn is_loopback(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn secret_url(
    env: &impl Fn(&str) -> Option<String>,
    var: &str,
    context: &str,
) -> Result<Secret, ConfigError> {
    let value = env_value(env, var, context)?;
    url_allowed(&value).map_err(|reason| bad_env(var, reason, context))?;
    Ok(Secret::new(value))
}

fn telegram_token_ok(t: &str) -> bool {
    (20..=128).contains(&t.len())
        && t.contains(':')
        && t.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
}

fn chat_id_ok(c: &str) -> bool {
    if let Some(user) = c.strip_prefix('@') {
        return (5..=32).contains(&user.len())
            && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    }
    let digits = c.strip_prefix('-').unwrap_or(c);
    (1..=20).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

fn channel(
    c: RawChannel,
    env: &impl Fn(&str) -> Option<String>,
) -> Result<ChannelConfig, ConfigError> {
    let ctx = format!("channel `{}`", c.name);
    let forbid = |set: bool, key: &str| -> Result<(), ConfigError> {
        if set {
            Err(invalid(format!(
                "{ctx}: `{key}` does not apply to kind `{}`",
                c.kind.as_str()
            )))
        } else {
            Ok(())
        }
    };
    let require = |v: &Option<String>, key: &str| -> Result<String, ConfigError> {
        v.clone().ok_or_else(|| {
            invalid(format!(
                "{ctx}: kind `{}` requires `{key}`",
                c.kind.as_str()
            ))
        })
    };
    let target = match c.kind {
        ChannelKind::Telegram => {
            forbid(c.url_env.is_some(), "url_env")?;
            forbid(c.secret_env.is_some(), "secret_env")?;
            let token_var = require(&c.bot_token_env, "bot_token_env")?;
            let token = env_value(env, &token_var, &format!("{ctx}, bot_token_env"))?;
            if !telegram_token_ok(&token) {
                return Err(bad_env(
                    &token_var,
                    "does not look like a Telegram bot token",
                    &ctx,
                ));
            }
            let chat_id = match (&c.chat_id, &c.chat_id_env) {
                (Some(_), Some(_)) | (None, None) => {
                    return Err(invalid(format!(
                        "{ctx}: set exactly one of `chat_id` or `chat_id_env`"
                    )));
                }
                (Some(ChatId::Int(i)), None) => i.to_string(),
                (Some(ChatId::Str(s)), None) => {
                    if !chat_id_ok(s) {
                        return Err(invalid(format!(
                            "{ctx}: `chat_id` must be a numeric id or an @channel username"
                        )));
                    }
                    s.clone()
                }
                (None, Some(var)) => {
                    let v = env_value(env, var, &format!("{ctx}, chat_id_env"))?;
                    if !chat_id_ok(&v) {
                        return Err(bad_env(
                            var,
                            "must be a numeric chat id or an @channel username",
                            &ctx,
                        ));
                    }
                    v
                }
            };
            Target::Telegram {
                token: Secret::new(token),
                chat_id,
                api_base: TELEGRAM_API.to_owned(),
            }
        }
        ChannelKind::Discord | ChannelKind::Webhook => {
            forbid(c.bot_token_env.is_some(), "bot_token_env")?;
            forbid(c.chat_id.is_some(), "chat_id")?;
            forbid(c.chat_id_env.is_some(), "chat_id_env")?;
            let url_var = require(&c.url_env, "url_env")?;
            let url = secret_url(env, &url_var, &format!("{ctx}, url_env"))?;
            if c.kind == ChannelKind::Discord {
                forbid(c.secret_env.is_some(), "secret_env")?;
                Target::Discord { url }
            } else {
                let secret = match &c.secret_env {
                    None => None,
                    Some(var) => {
                        let v = env_value(env, var, &format!("{ctx}, secret_env"))?;
                        if v.len() < MIN_WEBHOOK_SECRET {
                            return Err(bad_env(var, "must be at least 16 bytes long", &ctx));
                        }
                        Some(Secret::new(v))
                    }
                };
                Target::Webhook { url, secret }
            }
        }
    };
    let (default_rate, max_rate) = c.kind.rate_limits();
    let rate_per_min = c.rate_per_min.unwrap_or(default_rate);
    if !(1..=max_rate).contains(&rate_per_min) {
        return Err(invalid(format!(
            "{ctx}: `rate_per_min` must be 1-{max_rate} for kind `{}`",
            c.kind.as_str()
        )));
    }
    let queue_size = c.queue_size.unwrap_or(DEFAULT_QUEUE);
    if !(1..=MAX_QUEUE).contains(&queue_size) {
        return Err(invalid(format!(
            "{ctx}: `queue_size` must be 1-{MAX_QUEUE}"
        )));
    }
    Ok(ChannelConfig {
        name: c.name,
        kind: c.kind,
        rate_per_min,
        queue_size,
        target,
    })
}

/// `Some(v)` must be finite and within `[min, max]` (or `(min, max]` when `open_min`).
fn number(
    ctx: &str,
    key: &str,
    v: Option<f64>,
    min: f64,
    max: f64,
    open_min: bool,
) -> Result<Option<f64>, ConfigError> {
    let Some(x) = v else { return Ok(None) };
    let low_ok = if open_min { x > min } else { x >= min };
    if x.is_finite() && low_ok && x <= max {
        Ok(Some(x))
    } else {
        let open = if open_min { "(" } else { "[" };
        Err(invalid(format!(
            "{ctx}: `{key}` must be a finite number in {open}{min}, {max}]"
        )))
    }
}

fn list<T>(ctx: &str, key: &str, v: Option<Vec<T>>) -> Result<Option<Vec<T>>, ConfigError> {
    match v {
        Some(items) if items.is_empty() => Err(invalid(format!(
            "{ctx}: `{key}` must not be empty (leave it out to match everything)"
        ))),
        Some(items) if items.len() > MAX_LIST => Err(invalid(format!(
            "{ctx}: `{key}` has {} entries; at most {MAX_LIST} are allowed",
            items.len()
        ))),
        other => Ok(other),
    }
}

fn tag_from_name(name: &str) -> Option<Tags> {
    Some(match name {
        "whale" => Tags::WHALE,
        "watchlist" => Tags::WATCHLIST,
        "smart" => Tags::SMART,
        "dumb" => Tags::DUMB,
        "hlp" => Tags::HLP,
        "liquidator" => Tags::LIQUIDATOR,
        _ => return None,
    })
}

fn rule(r: RawRule, channels: &[ChannelConfig]) -> Result<Rule, ConfigError> {
    let ctx = format!("rule `{}`", r.name);
    let allowed = r.kind.allowed();
    for key in r.present_filters() {
        if !allowed.contains(&key) {
            return Err(invalid(format!(
                "{ctx}: `{key}` does not apply to kind `{}` (allowed: {})",
                r.kind.as_str(),
                if allowed.is_empty() {
                    "none".to_owned()
                } else {
                    allowed.join(", ")
                }
            )));
        }
    }

    if r.channels.is_empty() {
        return Err(invalid(format!("{ctx}: `channels` must not be empty")));
    }
    let mut channel_idx = Vec::with_capacity(r.channels.len());
    for name in &r.channels {
        let Some(i) = channels.iter().position(|c| &c.name == name) else {
            return Err(invalid(format!("{ctx}: unknown channel `{name}`")));
        };
        if channel_idx.contains(&i) {
            return Err(invalid(format!("{ctx}: channel `{name}` is listed twice")));
        }
        channel_idx.push(i);
    }

    let cooldown_secs = r.cooldown_secs.unwrap_or(DEFAULT_COOLDOWN_SECS);
    if cooldown_secs > MAX_COOLDOWN_SECS {
        return Err(invalid(format!(
            "{ctx}: `cooldown_secs` must be at most {MAX_COOLDOWN_SECS}"
        )));
    }

    let coins = list(&ctx, "coins", r.coins)?;
    for c in coins.iter().flatten() {
        let ok = !c.is_empty()
            && c.len() <= MAX_COIN
            && c.chars().all(|ch| !ch.is_whitespace() && !ch.is_control());
        if !ok {
            return Err(invalid(format!(
                "{ctx}: coin {c:?} must be 1-{MAX_COIN} characters without spaces"
            )));
        }
    }

    let side = match r.side.as_deref() {
        None => None,
        Some(s) => {
            let parsed = match (r.kind, s) {
                (RuleKind::Liquidation, "long") => SideFilter::Long,
                (RuleKind::Liquidation, "short") => SideFilter::Short,
                (_, "buy") if r.kind != RuleKind::Liquidation => SideFilter::Buy,
                (_, "sell") if r.kind != RuleKind::Liquidation => SideFilter::Sell,
                _ => {
                    let expected = if r.kind == RuleKind::Liquidation {
                        "`long` or `short`"
                    } else {
                        "`buy` or `sell`"
                    };
                    return Err(invalid(format!("{ctx}: `side` must be {expected}")));
                }
            };
            Some(parsed)
        }
    };

    let tags = list(&ctx, "tags", r.tags)?;
    let tag_mask = match &tags {
        None => None,
        Some(names) => {
            let mut mask = Tags::empty();
            for n in names {
                let t = tag_from_name(n).ok_or_else(|| {
                    invalid(format!(
                        "{ctx}: unknown tag `{n}` (known: whale, watchlist, smart, dumb, hlp, liquidator)"
                    ))
                })?;
                mask = mask.union(t);
            }
            Some(mask)
        }
    };

    let wallets = match list(&ctx, "wallets", r.wallets)? {
        None => None,
        Some(raw) => {
            let mut out = Vec::with_capacity(raw.len());
            for (i, w) in raw.iter().enumerate() {
                let a: Address = w.parse().map_err(|_| {
                    invalid(format!(
                        "{ctx}: wallets[{i}] is not a 0x-prefixed 40-hex-digit address"
                    ))
                })?;
                out.push(a);
            }
            Some(out)
        }
    };

    let window = match r.window.as_deref() {
        None => None,
        Some(w) => {
            let parsed: Window = w
                .parse()
                .ok()
                .filter(|w: &Window| {
                    (Window::M5.as_ms()..=Window::H24.as_ms()).contains(&w.as_ms())
                })
                .ok_or_else(|| {
                    invalid(format!(
                        "{ctx}: `window` must be one of 5m, 10m, 15m, 1h, 2h, 3h, 4h, 12h, 24h"
                    ))
                })?;
            Some(parsed)
        }
    };

    if let Some(h) = r.hours {
        if !(1..=168).contains(&h) {
            return Err(invalid(format!("{ctx}: `hours` must be 1-168")));
        }
    }

    let filters = Filters {
        min_usd: number(&ctx, "min_usd", r.min_usd, 0.0, 1e12, false)?,
        coins,
        exchanges: list(&ctx, "exchanges", r.exchanges)?,
        side,
        tags,
        kinds: list(&ctx, "kinds", r.kinds)?,
        wallets,
        max_distance_pct: number(
            &ctx,
            "max_distance_pct",
            r.max_distance_pct,
            0.0,
            100.0,
            true,
        )?,
        min_abs_hourly: number(&ctx, "min_abs_hourly", r.min_abs_hourly, 0.0, 1.0, true)?,
        window,
        min_pct: number(&ctx, "min_pct", r.min_pct, 0.0, 10_000.0, true)?,
        min_oi_usd: number(&ctx, "min_oi_usd", r.min_oi_usd, 0.0, 1e13, false)?,
        min_abs_z: number(&ctx, "min_abs_z", r.min_abs_z, 0.0, 10.0, true)?,
        hours: r.hours,
        tag_mask,
    };

    let required: &[(&str, bool)] = match r.kind {
        RuleKind::Funding => &[("min_abs_hourly", filters.min_abs_hourly.is_some())],
        RuleKind::OiChange => &[
            ("window", filters.window.is_some()),
            ("min_pct", filters.min_pct.is_some()),
        ],
        _ => &[],
    };
    if let Some((key, _)) = required.iter().find(|(_, set)| !set) {
        return Err(invalid(format!(
            "{ctx}: kind `{}` requires `{key}`",
            r.kind.as_str()
        )));
    }

    Ok(Rule {
        name: r.name,
        kind: r.kind,
        channels: r.channels,
        cooldown_secs,
        enabled: r.enabled.unwrap_or(true),
        filters,
        channel_idx,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const TOKEN: &str = "123456789:AAH-very_secret_token_value";
    pub(crate) const HOOK_SECRET: &str = "0123456789abcdef-signing";

    pub(crate) fn env(k: &str) -> Option<String> {
        match k {
            "TG_TOKEN" => Some(TOKEN.to_owned()),
            "TG_CHAT" => Some("-1001234567890".to_owned()),
            "DISCORD_URL" => Some("https://discord.com/api/webhooks/1/secret-path".to_owned()),
            "HOOK_URL" => Some("https://hooks.example.com/hldl?key=hunter2".to_owned()),
            "HOOK_LOCAL" => Some("http://127.0.0.1:9/hook".to_owned()),
            "HOOK_HTTP" => Some("http://hooks.example.com/hldl-plain".to_owned()),
            "HOOK_SECRET" => Some(HOOK_SECRET.to_owned()),
            "SHORT_SECRET" => Some("short".to_owned()),
            "BLANK" => Some("   ".to_owned()),
            _ => None,
        }
    }

    pub(crate) const CHANNELS: &str = r#"
[[channel]]
name = "tg"
kind = "telegram"
bot_token_env = "TG_TOKEN"
chat_id = -1001234567890

[[channel]]
name = "discord"
kind = "discord"
url_env = "DISCORD_URL"

[[channel]]
name = "hook"
kind = "webhook"
url_env = "HOOK_URL"
secret_env = "HOOK_SECRET"
rate_per_min = 120
"#;

    pub(crate) fn parse(rules: &str) -> Result<AlertsConfig, ConfigError> {
        AlertsConfig::parse_with_env(&format!("{CHANNELS}\n{rules}"), env)
    }

    fn err(rules: &str) -> String {
        parse(rules).expect_err("should fail").to_string()
    }

    #[test]
    fn readme_example_parses() {
        let text = include_str!("../README.md");
        let start = text.find("```toml\n").expect("toml block") + "```toml\n".len();
        let end = start + text[start..].find("```").expect("block end");
        let full_env = |k: &str| match k {
            "HLDL_TG_TOKEN" => Some(TOKEN.to_owned()),
            "HLDL_DISCORD_WEBHOOK_URL" | "HLDL_HOOK_URL" => {
                Some("https://example.com/hook".to_owned())
            }
            "HLDL_HOOK_SECRET" => Some(HOOK_SECRET.to_owned()),
            _ => None,
        };
        let cfg = AlertsConfig::parse_with_env(&text[start..end], full_env).unwrap();
        assert_eq!(cfg.channels().len(), 3);
        let kinds: HashSet<RuleKind> = cfg.rules().iter().map(|r| r.kind).collect();
        assert_eq!(kinds.len(), 10, "README example covers every rule kind");
    }

    #[test]
    fn full_valid_file() {
        let cfg = parse(
            r#"
[[rule]]
name = "big-liqs"
kind = "liquidation"
channels = ["tg", "discord"]
min_usd = 1_000_000
coins = ["BTC", "eth"]
exchanges = ["hyperliquid", "binance"]
side = "long"
cooldown_secs = 0

[[rule]]
name = "whales"
kind = "whale_trade"
channels = ["hook"]
side = "buy"
tags = ["smart", "whale"]
enabled = false

[[rule]]
name = "oi"
kind = "oi_change"
channels = ["hook"]
window = "1h"
min_pct = 5.5
"#,
        )
        .unwrap();
        assert_eq!(cfg.channels().len(), 3);
        assert_eq!(cfg.channels()[0].rate_per_min, 20);
        assert_eq!(cfg.channels()[1].rate_per_min, 25);
        assert_eq!(cfg.channels()[2].rate_per_min, 120);
        let r = &cfg.rules()[0];
        assert_eq!(r.channel_idx, [0, 1]);
        assert_eq!(r.cooldown_secs, 0);
        assert_eq!(r.filters.min_usd, Some(1_000_000.0));
        assert_eq!(r.filters.side, Some(SideFilter::Long));
        let w = &cfg.rules()[1];
        assert!(!w.enabled);
        assert_eq!(w.cooldown_secs, DEFAULT_COOLDOWN_SECS);
        assert_eq!(w.filters.tag_mask, Some(Tags::SMART.union(Tags::WHALE)));
        assert_eq!(cfg.rules()[2].filters.window, Some(Window::H1));
    }

    #[test]
    fn debug_output_has_no_secrets() {
        let cfg = parse("").unwrap();
        let dbg = format!("{cfg:?}");
        for secret in [
            TOKEN,
            HOOK_SECRET,
            "secret-path",
            "hunter2",
            "-1001234567890",
            "api.telegram.org",
        ] {
            assert!(!dbg.contains(secret), "{secret} leaked in Debug");
        }
        let tg = Target::Telegram {
            token: Secret::new(TOKEN),
            chat_id: "@private_channel".to_owned(),
            api_base: "http://10.0.0.5:8081".to_owned(),
        };
        let dbg = format!("{tg:?}");
        assert_eq!(
            dbg,
            r#"Telegram { token: "***", chat_id: "***", api_base: "***" }"#
        );
    }

    #[test]
    fn unknown_keys_are_rejected_everywhere() {
        let top = AlertsConfig::parse_with_env("foo = 1\n", env).unwrap_err();
        assert!(top.to_string().contains("unknown field `foo`"), "{top}");
        let ch = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"d\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\nwebhook = \"x\"\n",
            env,
        )
        .unwrap_err();
        assert!(ch.to_string().contains("unknown field `webhook`"), "{ch}");
        let e =
            err("[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\nmin_usdd = 5\n");
        assert!(e.contains("unknown field `min_usdd`"), "{e}");
        let e = err("[[rule]]\nname = \"a\"\nkind = \"bogus\"\nchannels = [\"tg\"]\n");
        assert!(e.contains("unknown variant `bogus`"), "{e}");
    }

    #[test]
    fn filter_not_valid_for_kind_is_rejected() {
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\nmin_abs_z = 2\n",
        );
        assert!(
            e.contains("`min_abs_z` does not apply to kind `liquidation`"),
            "{e}"
        );
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\ncoins = [\"BTC\"]\n",
        );
        assert!(e.contains("allowed: none"), "{e}");
    }

    #[test]
    fn names_must_be_unique_and_channels_must_exist() {
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\n[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\n",
        );
        assert!(e.contains("duplicate rule name `a`"), "{e}");
        let e = err("[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"nope\"]\n");
        assert!(e.contains("unknown channel `nope`"), "{e}");
        let e = err("[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = []\n");
        assert!(e.contains("`channels` must not be empty"), "{e}");
        let e = err("[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\", \"tg\"]\n");
        assert!(e.contains("listed twice"), "{e}");
        let dup = format!(
            "{CHANNELS}\n[[channel]]\nname = \"tg\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\n"
        );
        let e = AlertsConfig::parse_with_env(&dup, env)
            .unwrap_err()
            .to_string();
        assert!(e.contains("duplicate channel name `tg`"), "{e}");
        let e = err("[[rule]]\nname = \"has space\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\n");
        assert!(e.contains("rule name"), "{e}");
    }

    #[test]
    fn numbers_must_be_finite_and_in_range() {
        for (kind, line) in [
            ("liquidation", "min_usd = -1"),
            ("liquidation", "min_usd = nan"),
            ("liquidation", "min_usd = inf"),
            ("near_liquidation", "max_distance_pct = 0"),
            ("near_liquidation", "max_distance_pct = 101"),
            ("funding", "min_abs_hourly = 2.0"),
            ("hlp_sentiment", "min_abs_z = 0"),
            ("hlp_sentiment", "hours = 0"),
            ("hlp_sentiment", "hours = 1000"),
        ] {
            let e = err(&format!(
                "[[rule]]\nname = \"a\"\nkind = \"{kind}\"\nchannels = [\"tg\"]\n{line}\n"
            ));
            assert!(e.contains("must be"), "{line}: {e}");
        }
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\ncooldown_secs = 9999999\n",
        );
        assert!(e.contains("cooldown_secs"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"oi_change\"\nchannels = [\"tg\"]\nwindow = \"7d\"\nmin_pct = 1\n",
        );
        assert!(e.contains("`window` must be one of"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"oi_change\"\nchannels = [\"tg\"]\nwindow = \"1h\"\n",
        );
        assert!(e.contains("requires `min_pct`"), "{e}");
        let e = err("[[rule]]\nname = \"a\"\nkind = \"funding\"\nchannels = [\"tg\"]\n");
        assert!(e.contains("requires `min_abs_hourly`"), "{e}");
    }

    #[test]
    fn list_and_enum_filters_are_validated() {
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\ncoins = []\n",
        );
        assert!(e.contains("must not be empty"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\nside = \"buy\"\n",
        );
        assert!(e.contains("`long` or `short`"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"whale_trade\"\nchannels = [\"tg\"]\nside = \"long\"\n",
        );
        assert!(e.contains("`buy` or `sell`"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"whale_trade\"\nchannels = [\"tg\"]\ntags = [\"rich\"]\n",
        );
        assert!(e.contains("unknown tag `rich`"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"position_change\"\nchannels = [\"tg\"]\nwallets = [\"0x12\"]\n",
        );
        assert!(e.contains("wallets[0]"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"position_change\"\nchannels = [\"tg\"]\nkinds = [\"exploded\"]\n",
        );
        assert!(e.contains("unknown variant `exploded`"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\nexchanges = [\"kraken\"]\n",
        );
        assert!(e.contains("unknown variant `kraken`"), "{e}");
        let e = err(
            "[[rule]]\nname = \"a\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\ncoins = [\"B TC\"]\n",
        );
        assert!(e.contains("without spaces"), "{e}");
    }

    #[test]
    fn missing_env_names_the_variable_never_a_value() {
        let text = "[[channel]]\nname = \"tg\"\nkind = \"telegram\"\nbot_token_env = \"NOPE_TOKEN\"\nchat_id = 1\n";
        let e = AlertsConfig::parse_with_env(text, env).unwrap_err();
        assert!(matches!(e, ConfigError::MissingEnv { ref var, .. } if var == "NOPE_TOKEN"));
        assert!(e.to_string().contains("NOPE_TOKEN"), "{e}");
        let text = "[[channel]]\nname = \"d\"\nkind = \"discord\"\nurl_env = \"BLANK\"\n";
        let e = AlertsConfig::parse_with_env(text, env).unwrap_err();
        assert!(e.to_string().contains("BLANK is not set or empty"), "{e}");
        // Set-but-invalid values are described, never echoed.
        let text = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"HOOK_URL\"\nsecret_env = \"SHORT_SECRET\"\n";
        let e = AlertsConfig::parse_with_env(text, env)
            .unwrap_err()
            .to_string();
        assert!(e.contains("SHORT_SECRET must be at least 16 bytes"), "{e}");
        assert!(!e.contains("short\""), "{e}");
        let text = "[[channel]]\nname = \"tg\"\nkind = \"telegram\"\nbot_token_env = \"HOOK_SECRET\"\nchat_id = 1\n";
        let e = AlertsConfig::parse_with_env(text, env)
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("Telegram bot token") && !e.contains(HOOK_SECRET),
            "{e}"
        );
    }

    #[test]
    fn http_urls_are_rejected_except_loopback() {
        let text = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"HOOK_HTTP\"\n";
        let e = AlertsConfig::parse_with_env(text, env)
            .unwrap_err()
            .to_string();
        assert!(e.contains("HOOK_HTTP is an http URL"), "{e}");
        assert!(!e.contains("hldl-plain"), "URL leaked: {e}");
        let text = "[[channel]]\nname = \"w\"\nkind = \"webhook\"\nurl_env = \"HOOK_LOCAL\"\n";
        assert!(AlertsConfig::parse_with_env(text, env).is_ok());
        for (url, ok) in [
            ("https://example.com/x", true),
            ("http://localhost:8080/x", true),
            ("http://[::1]:8080/x", true),
            ("http://127.0.0.1/x", true),
            ("http://10.0.0.1/x", false),
            ("ftp://example.com/x", false),
            ("not a url", false),
            ("file:///etc/passwd", false),
        ] {
            assert_eq!(url_allowed(url).is_ok(), ok, "{url}");
        }
    }

    #[test]
    fn channel_kind_specific_keys() {
        let e = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"tg\"\nkind = \"telegram\"\nbot_token_env = \"TG_TOKEN\"\n",
            env,
        )
        .unwrap_err()
        .to_string();
        assert!(
            e.contains("exactly one of `chat_id` or `chat_id_env`"),
            "{e}"
        );
        let ok = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"tg\"\nkind = \"telegram\"\nbot_token_env = \"TG_TOKEN\"\nchat_id_env = \"TG_CHAT\"\n",
            env,
        )
        .unwrap();
        assert!(
            matches!(&ok.channels()[0].target, Target::Telegram { chat_id, .. } if chat_id == "-1001234567890")
        );
        let e = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"d\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\nsecret_env = \"HOOK_SECRET\"\n",
            env,
        )
        .unwrap_err()
        .to_string();
        assert!(
            e.contains("`secret_env` does not apply to kind `discord`"),
            "{e}"
        );
        let e = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"d\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\nrate_per_min = 26\n",
            env,
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("`rate_per_min` must be 1-25"), "{e}");
        let e = AlertsConfig::parse_with_env(
            "[[channel]]\nname = \"tg\"\nkind = \"telegram\"\nbot_token_env = \"TG_TOKEN\"\nchat_id = \"bad id\"\n",
            env,
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("numeric id or an @channel"), "{e}");
    }

    #[test]
    fn rule_and_channel_counts_are_capped() {
        let mut text = String::from(CHANNELS);
        for i in 0..=MAX_RULES {
            text.push_str(&format!(
                "[[rule]]\nname = \"r{i}\"\nkind = \"hlp_flip\"\nchannels = [\"tg\"]\n"
            ));
        }
        let e = AlertsConfig::parse_with_env(&text, env)
            .unwrap_err()
            .to_string();
        assert!(e.contains("at most 200"), "{e}");
        let mut text = String::new();
        for i in 0..=MAX_CHANNELS {
            text.push_str(&format!(
                "[[channel]]\nname = \"c{i}\"\nkind = \"discord\"\nurl_env = \"DISCORD_URL\"\n"
            ));
        }
        let e = AlertsConfig::parse_with_env(&text, env)
            .unwrap_err()
            .to_string();
        assert!(e.contains("at most 20"), "{e}");
    }

    #[test]
    fn from_file_checks_kind_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let e = AlertsConfig::from_file(dir.path()).unwrap_err();
        assert!(matches!(e, ConfigError::NotRegularFile { .. }), "{e}");
        let missing = dir.path().join("missing.toml");
        assert!(matches!(
            AlertsConfig::from_file(&missing).unwrap_err(),
            ConfigError::Io { .. }
        ));
        let big = dir.path().join("big.toml");
        std::fs::write(
            &big,
            vec![b'#'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1],
        )
        .unwrap();
        assert!(matches!(
            AlertsConfig::from_file(&big).unwrap_err(),
            ConfigError::TooLarge { .. }
        ));
        let ok = dir.path().join("ok.toml");
        std::fs::write(&ok, "# no rules yet\n").unwrap();
        let cfg = AlertsConfig::from_file(&ok).unwrap();
        assert!(cfg.rules().is_empty() && cfg.channels().is_empty());
        let bin = dir.path().join("bin.toml");
        std::fs::write(&bin, [0xff, 0xfe]).unwrap();
        assert!(matches!(
            AlertsConfig::from_file(&bin).unwrap_err(),
            ConfigError::Parse(_)
        ));
    }

    #[test]
    fn from_str_uses_process_env() {
        let e = "[[channel]]\nname = \"d\"\nkind = \"discord\"\nurl_env = \"HLDL_ALERTS_TEST_UNSET_VAR_7F3A\"\n"
            .parse::<AlertsConfig>()
            .unwrap_err();
        assert!(matches!(e, ConfigError::MissingEnv { .. }), "{e}");
    }
}
