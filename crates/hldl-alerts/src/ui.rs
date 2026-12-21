//! Channels and rules managed from the terminal: validation, the `notify.json` schema, the
//! merge into the TOML configuration, Telegram chat discovery and test messages.

use std::{collections::HashSet, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    config::{
        AlertsConfig, ChannelConfig, ChannelKind, DEFAULT_QUEUE, Filters, Rule, RuleKind, Target,
    },
    deliver::{Outgoing, send_once},
    engine::FiredAlert,
    format::{Message, clean},
    price::{PriceAlert, check_price_alerts},
    secret::Secret,
};

/// Channel and rule names with this prefix belong to the terminal; the TOML file may not use it.
pub const UI_PREFIX: &str = "ui-";
pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_UI_RULES: usize = 6;
pub const MAX_UI_COINS: usize = 50;
/// A terminal `funding` rule fires at |hourly funding| of 0.05 % or more.
pub const UI_FUNDING_MIN_ABS_HOURLY: f64 = 0.0005;
/// Largest `notify.json` read; room for 200 price alerts with full notes.
pub const MAX_STORE_BYTES: u64 = 256 * 1024;

const TELEGRAM_API: &str = "https://api.telegram.org";
const DISCORD_HOSTS: [&str; 2] = ["https://discord.com", "https://discordapp.com"];
const DISCORD_PATH: &str = "/api/webhooks/";
const MAX_COOLDOWN_SECS: u64 = 7 * 24 * 3600;
const MAX_COIN: usize = 40;
const DISCOVER_REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const DISCOVER_TOTAL_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_CHATS: usize = 50;
const MAX_CHAT_TITLE: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiRuleKind {
    Liquidation,
    WhaleTrade,
    PositionChange,
    NearLiquidation,
    HlpFlip,
    Funding,
}

impl UiRuleKind {
    #[must_use]
    pub const fn rule_kind(self) -> RuleKind {
        match self {
            Self::Liquidation => RuleKind::Liquidation,
            Self::WhaleTrade => RuleKind::WhaleTrade,
            Self::PositionChange => RuleKind::PositionChange,
            Self::NearLiquidation => RuleKind::NearLiquidation,
            Self::HlpFlip => RuleKind::HlpFlip,
            Self::Funding => RuleKind::Funding,
        }
    }

    /// Which of `min_usd`, `coins`, `max_distance_pct` apply.
    const fn fields(self) -> (bool, bool, bool) {
        match self {
            Self::Liquidation | Self::WhaleTrade | Self::PositionChange => (true, true, false),
            Self::NearLiquidation => (true, true, true),
            Self::HlpFlip => (false, false, false),
            Self::Funding => (false, true, false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiChannel {
    Telegram,
    Discord,
}

impl UiChannel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Discord => "discord",
        }
    }

    /// Engine channel name: `ui-telegram` or `ui-discord`.
    #[must_use]
    pub const fn channel_name(self) -> &'static str {
        match self {
            Self::Telegram => "ui-telegram",
            Self::Discord => "ui-discord",
        }
    }
}

fn default_cooldown() -> u64 {
    crate::DEFAULT_COOLDOWN_SECS
}

/// A rule template. Fields that do not apply to the kind must be `null` or empty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiRule {
    pub kind: UiRuleKind,
    pub enabled: bool,
    #[serde(default)]
    pub min_usd: Option<f64>,
    /// Empty means every coin.
    #[serde(default)]
    pub coins: Vec<String>,
    #[serde(default)]
    pub max_distance_pct: Option<f64>,
    #[serde(default = "default_cooldown")]
    pub cooldown_secs: u64,
    #[serde(default)]
    pub channels: Vec<UiChannel>,
}

/// Names the field and describes the problem; never holds the value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{field}: {reason}")]
pub struct FieldError {
    pub field: String,
    pub reason: &'static str,
}

fn field_err(field: impl Into<String>, reason: &'static str) -> FieldError {
    FieldError {
        field: field.into(),
        reason,
    }
}

