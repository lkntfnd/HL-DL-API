//! Command-line definition.

use std::{fmt, str::FromStr, time::Duration};

use clap::{Parser, Subcommand};
use hldl_client::{
    ChangeKind, Exchange, FundingSort, Market, MoverBy, SignalWindow, Tag, Topic, Window,
};

/// A secret read from a flag or the environment. `Debug` shows only the
/// length, so a debug print of the arguments cannot leak it.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    /// The value, or `None` when it is empty after trimming (an empty
    /// `HLDL_KEY=` in a `.env` file means no key).
    #[must_use]
    pub fn value(&self) -> Option<&str> {
        let v = self.0.trim();
        (!v.is_empty()).then_some(v)
    }
}

impl FromStr for Secret {
    type Err = std::convert::Infallible;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(s.to_owned()))
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted, {} bytes>", self.0.len())
    }
}

/// Which liquidations `liq` lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Venue {
    All,
    One(Exchange),
}

fn parse_venue(s: &str) -> Result<Venue, String> {
    Ok(match s {
        "all" => Venue::All,
        "hyperliquid" | "hl" => Venue::One(Exchange::Hyperliquid),
        "binance" => Venue::One(Exchange::Binance),
        "bybit" => Venue::One(Exchange::Bybit),
        "okx" => Venue::One(Exchange::Okx),
        other => {
            return Err(format!(
                "{other:?} is not one of: all hyperliquid binance bybit okx"
            ));
        }
    })
}

fn parse_window(s: &str) -> Result<Window, String> {
    s.parse::<Window>()
        .map_err(|_| format!("{s:?} is not a window (5m 10m 15m 1h 2h 3h 4h 12h 24h 2d 7d)"))
}

fn parse_kind(s: &str) -> Result<ChangeKind, String> {
    Ok(match s {
        "opened" => ChangeKind::Opened,
        "increased" => ChangeKind::Increased,
        "reduced" => ChangeKind::Reduced,
        "closed" => ChangeKind::Closed,
        "flipped" => ChangeKind::Flipped,
        other => {
            return Err(format!(
                "{other:?} is not one of: opened increased reduced closed flipped"
            ));
        }
    })
}

fn parse_with<T: FromStr<Err = hldl_client::Error>>(s: &str) -> Result<T, String> {
    s.parse::<T>().map_err(|e| match e {
        hldl_client::Error::InvalidInput(m) => m,
        other => other.to_string(),
    })
}

fn parse_market(s: &str) -> Result<Market, String> {
    parse_with(s)
}
fn parse_tag(s: &str) -> Result<Tag, String> {
    parse_with(s)
}
fn parse_mover(s: &str) -> Result<MoverBy, String> {
    parse_with(s)
}
fn parse_sort(s: &str) -> Result<FundingSort, String> {
    parse_with(s)
}
fn parse_signal(s: &str) -> Result<SignalWindow, String> {
    parse_with(s)
}
fn parse_topic(s: &str) -> Result<Topic, String> {
    // `whales` is the documented name; accept the singular as well.
    match s {
        "large" => Ok(Topic::LargeTrades),
        "whale" => Ok(Topic::Whales),
        "liquidation" => Ok(Topic::Liquidations),
        "position" => Ok(Topic::Positions),
        other => parse_with(other),
    }
}

fn parse_secs(s: &str) -> Result<Duration, String> {
    let n: f64 = s
        .parse()
        .map_err(|_| format!("{s:?} is not a number of seconds"))?;
    if n.is_finite() && n > 0.0 && n <= 3_600.0 {
        Ok(Duration::from_secs_f64(n))
    } else {
        Err("seconds must be between 0 and 3600".to_owned())
    }
}

