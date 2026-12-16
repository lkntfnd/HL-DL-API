use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

use clap::Parser;

use crate::checks::validate_wallet;

/// A string that must never reach a log line or a Debug dump.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl FromStr for Secret {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self::new(s))
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "hldl-monitor",
    version,
    about = "Endpoint health monitor for HL-DL-API"
)]
pub struct Cli {
    /// Base URL of the hldl-server to check (http or https).
    #[arg(
        long,
        env = "HLDL_MONITOR_BASE_URL",
        default_value = "http://127.0.0.1:8080",
        value_parser = parse_base_url
    )]
    pub base_url: String,

    /// API key sent as X-API-Key.
    #[arg(long, env = "HLDL_MONITOR_API_KEY", hide_env_values = true)]
    pub api_key: Option<Secret>,

    /// Seconds between passes.
    #[arg(
        long,
        env = "HLDL_MONITOR_INTERVAL_SECS",
        default_value_t = 300,
        value_parser = clap::value_parser!(u64).range(10..)
    )]
    pub interval_secs: u64,

    /// Per-request timeout in seconds.
    #[arg(long, env = "HLDL_MONITOR_TIMEOUT_SECS", default_value_t = 15, value_parser = clap::value_parser!(u64).range(1..))]
    pub timeout_secs: u64,

    /// Maximum number of checks in flight.
    #[arg(long, env = "HLDL_MONITOR_CONCURRENCY", default_value_t = 8, value_parser = parse_concurrency)]
    pub concurrency: usize,

    /// Telegram bot token (environment only, so it never appears in argv).
    #[arg(
        env = "TELEGRAM_BOT_TOKEN",
        long = "telegram-bot-token-env",
        hide = true,
        hide_env_values = true
    )]
    pub telegram_bot_token: Option<Secret>,

    /// Telegram chat id.
    #[arg(env = "TELEGRAM_CHAT_ID", long = "telegram-chat-id-env", hide = true)]
    pub telegram_chat_id: Option<String>,

    /// Run one pass and exit 0 if every check passed, 1 otherwise.
    #[arg(long)]
    pub once: bool,

    /// Wallet address (0x...) that enables the per-wallet endpoint checks.
    #[arg(long, env = "HLDL_MONITOR_TEST_WALLET", value_parser = parse_wallet)]
    pub test_wallet: Option<String>,
}

pub fn parse_base_url(raw: &str) -> Result<String, String> {
    let url = reqwest::Url::parse(raw.trim()).map_err(|e| format!("invalid URL: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!(
            "unsupported scheme '{}', use http or https",
            url.scheme()
        ));
    }
    if url.host_str().is_none() {
        return Err("URL has no host".to_owned());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn parse_concurrency(raw: &str) -> Result<usize, String> {
    match raw.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        _ => Err("must be an integer of at least 1".to_owned()),
    }
}

fn parse_wallet(raw: &str) -> Result<String, String> {
    validate_wallet(raw.trim()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_url_accepts_http_and_https() {
        assert_eq!(
            parse_base_url("http://127.0.0.1:8080").unwrap(),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            parse_base_url("https://api.example.com/").unwrap(),
            "https://api.example.com"
        );
    }

    #[test]
    fn base_url_rejects_other_schemes_and_garbage() {
        assert!(parse_base_url("ftp://example.com").is_err());
        assert!(parse_base_url("file:///etc/passwd").is_err());
        assert!(parse_base_url("not a url").is_err());
        assert!(parse_base_url("").is_err());
    }

    #[test]
    fn secret_debug_is_redacted() {
        let secret = Secret::new("super-secret-value");
        assert!(!format!("{secret:?}").contains("super-secret-value"));
        assert_eq!(secret.expose(), "super-secret-value");
    }

    #[test]
    fn cli_debug_does_not_leak_secrets() {
        let cli = Cli::try_parse_from([
            "hldl-monitor",
            "--api-key",
            "key-12345",
            "--test-wallet",
            "0x0000000000000000000000000000000000000001",
        ])
        .unwrap();
        let dump = format!("{cli:?}");
        assert!(!dump.contains("key-12345"));
        assert!(cli.api_key.is_some());
    }

    #[test]
    fn interval_below_minimum_is_rejected() {
        assert!(Cli::try_parse_from(["hldl-monitor", "--interval-secs", "9"]).is_err());
        assert!(Cli::try_parse_from(["hldl-monitor", "--interval-secs", "10"]).is_ok());
    }
}