fn digits(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

fn token_chars(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// `^\d{5,12}:[A-Za-z0-9_-]{30,64}$`
pub fn check_bot_token(s: &str) -> Result<(), FieldError> {
    let ok = s
        .split_once(':')
        .is_some_and(|(id, secret)| digits(id, 5, 12) && token_chars(secret, 30, 64));
    ok.then_some(())
        .ok_or_else(|| field_err("bot_token", "does not look like a Telegram bot token"))
}

/// `^-?\d{1,20}$`
pub fn check_chat_id(s: &str) -> Result<(), FieldError> {
    digits(s.strip_prefix('-').unwrap_or(s), 1, 20)
        .then_some(())
        .ok_or_else(|| field_err("chat_id", "must be a numeric Telegram chat id"))
}

/// `^https://(discord\.com|discordapp\.com)/api/webhooks/\d{5,25}/[A-Za-z0-9_-]{20,100}$`
pub fn check_webhook_url(s: &str) -> Result<(), FieldError> {
    let ok = DISCORD_HOSTS
        .iter()
        .find_map(|h| s.strip_prefix(h)?.strip_prefix(DISCORD_PATH))
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(id, token)| digits(id, 5, 25) && token_chars(token, 20, 100));
    ok.then_some(()).ok_or_else(|| {
        field_err(
            "webhook_url",
            "must be a Discord webhook URL (https://discord.com/api/webhooks/<id>/<token>)",
        )
    })
}

/// `^\d{15,22}$`
pub fn check_mention(s: &str) -> Result<(), FieldError> {
    digits(s, 15, 22)
        .then_some(())
        .ok_or_else(|| field_err("mention_user_id", "must be a numeric Discord user id"))
}

fn username_ok(s: &str) -> bool {
    (5..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn coin_ok(c: &str) -> bool {
    (1..=MAX_COIN).contains(&c.len())
        && c.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-' | b'.' | b'@' | b'/')
        })
}

fn finite_in(x: f64, min: f64, max: f64, open_min: bool) -> bool {
    let low = if open_min { x > min } else { x >= min };
    x.is_finite() && low && x <= max
}

/// At most [`MAX_UI_RULES`], one per kind, and only the fields each kind uses.
pub fn check_rules(rules: &[UiRule]) -> Result<(), FieldError> {
    if rules.len() > MAX_UI_RULES {
        return Err(field_err("rules", "at most 6 rules, one per kind"));
    }
    let mut kinds = HashSet::new();
    for (i, r) in rules.iter().enumerate() {
        let f = |name: &str| format!("rules[{i}].{name}");
        if !kinds.insert(r.kind) {
            return Err(field_err(
                f("kind"),
                "appears twice; at most one rule per kind",
            ));
        }
        let (usd, coins, distance) = r.kind.fields();
        if let Some(x) = r.min_usd {
            if !usd {
                return Err(field_err(
                    f("min_usd"),
                    "does not apply to this kind; send null",
                ));
            }
            if !finite_in(x, 0.0, 1e12, false) {
                return Err(field_err(f("min_usd"), "must be between 0 and 1e12"));
            }
        }
        if !r.coins.is_empty() && !coins {
            return Err(field_err(
                f("coins"),
                "does not apply to this kind; send []",
            ));
        }
        if r.coins.len() > MAX_UI_COINS {
            return Err(field_err(f("coins"), "at most 50 coins"));
        }
        if let Some(j) = r.coins.iter().position(|c| !coin_ok(c)) {
            return Err(field_err(
                format!("rules[{i}].coins[{j}]"),
                "must be 1-40 characters of A-Z, a-z, 0-9, `:_-.@/`",
            ));
        }
        if let Some(x) = r.max_distance_pct {
            if !distance {
                return Err(field_err(
                    f("max_distance_pct"),
                    "does not apply to this kind; send null",
                ));
            }
            if !finite_in(x, 0.0, 100.0, true) {
                return Err(field_err(
                    f("max_distance_pct"),
                    "must be above 0 and at most 100",
                ));
            }
        }
        if r.cooldown_secs > MAX_COOLDOWN_SECS {
            return Err(field_err(f("cooldown_secs"), "must be at most 604800"));
        }
        let mut seen = HashSet::new();
        if r.channels.iter().any(|c| !seen.insert(*c)) {
            return Err(field_err(f("channels"), "lists a channel twice"));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiTelegram {
    pub bot_token: Secret,
    pub chat_id: String,
    pub bot_username: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UiDiscord {
    pub webhook_url: Secret,
    pub mention_user_id: Option<String>,
}

/// Everything the terminal manages. `Debug` prints secrets as `Secret(***)`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiSettings {
    pub telegram: Option<UiTelegram>,
    pub discord: Option<UiDiscord>,
    pub rules: Vec<UiRule>,
    /// Newest first.
    pub price_alerts: Vec<PriceAlert>,
}

/// `notify.json` could not be used. The text names fields and positions, never values.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("not valid notify settings JSON (line {line}, column {column})")]
    Syntax { line: usize, column: usize },
    #[error("unsupported schema version {0}; this build reads version 1")]
    Version(u32),
    #[error("{0}")]
    Field(FieldError),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    version: u32,
    #[serde(default)]
    telegram: Option<StoredTelegram>,
    #[serde(default)]
    discord: Option<StoredDiscord>,
    #[serde(default)]
    rules: Vec<UiRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    price_alerts: Vec<PriceAlert>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredTelegram {
    bot_token: String,
    chat_id: String,
    #[serde(default)]
    bot_username: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredDiscord {
    webhook_url: String,
    #[serde(default)]
    mention_user_id: Option<String>,
}

fn prefixed(prefix: &str, e: FieldError) -> StoreError {
    StoreError::Field(FieldError {
        field: format!("{prefix}.{}", e.field),
        reason: e.reason,
    })
}

impl UiSettings {
    /// Parses and validates `notify.json`.
    pub fn from_json(bytes: &[u8]) -> Result<Self, StoreError> {
        let s: Stored = serde_json::from_slice(bytes).map_err(|e| StoreError::Syntax {
            line: e.line(),
            column: e.column(),
        })?;
        if s.version != SCHEMA_VERSION {
            return Err(StoreError::Version(s.version));
        }
        let telegram = match s.telegram {
            None => None,
            Some(t) => {
                check_bot_token(&t.bot_token).map_err(|e| prefixed("telegram", e))?;
                check_chat_id(&t.chat_id).map_err(|e| prefixed("telegram", e))?;
                if t.bot_username.as_deref().is_some_and(|u| !username_ok(u)) {
                    return Err(prefixed(
                        "telegram",
                        field_err("bot_username", "is not a Telegram username"),
                    ));
                }
                Some(UiTelegram {
                    bot_token: Secret::new(t.bot_token),
                    chat_id: t.chat_id,
                    bot_username: t.bot_username,
                })
            }
        };
        let discord = match s.discord {
            None => None,
            Some(d) => {
                check_webhook_url(&d.webhook_url).map_err(|e| prefixed("discord", e))?;
                if let Some(m) = &d.mention_user_id {
                    check_mention(m).map_err(|e| prefixed("discord", e))?;
                }
                Some(UiDiscord {
                    webhook_url: Secret::new(d.webhook_url),
                    mention_user_id: d.mention_user_id,
                })
            }
        };
        check_rules(&s.rules).map_err(StoreError::Field)?;
        check_price_alerts(&s.price_alerts).map_err(StoreError::Field)?;
        Ok(Self {
            telegram,
            discord,
            rules: s.rules,
            price_alerts: s.price_alerts,
        })
    }

    /// The `notify.json` bytes, secrets included.
    #[must_use]
    pub fn to_json(&self) -> Vec<u8> {
        let stored = Stored {
            version: SCHEMA_VERSION,
            telegram: self.telegram.as_ref().map(|t| StoredTelegram {
                bot_token: t.bot_token.expose().to_owned(),
                chat_id: t.chat_id.clone(),
                bot_username: t.bot_username.clone(),
            }),
            discord: self.discord.as_ref().map(|d| StoredDiscord {
                webhook_url: d.webhook_url.expose().to_owned(),
                mention_user_id: d.mention_user_id.clone(),
            }),
            rules: self.rules.clone(),
            price_alerts: self.price_alerts.clone(),
        };
        let mut out = serde_json::to_vec_pretty(&stored).unwrap_or_default();
        out.push(b'\n');
        out
    }

    #[must_use]
    pub fn configured(&self, ch: UiChannel) -> bool {
        match ch {
            UiChannel::Telegram => self.telegram.is_some(),
            UiChannel::Discord => self.discord.is_some(),
        }
    }

    /// Holds no secret: tokens and URLs appear as their last 4 characters.
    #[must_use]
    pub fn view(&self) -> UiView {
        UiView {
            telegram: TelegramView {
                configured: self.telegram.is_some(),
                bot_username: self.telegram.as_ref().and_then(|t| t.bot_username.clone()),
                chat_id: self.telegram.as_ref().map(|t| t.chat_id.clone()),
                token_hint: self.telegram.as_ref().map(|t| hint(&t.bot_token)),
            },
            discord: DiscordView {
                configured: self.discord.is_some(),
                mention_user_id: self
                    .discord
                    .as_ref()
                    .and_then(|d| d.mention_user_id.clone()),
                url_hint: self.discord.as_ref().map(|d| hint(&d.webhook_url)),
            },
            rules: self.rules.clone(),
        }
    }
}

fn hint(s: &Secret) -> String {
    let v = s.expose();
    let start = v.char_indices().rev().nth(3).map_or(0, |(i, _)| i);
    v[start..].to_owned()
}

#[derive(Clone, Debug, Serialize)]
pub struct TelegramView {
    pub configured: bool,
    pub bot_username: Option<String>,
    pub chat_id: Option<String>,
    pub token_hint: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DiscordView {
    pub configured: bool,
    pub mention_user_id: Option<String>,
    pub url_hint: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct UiView {
    pub telegram: TelegramView,
    pub discord: DiscordView,
    pub rules: Vec<UiRule>,
}

/// Where Telegram and Discord requests go. Production uses the public hosts; tests point both at a loopback stub.
#[derive(Clone, Debug)]
pub struct Endpoints {
    telegram: String,
    discord: Option<String>,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            telegram: TELEGRAM_API.to_owned(),
            discord: None,
        }
    }
}

impl Endpoints {
    /// Sends every request to `base` (for example `http://127.0.0.1:4000`) instead of the public hosts.
    #[must_use]
    pub fn with_base(base: &str) -> Self {
        Self {
            telegram: base.to_owned(),
            discord: Some(base.to_owned()),
        }
    }

    fn discord_url(&self, url: &Secret) -> Secret {
        match &self.discord {
            None => url.clone(),
            Some(base) => {
                let v = url.expose();
                let path = DISCORD_HOSTS
                    .iter()
                    .find_map(|h| v.strip_prefix(h))
                    .unwrap_or(v);
                Secret::new(format!("{base}{path}"))
            }
        }
    }
}

fn ui_channel(ui: &UiSettings, ch: UiChannel, ep: &Endpoints) -> Option<ChannelConfig> {
    let (kind, target) = match ch {
        UiChannel::Telegram => {
            let t = ui.telegram.as_ref()?;
            (
                ChannelKind::Telegram,
                Target::Telegram {
                    token: t.bot_token.clone(),
                    chat_id: t.chat_id.clone(),
                    api_base: ep.telegram.clone(),
                },
            )
        }
        UiChannel::Discord => {
            let d = ui.discord.as_ref()?;
            (
                ChannelKind::Discord,
                Target::Discord {
                    url: ep.discord_url(&d.webhook_url),
                    mention: d.mention_user_id.clone(),
                },
            )
        }
    };
    Some(ChannelConfig {
        name: ch.channel_name().to_owned(),
        kind,
        rate_per_min: kind.rate_limits().0,
        queue_size: DEFAULT_QUEUE,
        target,
    })
}

/// The TOML configuration plus the terminal's channels and rules. A rule whose channels are all
/// unconfigured is left out.
#[must_use]
pub fn merge(base: &AlertsConfig, ui: &UiSettings, ep: &Endpoints) -> AlertsConfig {
    let mut channels = base.channels.clone();
    channels.extend(
        [UiChannel::Telegram, UiChannel::Discord]
            .into_iter()
            .filter_map(|ch| ui_channel(ui, ch, ep)),
    );
    let mut rules = base.rules.clone();
    for r in &ui.rules {
        let names: Vec<String> = r
            .channels
            .iter()
            .filter(|c| ui.configured(**c))
            .map(|c| c.channel_name().to_owned())
            .collect();
        let channel_idx: Vec<usize> = names
            .iter()
            .filter_map(|n| channels.iter().position(|c| &c.name == n))
            .collect();
        if channel_idx.is_empty() {
            continue;
        }
        let distance = r.kind == UiRuleKind::NearLiquidation;
        rules.push(Rule {
            name: format!("{UI_PREFIX}{}", r.kind.rule_kind().as_str()),
            kind: r.kind.rule_kind(),
            channels: names,
            cooldown_secs: r.cooldown_secs,
            enabled: r.enabled,
            filters: Filters {
                min_usd: r.min_usd,
                coins: (!r.coins.is_empty()).then(|| r.coins.clone()),
                max_distance_pct: r.max_distance_pct.filter(|_| distance),
                min_abs_hourly: (r.kind == UiRuleKind::Funding)
                    .then_some(UI_FUNDING_MIN_ABS_HOURLY),
                ..Filters::default()
            },
            channel_idx,
        });
    }
    AlertsConfig { channels, rules }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{} is not configured", .0.as_str())]
pub struct NotConfigured(pub UiChannel);

/// Sends one test message, without retries. `Ok(Err(reason))` is a failed delivery; the reason holds no secret.
pub async fn send_test(
    ui: &UiSettings,
    ch: UiChannel,
    ep: &Endpoints,
) -> Result<Result<(), String>, NotConfigured> {
    let channel = ui_channel(ui, ch, ep).ok_or(NotConfigured(ch))?;
    let out = Outgoing::new(
        FiredAlert {
            id: 0,
            rule: "test".to_owned(),
            kind: RuleKind::HlpFlip,
            time: hldl_core::now_ms(),
            subject: "test".to_owned(),
            text: String::new(),
            data: serde_json::Value::Null,
            channels: vec![channel.name.clone()],
        },
        Message {
            title: "HL-DL-API test message".to_owned(),
            lines: vec!["Alerts from this server will arrive here.".to_owned()],
        },
    );
    Ok(send_once(&channel.target, &out).await)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiscoveredChat {
    pub id: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Discovered {
    pub bot_username: String,
    pub chats: Vec<DiscoveredChat>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DiscoverError {
    #[error("Telegram rejected the bot token")]
    Rejected,
    #[error(
        "the bot has a webhook set, so getUpdates does not work; remove it with deleteWebhook or enter the chat id by hand"
    )]
    WebhookActive,
    #[error("another program is reading this bot's updates; stop it and try again")]
    Conflict,
    #[error("Telegram did not answer in time")]
    Timeout,
    #[error("Telegram request failed: {0}")]
    Upstream(String),
}

#[derive(Deserialize)]
struct Envelope {
    ok: bool,
    #[serde(default)]
    result: serde_json::Value,
    #[serde(default)]
    description: Option<String>,
}

enum FetchError {
    Timeout,
    Failed(String),
}

impl From<FetchError> for DiscoverError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Timeout => Self::Timeout,
            FetchError::Failed(m) => Self::Upstream(m),
        }
    }
}

impl From<FetchError> for WebhookError {
    fn from(e: FetchError) -> Self {
        match e {
            FetchError::Timeout => Self::Timeout,
            FetchError::Failed(m) => Self::Upstream(m),
        }
    }
}

/// Status and body, at most `MAX_RESPONSE_BYTES`. The URL may hold a secret, so no error carries it.
async fn get_capped(client: &reqwest::Client, url: String) -> Result<(u16, Vec<u8>), FetchError> {
    let failed = |e: reqwest::Error| {
        if e.is_timeout() {
            FetchError::Timeout
        } else {
            FetchError::Failed(e.without_url().to_string())
        }
    };
    let mut resp = client.get(url).send().await.map_err(failed)?;
    let status = resp.status().as_u16();
    let mut body = Vec::new();
    while let Some(c) = resp.chunk().await.map_err(failed)? {
        if body.len() + c.len() > MAX_RESPONSE_BYTES {
            return Err(FetchError::Failed("response too large".to_owned()));
        }
        body.extend_from_slice(&c);
    }
    Ok((status, body))
}

/// GET `<base>/bot<token>/<method>`.
async fn telegram_call(
    client: &reqwest::Client,
    token: &Secret,
    ep: &Endpoints,
    method: &str,
) -> Result<serde_json::Value, DiscoverError> {
    let url = format!("{}/bot{}/{method}", ep.telegram, token.expose());
    let (status, body) = get_capped(client, url).await?;
    let env: Option<Envelope> = serde_json::from_slice(&body).ok();
    match status {
        200 => match env {
            Some(Envelope {
                ok: true, result, ..
            }) => Ok(result),
            _ => Err(DiscoverError::Upstream("unexpected response".to_owned())),
        },
        401 | 404 => Err(DiscoverError::Rejected),
        409 => {
            let webhook = env
                .and_then(|e| e.description)
                .is_some_and(|d| d.to_ascii_lowercase().contains("webhook"));
            Err(if webhook {
                DiscoverError::WebhookActive
            } else {
                DiscoverError::Conflict
            })
        }
        s => Err(DiscoverError::Upstream(format!("HTTP {s}"))),
    }
}

fn discover_client() -> Result<reqwest::Client, FetchError> {
    reqwest::Client::builder()
        .timeout(DISCOVER_REQUEST_TIMEOUT)
        .connect_timeout(DISCOVER_REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("hldl-alerts/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| FetchError::Failed(e.without_url().to_string()))
}

async fn get_me(
    client: &reqwest::Client,
    token: &Secret,
    ep: &Endpoints,
) -> Result<String, DiscoverError> {
    let me = telegram_call(client, token, ep, "getMe").await?;
    me.get("username")
        .and_then(serde_json::Value::as_str)
        .filter(|u| username_ok(u))
        .map(str::to_owned)
        .ok_or_else(|| DiscoverError::Upstream("getMe returned no username".to_owned()))
}

/// `getMe`: checks the token and returns the bot's username. At most 10 s.
pub async fn bot_username(token: &Secret, ep: &Endpoints) -> Result<String, DiscoverError> {
    let client = discover_client()?;
    tokio::time::timeout(DISCOVER_TOTAL_TIMEOUT, get_me(&client, token, ep))
        .await
        .map_err(|_| DiscoverError::Timeout)?
}

/// `getMe`, then `getUpdates` without an offset, so no update is confirmed and the bot's
/// `allowed_updates` setting is left as it is. Chats are newest first. At most 10 s in total.
pub async fn discover(token: &Secret, ep: &Endpoints) -> Result<Discovered, DiscoverError> {
    let client = discover_client()?;
    let run = async {
        let bot_username = get_me(&client, token, ep).await?;
        let updates = telegram_call(&client, token, ep, "getUpdates?limit=100&timeout=0").await?;
        Ok(Discovered {
            bot_username,
            chats: chats_of(&updates),
        })
    };
    tokio::time::timeout(DISCOVER_TOTAL_TIMEOUT, run)
        .await
        .map_err(|_| DiscoverError::Timeout)?
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WebhookError {
    #[error("Discord does not recognise this webhook URL")]
    Rejected,
    #[error("Discord did not answer in time")]
    Timeout,
    #[error("Discord request failed: {0}")]
    Upstream(String),
}

/// GET on the webhook URL, which Discord answers with the webhook's details; nothing is posted. At most 10 s.
pub async fn check_webhook(url: &Secret, ep: &Endpoints) -> Result<(), WebhookError> {
    let client = discover_client()?;
    let run = async {
        let (status, body) = get_capped(&client, ep.discord_url(url).expose().to_owned()).await?;
        match status {
            200 => serde_json::from_slice::<serde_json::Value>(&body)
                .ok()
                .filter(|v| v.get("id").is_some_and(serde_json::Value::is_string))
                .map(|_| ())
                .ok_or_else(|| WebhookError::Upstream("unexpected response".to_owned())),
            401 | 403 | 404 => Err(WebhookError::Rejected),
            s => Err(WebhookError::Upstream(format!("HTTP {s}"))),
        }
    };
    tokio::time::timeout(DISCOVER_TOTAL_TIMEOUT, run)
        .await
        .map_err(|_| WebhookError::Timeout)?
}

/// Every `chat` object one level inside each update (message, channel_post, my_chat_member, ...).
fn chats_of(updates: &serde_json::Value) -> Vec<DiscoveredChat> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let list = updates.as_array().map_or(&[][..], Vec::as_slice);
    for update in list.iter().rev() {
        let Some(obj) = update.as_object() else {
            continue;
        };
        for chat in obj.values().filter_map(|v| v.get("chat")) {
            let Some(id) = chat.get("id").and_then(serde_json::Value::as_i64) else {
                continue;
            };
            let kind = chat
                .get("type")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if !matches!(kind, "private" | "group" | "supergroup" | "channel") || !seen.insert(id) {
                continue;
            }
            out.push(DiscoveredChat {
                id: id.to_string(),
                title: chat_title(chat, id),
                kind: kind.to_owned(),
            });
            if out.len() >= MAX_CHATS {
                return out;
            }
        }
    }
    out
}

fn chat_title(chat: &serde_json::Value, id: i64) -> String {
    let s = |k: &str| {
        chat.get(k)
            .and_then(serde_json::Value::as_str)
            .map(clean)
            .filter(|v| !v.is_empty())
    };
    let name = s("title")
        .or_else(|| {
            let full = [s("first_name"), s("last_name")]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            (!full.is_empty()).then_some(full)
        })
        .or_else(|| s("username").map(|u| format!("@{u}")))
        .unwrap_or_else(|| id.to_string());
    name.chars().take(MAX_CHAT_TITLE).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::deliver::tests::stub;

    pub(crate) const TOKEN: &str = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawQ";
    const URL: &str = "https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_-0123456789";

    fn rule(kind: UiRuleKind) -> UiRule {
        UiRule {
            kind,
            enabled: true,
            min_usd: None,
            coins: Vec::new(),
            max_distance_pct: None,
            cooldown_secs: 60,
            channels: vec![UiChannel::Telegram, UiChannel::Discord],
        }
    }

    fn settings() -> UiSettings {
        UiSettings {
            telegram: Some(UiTelegram {
                bot_token: Secret::new(TOKEN),
                chat_id: "-1001234567890".to_owned(),
                bot_username: Some("hldl_bot".to_owned()),
            }),
            discord: Some(UiDiscord {
                webhook_url: Secret::new(URL),
                mention_user_id: Some("123456789012345678".to_owned()),
            }),
            rules: vec![
                UiRule {
                    min_usd: Some(1e6),
                    coins: vec!["BTC".to_owned()],
                    ..rule(UiRuleKind::Liquidation)
                },
                UiRule {
                    max_distance_pct: Some(2.5),
                    channels: vec![UiChannel::Discord],
                    ..rule(UiRuleKind::NearLiquidation)
                },
                rule(UiRuleKind::Funding),
            ],
            price_alerts: Vec::new(),
        }
    }

    #[test]
    fn token_pattern() {
        for (t, ok) in [
            (TOKEN, true),
            ("12345:abcdefghijklmnopqrstuvwxyz0123", true),
            ("1234:abcdefghijklmnopqrstuvwxyz0123", false),
            ("1234567890123:abcdefghijklmnopqrstuvwxyz0123", false),
            ("12345:short", false),
            ("12345:abcdefghijklmnopqrstuvwxyz012!", false),
            (&format!("12345:{}", "a".repeat(65)), false),
            ("abcde:abcdefghijklmnopqrstuvwxyz0123", false),
            ("", false),
        ] {
            assert_eq!(check_bot_token(t).is_ok(), ok, "{t}");
        }
        let e = check_bot_token("12345:not-a-real-secret").unwrap_err();
        assert_eq!(e.field, "bot_token");
        assert!(!e.to_string().contains("not-a-real-secret"));
    }

    #[test]
    fn chat_id_pattern() {
        for (c, ok) in [
            ("-1001234567890", true),
            ("42", true),
            ("-", false),
            ("@channel", false),
            ("1".repeat(21).as_str(), false),
            ("12a", false),
            ("", false),
        ] {
            assert_eq!(check_chat_id(c).is_ok(), ok, "{c}");
        }
    }

    #[test]
    fn webhook_url_pattern() {
        for (u, ok) in [
            (URL, true),
            (
                "https://discordapp.com/api/webhooks/12345/abcdefghijklmnopqrst",
                true,
            ),
            (
                "http://discord.com/api/webhooks/12345/abcdefghijklmnopqrst",
                false,
            ),
            (
                "https://discord.com.evil.test/api/webhooks/12345/abcdefghijklmnopqrst",
                false,
            ),
            (
                "https://evil.test/api/webhooks/12345/abcdefghijklmnopqrst",
                false,
            ),
            (
                "https://discord.com/api/webhooks/1234/abcdefghijklmnopqrst",
                false,
            ),
            ("https://discord.com/api/webhooks/12345/short", false),
            (
                "https://discord.com/api/webhooks/12345/abcdefghijklmnopqrst?x=1",
                false,
            ),
            (
                "https://discord.com/api/webhooks/12345/abcdefghijklmnopqrst/extra",
                false,
            ),
            (
                "https://user@discord.com/api/webhooks/12345/abcdefghijklmnopqrst",
                false,
            ),
        ] {
            assert_eq!(check_webhook_url(u).is_ok(), ok, "{u}");
        }
        let e = check_webhook_url("https://evil.test/secret-path").unwrap_err();
        assert!(!e.to_string().contains("secret-path"));
    }

    #[test]
    fn mention_pattern() {
        for (m, ok) in [
            ("123456789012345", true),
            ("1234567890123456789012", true),
            ("12345678901234", false),
            ("12345678901234567890123", false),
            ("<@123456789012345>", false),
        ] {
            assert_eq!(check_mention(m).is_ok(), ok, "{m}");
        }
    }

    #[test]
    fn rules_are_checked_per_kind() {
        assert!(check_rules(&settings().rules).is_ok());
        let cases: Vec<(Vec<UiRule>, &str)> = vec![
            (
                vec![rule(UiRuleKind::HlpFlip), rule(UiRuleKind::HlpFlip)],
                "rules[1].kind",
            ),
            (
                vec![UiRule {
                    min_usd: Some(1.0),
                    ..rule(UiRuleKind::HlpFlip)
                }],
                "rules[0].min_usd",
            ),
            (
                vec![UiRule {
                    coins: vec!["BTC".to_owned()],
                    ..rule(UiRuleKind::HlpFlip)
                }],
                "rules[0].coins",
            ),
            (
                vec![UiRule {
                    min_usd: Some(-1.0),
                    ..rule(UiRuleKind::Liquidation)
                }],
                "rules[0].min_usd",
            ),
            (
                vec![UiRule {
                    max_distance_pct: Some(5.0),
                    ..rule(UiRuleKind::Liquidation)
                }],
                "rules[0].max_distance_pct",
            ),
            (
                vec![UiRule {
                    max_distance_pct: Some(0.0),
                    ..rule(UiRuleKind::NearLiquidation)
                }],
                "rules[0].max_distance_pct",
            ),
            (
                vec![UiRule {
                    coins: vec!["BTC".to_owned(), "B TC".to_owned()],
                    ..rule(UiRuleKind::Funding)
                }],
                "rules[0].coins[1]",
            ),
            (
                vec![UiRule {
                    cooldown_secs: MAX_COOLDOWN_SECS + 1,
                    ..rule(UiRuleKind::Funding)
                }],
                "rules[0].cooldown_secs",
            ),
            (
                vec![UiRule {
                    channels: vec![UiChannel::Discord, UiChannel::Discord],
                    ..rule(UiRuleKind::Funding)
                }],
                "rules[0].channels",
            ),
        ];
        for (rules, field) in cases {
            assert_eq!(check_rules(&rules).unwrap_err().field, field);
        }
        let seven: Vec<UiRule> = (0..7).map(|_| rule(UiRuleKind::HlpFlip)).collect();
        assert_eq!(check_rules(&seven).unwrap_err().field, "rules");
    }

    #[test]
    fn store_round_trip_and_errors_hold_no_secret() {
        let s = settings();
        let bytes = s.to_json();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"version\": 1"), "{text}");
        assert_eq!(UiSettings::from_json(&bytes).unwrap(), s);
        assert_eq!(
            UiSettings::from_json(b"{\"version\":1}").unwrap(),
            UiSettings::default()
        );
        let e = UiSettings::from_json(b"{\"version\":2}").unwrap_err();
        assert_eq!(e, StoreError::Version(2));
        let bad = text.replace("-1001234567890", "@chan");
        let e = UiSettings::from_json(bad.as_bytes()).unwrap_err();
        assert_eq!(
            e.to_string(),
            "telegram.chat_id: must be a numeric Telegram chat id"
        );
        let bad = text.replace("discord.com", "evil.test");
        let e = UiSettings::from_json(bad.as_bytes())
            .unwrap_err()
            .to_string();
        assert!(
            e.starts_with("discord.webhook_url") && !e.contains("evil"),
            "{e}"
        );
        let bad = text.replace("\"version\": 1", "\"version\": \"1\", \"t\": \"x\"");
        let e = UiSettings::from_json(bad.as_bytes()).unwrap_err();
        assert!(matches!(e, StoreError::Syntax { .. }), "{e}");
        let e = UiSettings::from_json(br#"{"version":1,"telegram":{"bot_token":7,"chat_id":"1"}}"#)
            .unwrap_err()
            .to_string();
        assert!(e.starts_with("not valid notify settings JSON"), "{e}");
        let dbg = format!("{s:?}");
        assert!(!dbg.contains(TOKEN) && !dbg.contains("abcdefghij"), "{dbg}");
    }

    #[test]
    fn price_alerts_round_trip_with_triggered_fields() {
        use crate::price::{Direction, PriceAlertState, tests::alert};
        let mut s = settings();
        let armed = PriceAlert {
            note: Some("breakout".to_owned()),
            channels: vec![UiChannel::Discord],
            ..alert("0123456789abcdef", "BTC", 45_000.0, Direction::Above)
        };
        let fired = PriceAlert {
            state: PriceAlertState::Triggered,
            triggered_ms: Some(1_700_000_000_123),
            triggered_px: Some(42_999.5),
            channels: vec![],
            ..alert("fedcba9876543210", "xyz:TSLA", 43_000.0, Direction::Below)
        };
        s.price_alerts = vec![armed, fired];
        let bytes = s.to_json();
        assert_eq!(UiSettings::from_json(&bytes).unwrap(), s);
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["price_alerts"][1]["state"], "triggered");
        assert_eq!(v["price_alerts"][1]["triggered_ms"], 1_700_000_000_123_i64);
        assert_eq!(v["price_alerts"][1]["triggered_px"], 42_999.5);
        assert_eq!(
            v["price_alerts"][0]["triggered_px"],
            serde_json::Value::Null
        );
        assert_eq!(v["price_alerts"][0]["direction"], "above");
        assert_eq!(v["version"], 1);

        let none = settings().to_json();
        assert!(
            !String::from_utf8(none).unwrap().contains("price_alerts"),
            "files without price alerts keep their shape"
        );
        let bad = String::from_utf8(bytes)
            .unwrap()
            .replace("fedcba9876543210", "FEDCBA9876543210");
        let e = UiSettings::from_json(bad.as_bytes()).unwrap_err();
        assert_eq!(
            e.to_string(),
            "price_alerts[1].id: must be 16 lowercase hex characters"
        );
    }

    #[test]
    fn two_hundred_full_price_alerts_fit_the_store_limit() {
        use crate::price::{Direction, MAX_PRICE_ALERTS, PriceAlertState, tests::alert};
        let mut s = settings();
        s.price_alerts = (0..MAX_PRICE_ALERTS)
            .map(|i| PriceAlert {
                note: Some("\u{1F680}".repeat(80)),
                state: PriceAlertState::Triggered,
                triggered_ms: Some(1_700_000_000_123),
                triggered_px: Some(123_456.789_012),
                created_ms: 1_700_000_000_000,
                armed_ms: 1_700_000_000_000,
                ..alert(
                    &format!("{i:016x}"),
                    "abcdefghijklmnopqrst:ABCDEFGHIJKLMNOPQRST",
                    123_456.789_012,
                    Direction::Above,
                )
            })
            .collect();
        let bytes = s.to_json();
        assert!((bytes.len() as u64) < MAX_STORE_BYTES, "{}", bytes.len());
        assert_eq!(UiSettings::from_json(&bytes).unwrap(), s);
    }

    #[test]
    fn view_shows_hints_only() {
        let v = serde_json::to_value(settings().view()).unwrap();
        let text = v.to_string();
        assert!(
            !text.contains(TOKEN) && !text.contains("webhooks"),
            "{text}"
        );
        assert_eq!(v["telegram"]["token_hint"], "sawQ");
        assert_eq!(v["telegram"]["bot_username"], "hldl_bot");
        assert_eq!(v["telegram"]["chat_id"], "-1001234567890");
        assert_eq!(v["discord"]["url_hint"], "6789");
        assert_eq!(v["discord"]["configured"], true);
        assert_eq!(v["rules"][0]["kind"], "liquidation");
        assert_eq!(v["rules"][0]["max_distance_pct"], serde_json::Value::Null);
        assert_eq!(v["rules"][2]["coins"], serde_json::json!([]));
        let empty = serde_json::to_value(UiSettings::default().view()).unwrap();
        assert_eq!(
            empty["telegram"],
            serde_json::json!({"configured": false, "bot_username": null, "chat_id": null, "token_hint": null})
        );
    }

    #[test]
    fn merge_adds_ui_channels_and_rules_after_the_toml_ones() {
        let base = crate::config::tests::parse(
            "[[rule]]\nname = \"toml-liq\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\n",
        )
        .unwrap();
        let mut ui = settings();
        ui.rules.push(UiRule {
            channels: vec![],
            ..rule(UiRuleKind::HlpFlip)
        });
        let cfg = merge(&base, &ui, &Endpoints::default());
        let names: Vec<&str> = cfg.channels().iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["tg", "discord", "hook", "ui-telegram", "ui-discord"]
        );
        let rules: Vec<&str> = cfg.rules().iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            rules,
            [
                "toml-liq",
                "ui-liquidation",
                "ui-near_liquidation",
                "ui-funding"
            ],
            "a rule without a configured channel is left out"
        );
        let liq = &cfg.rules()[1];
        assert_eq!(liq.channel_idx, [3, 4]);
        assert_eq!(liq.filters.min_usd, Some(1e6));
        assert_eq!(liq.filters.coins.as_deref(), Some(&["BTC".to_owned()][..]));
        assert_eq!(cfg.rules()[2].channel_idx, [4]);
        assert_eq!(cfg.rules()[2].filters.max_distance_pct, Some(2.5));
        assert_eq!(
            cfg.rules()[3].filters.min_abs_hourly,
            Some(UI_FUNDING_MIN_ABS_HOURLY)
        );
        assert!(
            cfg.rules()[3].filters.coins.is_none(),
            "empty means every coin"
        );
        assert!(matches!(
            &cfg.channels()[4].target,
            Target::Discord { mention: Some(m), url } if m == "123456789012345678" && url.expose() == URL
        ));

        ui.telegram = None;
        let cfg = merge(&base, &ui, &Endpoints::with_base("http://127.0.0.1:1"));
        assert_eq!(cfg.rules()[1].channels, ["ui-discord"]);
        assert_eq!(cfg.rules()[1].channel_idx, [3]);
        assert!(matches!(
            &cfg.channels()[3].target,
            Target::Discord { url, .. } if url.expose() == "http://127.0.0.1:1/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_-0123456789"
        ));
    }

    #[test]
    fn toml_may_not_use_the_ui_prefix() {
        let e = crate::config::tests::parse(
            "[[rule]]\nname = \"ui-liquidation\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\n",
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("prefix is reserved"), "{e}");
    }

    fn tg_ok(result: &str) -> (u16, Vec<(&'static str, String)>, String) {
        (200, vec![], format!(r#"{{"ok":true,"result":{result}}}"#))
    }

    #[tokio::test]
    async fn discover_lists_chats_newest_first_without_confirming_updates() {
        let updates = r#"[
            {"update_id":1,"message":{"message_id":1,"date":0,"chat":{"id":42,"type":"private","first_name":"Ada","last_name":"L\u202eovelace"},"text":"hi"}},
            {"update_id":2,"my_chat_member":{"chat":{"id":-1001,"type":"supergroup","title":"Desk"},"date":0}},
            {"update_id":3,"channel_post":{"message_id":2,"date":0,"chat":{"id":-1002,"type":"channel","username":"news_chan"}}},
            {"update_id":4,"message":{"message_id":3,"date":0,"chat":{"id":42,"type":"private","first_name":"Ada"},"text":"again"}}
        ]"#;
        let (base, seen) = stub(vec![
            tg_ok(r#"{"id":1,"is_bot":true,"first_name":"B","username":"hldl_bot"}"#),
            tg_ok(updates),
        ]);
        let d = discover(&Secret::new(TOKEN), &Endpoints::with_base(&base))
            .await
            .unwrap();
        assert_eq!(d.bot_username, "hldl_bot");
        let ids: Vec<&str> = d.chats.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["42", "-1002", "-1001"]);
        assert_eq!(d.chats[0].title, "Ada");
        assert_eq!(d.chats[1].title, "@news_chan");
        assert_eq!(d.chats[1].kind, "channel");
        assert_eq!(d.chats[2].title, "Desk");
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].path, format!("/bot{TOKEN}/getMe"));
        assert_eq!(
            seen[1].path,
            format!("/bot{TOKEN}/getUpdates?limit=100&timeout=0"),
            "no offset and no allowed_updates"
        );
    }

    #[tokio::test]
    async fn discover_maps_telegram_errors() {
        let (base, _) = stub(vec![(
            401,
            vec![],
            r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#.to_owned(),
        )]);
        let e = discover(&Secret::new(TOKEN), &Endpoints::with_base(&base))
            .await
            .unwrap_err();
        assert_eq!(e, DiscoverError::Rejected);

        let (base, _) = stub(vec![
            tg_ok(r#"{"id":1,"is_bot":true,"first_name":"B","username":"hldl_bot"}"#),
            (
                409,
                vec![],
                r#"{"ok":false,"error_code":409,"description":"Conflict: can't use getUpdates method while webhook is active; use deleteWebhook to delete the webhook first"}"#.to_owned(),
            ),
        ]);
        let e = discover(&Secret::new(TOKEN), &Endpoints::with_base(&base))
            .await
            .unwrap_err();
        assert_eq!(e, DiscoverError::WebhookActive);

        let e = discover(
            &Secret::new(TOKEN),
            &Endpoints::with_base("http://127.0.0.1:9"),
        )
        .await
        .unwrap_err();
        let text = e.to_string();
        assert!(matches!(e, DiscoverError::Upstream(_)), "{e:?}");
        assert!(
            !text.contains(TOKEN) && !text.contains("127.0.0.1"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn test_message_reports_success_and_failure() {
        let (base, seen) = stub(vec![
            (200, vec![], r#"{"ok":true,"result":{}}"#.to_owned()),
            (
                404,
                vec![],
                r#"{"message":"Unknown Webhook","code":10015}"#.to_owned(),
            ),
        ]);
        let ep = Endpoints::with_base(&base);
        let ui = settings();
        assert_eq!(send_test(&ui, UiChannel::Telegram, &ep).await, Ok(Ok(())));
        assert_eq!(
            send_test(&ui, UiChannel::Discord, &ep).await,
            Ok(Err("HTTP 404: Unknown Webhook".to_owned()))
        );
        let seen = seen.lock().unwrap().clone();
        let body: serde_json::Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(body["chat_id"], "-1001234567890");
        assert!(
            body["text"]
                .as_str()
                .unwrap()
                .contains("HL-DL-API test message")
        );
        assert!(
            seen[1]
                .path
                .starts_with("/api/webhooks/123456789012345678/")
        );
        let none = UiSettings::default();
        assert_eq!(
            send_test(&none, UiChannel::Discord, &ep).await,
            Err(NotConfigured(UiChannel::Discord))
        );
    }
}
