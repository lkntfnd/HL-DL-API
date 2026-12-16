//! Configuration checks and the split of the Hyperliquid weight budget.

use crate::SourcesConfig;

/// Share of `hl_weight_per_min` reserved for market-context polling
/// (`metaAndAssetCtxs` for every dex plus `perpDexs`), HLP strategy vaults
/// and predicted funding.
pub const MARKET_CTX_SHARE: f64 = 0.25;

/// Hyperliquid's REST limit per IP and minute.
pub const HL_WEIGHT_LIMIT_PER_MIN: u32 = 1200;

/// How `hl_weight_per_min` is divided between independent budgets.
///
/// - `whale_poll` = `whale_poll_share` x total: wallet snapshots and HL
///   liquidation detection (fills of the liquidator vault and of tracked
///   wallets).
/// - `market_ctx` = [`MARKET_CTX_SHARE`] x total, reduced if the whale share
///   leaves less: asset contexts of every dex, HLP strategy vaults and
///   predicted funding.
/// - `proxy` = the rest: the server's on-demand calls ([`crate::InfoClient::new`]).
///
/// With the defaults (800, 0.25) this is 200 / 200 / 400 weight per minute.
///
/// # `market_ctx` load at the defaults
///
/// Weights per the Hyperliquid rate-limit docs: `clearinghouseState` 2,
/// `metaAndAssetCtxs`, `perpDexs`, `predictedFundings`, `vaultDetails` 20.
/// Dex and vault counts measured live (11 dexes: main, 4 HIP-3 dexes with
/// listed coins, 6 without; 7 HLP child vaults). Per minute:
///
/// | poll | interval | calls/min | weight/min |
/// |---|---|---|---|
/// | main dex contexts | 15 s | 4 | 80 |
/// | `perpDexs` | 600 s | 0.1 | 2 |
/// | 4 active HIP-3 dexes | 120 s | 2 | 40 |
/// | 6 idle HIP-3 dexes | 600 s | 0.6 | 12 |
/// | 7 HLP child `clearinghouseState` | 30 s | 14 | 28 |
/// | HLP child list (`vaultDetails`) | 30 min | 0.03 | 0.67 |
/// | `predictedFundings` | 60 s | 1 | 20 |
/// | **total** | | | **182.67** |
///
/// That leaves 17.3 weight/min of the 200, about one more active HIP-3 dex.
/// Child vault names cost one `vaultDetails` per 120 s until all 7 are
/// known (+10/min for the first 14 minutes, 192.67). With the earlier
/// intervals (main 10 s, active HIP-3 60 s) market contexts alone needed 214
/// and the total 262.67, so those two intervals were lengthened; the shares
/// are unchanged. Beyond the budget every poller backs off for 2 s per
/// refused call, so more dexes slow the HIP-3 refresh instead of exceeding
/// the limit. The leaderboard is a separate host and not part of this budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BudgetSplit {
    pub whale_poll: u32,
    pub market_ctx: u32,
    pub proxy: u32,
}