/// Command-line client for HL-DL-API.
#[derive(Debug, Parser)]
#[command(name = "hldl", version, about, long_about = None)]
pub struct Cli {
    /// Base URL of the server.
    #[arg(
        long,
        global = true,
        env = "HLDL_URL",
        default_value = "http://127.0.0.1:8080"
    )]
    pub url: String,

    /// API key (sent as X-API-Key, never printed).
    #[arg(long, global = true, env = "HLDL_KEY", hide_env_values = true)]
    pub key: Option<Secret>,

    /// Print the raw JSON of the response (one object per line for `watch`).
    #[arg(long, global = true)]
    pub json: bool,

    /// Seconds to wait for one response.
    #[arg(long, global = true, default_value = "30", value_parser = parse_secs)]
    pub timeout: Duration,

    /// Allow sending the key over plain http to a host other than loopback
    /// (for a server on a trusted LAN; the key travels in clear text).
    #[arg(long, global = true, env = "HLDL_ALLOW_INSECURE_HTTP")]
    pub allow_insecure_http: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Server liveness and feed health (no key needed).
    Health,
    /// Server version, upstream budget and feed errors.
    Status,
    /// Liquidations in a window.
    Liq {
        /// Window: 10m 1h 4h 12h 24h 2d 7d.
        #[arg(long, default_value = "1h", value_parser = parse_window)]
        window: Window,
        /// Venue: all, hyperliquid, binance, bybit or okx.
        #[arg(long, default_value = "all", value_parser = parse_venue)]
        exchange: Venue,
        /// Only this coin.
        #[arg(long)]
        coin: Option<String>,
        /// Smallest liquidation in USD.
        #[arg(long)]
        min_usd: Option<f64>,
        /// Most rows.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Rolling liquidation totals over all venues.
    LiqTotals {
        /// Also list every venue per window.
        #[arg(long)]
        by_exchange: bool,
    },
    /// Whale trades, the whale registry or the largest buyers.
    Whales {
        /// Only this coin.
        #[arg(long)]
        coin: Option<String>,
        /// Most rows.
        #[arg(long, default_value_t = 20)]
        limit: u32,
        /// List the whale wallet registry instead.
        #[arg(long, conflicts_with = "buyers")]
        wallets: bool,
        /// List the largest taker buyers instead.
        #[arg(long)]
        buyers: bool,
    },
    /// Positions of tracked wallets.
    Positions {
        /// Only this coin.
        #[arg(long)]
        coin: Option<String>,
        /// crypto (main dex), hip3 or all.
        #[arg(long, value_parser = parse_market)]
        market: Option<Market>,
        /// Show positions within PCT percent of liquidation, closest first.
        #[arg(long, value_name = "PCT")]
        near_liq: Option<f64>,
        /// Most rows (per side without --near-liq).
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Opened, increased, reduced, closed and flipped positions.
    Changes {
        /// Only this coin.
        #[arg(long)]
        coin: Option<String>,
        /// opened, increased, reduced, closed or flipped.
        #[arg(long, value_parser = parse_kind)]
        kind: Option<ChangeKind>,
        /// Only wallets with this tag: whale watchlist smart dumb hlp liquidator.
        #[arg(long, value_parser = parse_tag)]
        tag: Option<Tag>,
        /// Smallest change in USD.
        #[arg(long)]
        min_usd: Option<f64>,
        /// Look-back in hours (1-24).
        #[arg(long)]
        hours: Option<u32>,
        /// Most rows.
        #[arg(long, default_value_t = 30)]
        limit: u32,
    },
    /// Liquidation price bands of tracked positions in one coin.
    Levels {
        /// Coin, e.g. BTC.
        coin: String,
        /// Band width in percent of the mark (0.05-5).
        #[arg(long)]
        band_pct: Option<f64>,
        /// Range around the mark in percent (1-50).
        #[arg(long)]
        range_pct: Option<f64>,
    },
    /// Smart-money leaderboard, or its signals with --signals.
    Smart {
        /// Show positioning changes over 10m, 1h or 24h.
        #[arg(long, value_parser = parse_signal)]
        signals: Option<SignalWindow>,
        /// Most rows.
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// HLP vault exposure; --sentiment or --flips for the other views.
    Hlp {
        /// Net delta against its recent samples.
        #[arg(long, conflicts_with = "flips")]
        sentiment: bool,
        /// Times the net delta changed sign.
        #[arg(long)]
        flips: bool,
        /// Look-back in hours for --sentiment (1-168).
        #[arg(long)]
        hours: Option<u32>,
        /// Most rows for --flips.
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Order flow per window, or one window in detail.
    Flow {
        /// Window: 5m 15m 1h 4h 24h.
        #[arg(long, value_parser = parse_window)]
        window: Option<Window>,
        /// Show the cumulative volume delta of this coin.
        #[arg(long, value_name = "COIN")]
        cvd: Option<String>,
        /// Most coins.
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    /// Funding rates and per-venue predictions.
    Funding {
        /// One coin with every venue.
        #[arg(long)]
        coin: Option<String>,
        /// rate (highest first) or abs.
        #[arg(long, value_parser = parse_sort)]
        sort: Option<FundingSort>,
        /// Most rows.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Open-interest changes, or one coin's history with --coin.
    Oi {
        /// Window: 5m 15m 1h 4h 24h.
        #[arg(long, value_parser = parse_window)]
        window: Option<Window>,
        /// One coin's open-interest history.
        #[arg(long)]
        coin: Option<String>,
        /// Look-back in hours for --coin (1-48).
        #[arg(long)]
        hours: Option<u32>,
        /// Most rows.
        #[arg(long, default_value_t = 20)]
        limit: u32,
    },
    /// Top movers.
    Movers {
        /// change, volume, oi_change or funding.
        #[arg(long, value_parser = parse_mover)]
        by: Option<MoverBy>,
        /// Window: 5m 15m 1h 4h 24h.
        #[arg(long, value_parser = parse_window)]
        window: Option<Window>,
        /// Rows per side.
        #[arg(long, default_value_t = 10)]
        limit: u32,
    },
    /// Price and market data of one coin.
    Price {
        /// Coin, e.g. BTC or xyz:TSLA.
        coin: String,
    },
    /// Positions of one wallet; --fills and --flow-minutes add its trading.
    Wallet {
        /// Wallet address (0x and 40 hex characters).
        address: String,
        /// Also list the last N fills.
        #[arg(long, value_name = "N")]
        fills: Option<u32>,
        /// Also show net buying and selling over the last N minutes.
        #[arg(long, value_name = "N")]
        flow_minutes: Option<u32>,
    },
    /// Large Polymarket fills, or the leaderboard with --traders.
    Poly {
        /// Smallest fill in USD.
        #[arg(long)]
        min_usd: Option<f64>,
        /// Most rows.
        #[arg(long, default_value_t = 20)]
        limit: u32,
        /// List the most profitable traders instead.
        #[arg(long)]
        traders: bool,
    },
    /// Live events, one line each, until Ctrl-C.
    Watch {
        /// Comma-separated: liquidations whales poly large_trades positions hlp mids.
        #[arg(long, value_delimiter = ',', value_parser = parse_topic, default_value = "liquidations,whales,poly")]
        topics: Vec<Topic>,
    },
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        let mut v = vec!["hldl"];
        v.extend_from_slice(args);
        Cli::try_parse_from(v)
    }

    #[test]
    fn defaults() {
        let cli = parse(&["health"]).unwrap();
        assert!(matches!(cli.command, Command::Health));
        assert!(!cli.json);
        assert_eq!(cli.timeout, Duration::from_secs(30));
    }

    #[test]
    fn liq_options() {
        let cli = parse(&[
            "liq",
            "--window",
            "4h",
            "--exchange",
            "binance",
            "--coin",
            "BTC",
            "--min-usd",
            "50000",
            "--limit",
            "5",
        ])
        .unwrap();
        let Command::Liq {
            window,
            exchange,
            coin,
            min_usd,
            limit,
        } = cli.command
        else {
            panic!("not liq");
        };
        assert_eq!(window, Window::H4);
        assert_eq!(exchange, Venue::One(Exchange::Binance));
        assert_eq!(coin.as_deref(), Some("BTC"));
        assert_eq!(min_usd, Some(50_000.0));
        assert_eq!(limit, 5);
        let Command::Liq {
            window, exchange, ..
        } = parse(&["liq"]).unwrap().command
        else {
            panic!("not liq");
        };
        assert_eq!((window, exchange), (Window::H1, Venue::All));
    }

    #[test]
    fn bad_values_are_usage_errors() {
        let e = parse(&["liq", "--window", "9h"]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::ValueValidation);
        assert!(e.to_string().contains("not a window"));
        assert!(parse(&["liq", "--exchange", "kraken"]).is_err());
        assert!(parse(&["positions", "--market", "forex"]).is_err());
        assert!(parse(&["changes", "--kind", "exploded"]).is_err());
        assert!(parse(&["liq", "--limit", "abc"]).is_err());
        assert!(parse(&["bogus"]).is_err());
        assert!(parse(&[]).is_err());
        assert!(parse(&["--timeout", "0", "health"]).is_err());
    }

    #[test]
    fn global_flags_work_before_and_after() {
        for args in [
            ["--json", "--url", "http://h:1", "price", "BTC"],
            ["price", "BTC", "--json", "--url", "http://h:1"],
        ] {
            let cli = parse(&args).unwrap();
            assert!(cli.json);
            assert_eq!(cli.url, "http://h:1");
            assert!(matches!(cli.command, Command::Price { ref coin } if coin == "BTC"));
        }
    }

    #[test]
    fn key_flag_is_redacted_in_debug() {
        let cli = parse(&["--key", "hldl_very_secret", "health"]).unwrap();
        assert_eq!(cli.key.as_ref().unwrap().value(), Some("hldl_very_secret"));
        let shown = format!("{cli:?}");
        assert!(!shown.contains("very_secret"), "{shown}");
        assert!(Secret("  ".into()).value().is_none());
        assert_eq!(Secret(" k \n".into()).value(), Some("k"));
    }

    #[test]
    fn positions_and_changes() {
        let Command::Positions {
            coin,
            market,
            near_liq,
            limit,
        } = parse(&[
            "positions",
            "--coin",
            "ETH",
            "--market",
            "hip3",
            "--near-liq",
            "2.5",
        ])
        .unwrap()
        .command
        else {
            panic!("not positions");
        };
        assert_eq!(coin.as_deref(), Some("ETH"));
        assert_eq!(market, Some(Market::Hip3));
        assert_eq!(near_liq, Some(2.5));
        assert_eq!(limit, 10);
        let Command::Changes {
            kind, tag, hours, ..
        } = parse(&[
            "changes", "--kind", "closed", "--tag", "smart", "--hours", "6",
        ])
        .unwrap()
        .command
        else {
            panic!("not changes");
        };
        assert_eq!(kind, Some(ChangeKind::Closed));
        assert_eq!(tag, Some(Tag::Smart));
        assert_eq!(hours, Some(6));
    }

    #[test]
    fn hlp_flags_conflict() {
        assert!(parse(&["hlp", "--sentiment", "--flips"]).is_err());
        let Command::Hlp {
            sentiment, flips, ..
        } = parse(&["hlp", "--flips"]).unwrap().command
        else {
            panic!("not hlp");
        };
        assert!(flips && !sentiment);
    }

    #[test]
    fn smart_signals_window() {
        let Command::Smart { signals, .. } = parse(&["smart", "--signals", "10m"]).unwrap().command
        else {
            panic!("not smart");
        };
        assert_eq!(signals, Some(SignalWindow::M10));
        assert!(parse(&["smart", "--signals", "5m"]).is_err());
    }

    #[test]
    fn wallet_options() {
        let addr = format!("0x{}", "ab".repeat(20));
        let Command::Wallet {
            address,
            fills,
            flow_minutes,
        } = parse(&["wallet", &addr, "--fills", "5", "--flow-minutes", "90"])
            .unwrap()
            .command
        else {
            panic!("not wallet");
        };
        assert_eq!((address, fills, flow_minutes), (addr, Some(5), Some(90)));
        assert!(parse(&["wallet"]).is_err());
    }

    #[test]
    fn watch_topics() {
        let Command::Watch { topics } = parse(&["watch"]).unwrap().command else {
            panic!("not watch");
        };
        assert_eq!(topics, [Topic::Liquidations, Topic::Whales, Topic::Poly]);
        let Command::Watch { topics } = parse(&[
            "watch",
            "--topics",
            "liquidations,whales,positions,mids,large",
        ])
        .unwrap()
        .command
        else {
            panic!("not watch");
        };
        assert_eq!(
            topics,
            [
                Topic::Liquidations,
                Topic::Whales,
                Topic::Positions,
                Topic::Mids,
                Topic::LargeTrades
            ]
        );
        assert!(parse(&["watch", "--topics", "liquidations,nonsense"]).is_err());
    }

    #[test]
    fn whales_modes_conflict() {
        assert!(parse(&["whales", "--wallets", "--buyers"]).is_err());
        assert!(parse(&["whales", "--wallets"]).is_ok());
    }

    #[test]
    fn movers_and_funding() {
        let Command::Movers { by, window, limit } = parse(&[
            "movers",
            "--by",
            "oi_change",
            "--window",
            "4h",
            "--limit",
            "3",
        ])
        .unwrap()
        .command
        else {
            panic!("not movers");
        };
        assert_eq!(
            (by, window, limit),
            (Some(MoverBy::OiChange), Some(Window::H4), 3)
        );
        let Command::Funding { sort, .. } = parse(&["funding", "--sort", "abs"]).unwrap().command
        else {
            panic!("not funding");
        };
        assert_eq!(sort, Some(FundingSort::Abs));
    }

    #[test]
    fn version_and_help_exit_cleanly() {
        assert_eq!(
            parse(&["--version"]).unwrap_err().kind(),
            ErrorKind::DisplayVersion
        );
        assert_eq!(
            parse(&["--help"]).unwrap_err().kind(),
            ErrorKind::DisplayHelp
        );
        assert_eq!(
            parse(&["liq", "--help"]).unwrap_err().kind(),
            ErrorKind::DisplayHelp
        );
    }
}