impl BudgetSplit {
    #[must_use]
    pub fn from_config(cfg: &SourcesConfig) -> Self {
        let total = cfg.hl_weight_per_min;
        let share = if cfg.whale_poll_share.is_finite() {
            cfg.whale_poll_share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let t = f64::from(total);
        // Both products are within [0, total], so the casts cannot truncate.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whale_poll = ((t * share).floor() as u32).min(total);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let ctx_wanted = (t * MARKET_CTX_SHARE).floor() as u32;
        let market_ctx = ctx_wanted.min(total - whale_poll);
        Self {
            whale_poll,
            market_ctx,
            proxy: total - whale_poll - market_ctx,
        }
    }
}

/// A rejected configuration value. Messages never echo the value itself.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{0}: not a valid URL")]
    InvalidUrl(&'static str),
    #[error("{0}: only https/wss are allowed (http/ws only to localhost)")]
    InsecureUrl(&'static str),
    #[error("{0}: credentials in URLs are not allowed")]
    CredentialsInUrl(&'static str),
    #[error("hl_weight_per_min must be between 1 and {HL_WEIGHT_LIMIT_PER_MIN}")]
    WeightOutOfRange,
    #[error("whale_poll_share must be between 0 and 1")]
    WhaleShareOutOfRange,
    #[error("whale_poll_min_interval_ms must be at least 1000")]
    PollIntervalTooShort,
    #[error("poly_min_usd must be a finite number >= 0")]
    PolyMinUsd,
    #[error("smart_top_n must be at most {MAX_SMART_TOP_N}")]
    SmartTopN,
}

/// Largest `smart_top_n`: every ranked wallet (twice this many) is pinned
/// and polled from the whale budget.
pub const MAX_SMART_TOP_N: usize = 1_000;

impl SourcesConfig {
    /// Check every value. The server should call this at startup;
    /// [`crate::spawn_all`] refuses to start with an invalid configuration.
    pub fn validate(&self) -> Result<(), ConfigError> {
        validate_url(&self.hl_info_url, "hl_info_url", Kind::Http)?;
        validate_url(&self.hl_ws_url, "hl_ws_url", Kind::Ws)?;
        if self.hl_weight_per_min == 0 || self.hl_weight_per_min > HL_WEIGHT_LIMIT_PER_MIN {
            return Err(ConfigError::WeightOutOfRange);
        }
        if !(0.0..=1.0).contains(&self.whale_poll_share) {
            return Err(ConfigError::WhaleShareOutOfRange);
        }
        if self.whale_poll_min_interval_ms < 1000 {
            return Err(ConfigError::PollIntervalTooShort);
        }
        if !self.poly_min_usd.is_finite() || self.poly_min_usd < 0.0 {
            return Err(ConfigError::PolyMinUsd);
        }
        if self.smart_top_n > MAX_SMART_TOP_N {
            return Err(ConfigError::SmartTopN);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Http,
    Ws,
}

pub(crate) fn validate_http_url(url: &str) -> Result<reqwest::Url, ConfigError> {
    validate_url(url, "hl_info_url", Kind::Http)
}

pub(crate) fn validate_url(
    url: &str,
    field: &'static str,
    kind: Kind,
) -> Result<reqwest::Url, ConfigError> {
    let u = reqwest::Url::parse(url).map_err(|_| ConfigError::InvalidUrl(field))?;
    if !u.username().is_empty() || u.password().is_some() {
        return Err(ConfigError::CredentialsInUrl(field));
    }
    let local = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    let ok = match (kind, u.scheme()) {
        (Kind::Http, "https") | (Kind::Ws, "wss") => u.host_str().is_some_and(|h| !h.is_empty()),
        (Kind::Http, "http") | (Kind::Ws, "ws") => local,
        _ => false,
    };
    if ok {
        Ok(u)
    } else {
        Err(ConfigError::InsecureUrl(field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_split() {
        let s = BudgetSplit::from_config(&SourcesConfig::default());
        assert_eq!(
            s,
            BudgetSplit {
                whale_poll: 200,
                market_ctx: 200,
                proxy: 400
            }
        );
    }

    #[test]
    fn split_never_exceeds_total() {
        for (w, share) in [
            (800, 0.9),
            (800, 1.0),
            (1200, 0.0),
            (1, 0.5),
            (100, f64::NAN),
            (100, -2.0),
        ] {
            let cfg = SourcesConfig {
                hl_weight_per_min: w,
                whale_poll_share: share,
                ..SourcesConfig::default()
            };
            let s = BudgetSplit::from_config(&cfg);
            assert_eq!(s.whale_poll + s.market_ctx + s.proxy, w, "{w} {share}");
        }
        let cfg = SourcesConfig {
            whale_poll_share: 0.9,
            ..SourcesConfig::default()
        };
        let s = BudgetSplit::from_config(&cfg);
        assert_eq!(
            s,
            BudgetSplit {
                whale_poll: 720,
                market_ctx: 80,
                proxy: 0
            }
        );
    }

    #[test]
    fn url_rules() {
        let h = |u: &str| validate_url(u, "f", Kind::Http);
        let w = |u: &str| validate_url(u, "f", Kind::Ws);
        assert!(h("https://api.hyperliquid.xyz/info").is_ok());
        assert!(h("http://127.0.0.1:8080/info").is_ok());
        assert!(h("http://localhost/info").is_ok());
        assert!(h("http://[::1]:1/info").is_ok());
        assert_eq!(
            h("http://api.hyperliquid.xyz/info"),
            Err(ConfigError::InsecureUrl("f"))
        );
        assert_eq!(
            h("wss://api.hyperliquid.xyz/ws"),
            Err(ConfigError::InsecureUrl("f"))
        );
        assert_eq!(h("ftp://x/y"), Err(ConfigError::InsecureUrl("f")));
        assert_eq!(h("not a url"), Err(ConfigError::InvalidUrl("f")));
        assert_eq!(
            h("https://user:pw@example.com/"),
            Err(ConfigError::CredentialsInUrl("f"))
        );
        assert!(w("wss://api.hyperliquid.xyz/ws").is_ok());
        assert!(w("ws://127.0.0.1:9000/ws").is_ok());
        assert_eq!(w("ws://example.com/ws"), Err(ConfigError::InsecureUrl("f")));
        assert_eq!(
            w("https://example.com/ws"),
            Err(ConfigError::InsecureUrl("f"))
        );
    }

    #[test]
    fn config_validation() {
        assert!(SourcesConfig::default().validate().is_ok());
        let bad = |f: fn(&mut SourcesConfig)| {
            let mut c = SourcesConfig::default();
            f(&mut c);
            c.validate()
        };
        assert_eq!(
            bad(|c| c.hl_weight_per_min = 0),
            Err(ConfigError::WeightOutOfRange)
        );
        assert_eq!(
            bad(|c| c.hl_weight_per_min = 5000),
            Err(ConfigError::WeightOutOfRange)
        );
        assert_eq!(
            bad(|c| c.whale_poll_share = 1.5),
            Err(ConfigError::WhaleShareOutOfRange)
        );
        assert_eq!(
            bad(|c| c.whale_poll_share = f64::NAN),
            Err(ConfigError::WhaleShareOutOfRange)
        );
        assert_eq!(
            bad(|c| c.whale_poll_min_interval_ms = 10),
            Err(ConfigError::PollIntervalTooShort)
        );
        assert_eq!(
            bad(|c| c.poly_min_usd = f64::INFINITY),
            Err(ConfigError::PolyMinUsd)
        );
        assert_eq!(
            bad(|c| c.smart_top_n = MAX_SMART_TOP_N + 1),
            Err(ConfigError::SmartTopN)
        );
        assert_eq!(bad(|c| c.smart_top_n = 0), Ok(()));
        assert_eq!(
            bad(|c| c.hl_ws_url = "ws://api.hyperliquid.xyz/ws".into()),
            Err(ConfigError::InsecureUrl("hl_ws_url"))
        );
        let msg = bad(|c| c.hl_info_url = "https://u:secret@x.io".into())
            .expect_err("err")
            .to_string();
        assert!(!msg.contains("secret"));
    }
}
