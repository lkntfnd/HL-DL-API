//! Typed request parameters. Each struct has a `Default` that sends nothing
//! (the server's defaults apply), builder-style setters, and a validation
//! that mirrors the server's rules so a bad value fails before any request.

use std::{fmt, str::FromStr};

use hldl_core::{Address, ChangeKind, Exchange, Side, Window};

use crate::error::{Error, Result};

/// Query pairs of one request, in a fixed order.
pub(crate) type Query = Vec<(&'static str, String)>;

const MAX_SYMBOLS: usize = 20;
const MAX_CANDLE_MS: i64 = 30 * 24 * 3_600_000;
const MAX_TIME_MS: i64 = i64::MAX / 4;

/// Candle intervals accepted by Hyperliquid.
pub const CANDLE_INTERVALS: &[&str] = &[
    "1m", "3m", "5m", "15m", "30m", "1h", "2h", "4h", "8h", "12h", "1d", "3d", "1w", "1M",
];
/// Bar intervals built by the server from its trade tape.
pub const BAR_INTERVALS: &[&str] = &["1m", "5m", "15m", "1h", "4h", "1d"];

fn push<T: fmt::Display>(q: &mut Query, key: &'static str, v: Option<T>) {
    if let Some(v) = v {
        q.push((key, v.to_string()));
    }
}

/// True for `BTC`, `kPEPE` and HIP-3 `xyz:TSLA`: 1-20 letters or digits,
/// optionally `:` and another 1-20.
#[must_use]
pub fn is_valid_coin(s: &str) -> bool {
    fn part(p: &str) -> bool {
        (1..=20).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric())
    }
    match s.split_once(':') {
        Some((dex, ticker)) => part(dex) && part(ticker),
        None => part(s),
    }
}

pub(crate) fn check_coin(s: &str) -> Result<()> {
    if is_valid_coin(s) {
        Ok(())
    } else {
        Err(Error::invalid(format!(
            "coin {s:?} must be 1-20 letters or digits, optionally dex:TICKER"
        )))
    }
}

pub(crate) fn check_dex(s: &str) -> Result<()> {
    if (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(())
    } else {
        Err(Error::invalid(format!(
            "dex {s:?} must be 1-20 letters or digits"
        )))
    }
}

pub(crate) fn check_address(s: &str) -> Result<Address> {
    s.parse::<Address>().map_err(|_| {
        Error::invalid(format!(
            "address {s:?} must be 0x followed by 40 hex characters"
        ))
    })
}

pub(crate) fn check_window(w: Window, allowed: &[Window], set: &str) -> Result<()> {
    if allowed.contains(&w) {
        Ok(())
    } else {
        let list: Vec<&str> = allowed.iter().map(|w| w.label()).collect();
        Err(Error::invalid(format!(
            "window {} is not offered by {set} (allowed: {})",
            w.label(),
            list.join(" ")
        )))
    }
}

fn finite(name: &str, v: f64) -> Result<f64> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(Error::invalid(format!("{name} must be a finite number")))
    }
}

fn float_in(name: &str, v: f64, lo: f64, hi: f64) -> Result<f64> {
    let v = finite(name, v)?;
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(Error::invalid(format!(
            "{name} must be between {lo} and {hi}"
        )))
    }
}

pub(crate) fn hours_in(name: &str, v: u32, hi: u32) -> Result<u32> {
    if (1..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(Error::invalid(format!("{name} must be between 1 and {hi}")))
    }
}

fn time_in(name: &str, v: i64) -> Result<i64> {
    if (0..=MAX_TIME_MS).contains(&v) {
        Ok(v)
    } else {
        Err(Error::invalid(format!(
            "{name} must be a non-negative epoch time in milliseconds"
        )))
    }
}

fn one_of(name: &str, v: &str, allowed: &[&str]) -> Result<()> {
    if allowed.contains(&v) {
        Ok(())
    } else {
        Err(Error::invalid(format!(
            "{name} {v:?} must be one of: {}",
            allowed.join(" ")
        )))
    }
}

fn time_range(start: Option<i64>, end: Option<i64>) -> Result<()> {
    if let Some(s) = start {
        time_in("start_time", s)?;
    }
    if let Some(e) = end {
        time_in("end_time", e)?;
    }
    if let (Some(s), Some(e)) = (start, end)
        && s >= e
    {
        return Err(Error::invalid("start_time must be below end_time"));
    }
    Ok(())
}

macro_rules! name_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $var:ident => $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($(#[$vm])* $var),+ }

        impl $name {
            /// Every value.
            pub const ALL: &'static [$name] = &[$($name::$var),+];

            /// The name used on the wire.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $($name::$var => $text),+ }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = Error;
            fn from_str(s: &str) -> Result<Self> {
                Self::ALL
                    .iter()
                    .copied()
                    .find(|v| v.as_str() == s)
                    .ok_or_else(|| {
                        let names: Vec<&str> = Self::ALL.iter().map(|v| v.as_str()).collect();
                        Error::invalid(format!(
                            "{s:?} is not one of: {}",
                            names.join(" ")
                        ))
                    })
            }
        }
    };
}

name_enum! {
    /// Which coins an endpoint covers.
    Market {
        /// Every coin.
        All => "all",
        /// Main-dex coins.
        Crypto => "crypto",
        /// HIP-3 coins (`dex:TICKER`).
        Hip3 => "hip3",
    }
}

name_enum! {
    /// Why a wallet is tracked.
    Tag {
        /// Seen in whale-sized trades.
        Whale => "whale",
        /// On the operator's watchlist.
        Watchlist => "watchlist",
        /// Top of the leaderboard.
        Smart => "smart",
        /// Bottom of the leaderboard.
        Dumb => "dumb",
        /// HLP vault.
        Hlp => "hlp",
        /// Known liquidator.
        Liquidator => "liquidator",
    }
}

name_enum! {
    /// Order of `/api/funding.json`.
    FundingSort {
        /// Highest rate first.
        Rate => "rate",
        /// Largest absolute rate first.
        Abs => "abs",
    }
}

name_enum! {
    /// The quantity `/api/movers.json` ranks by.
    MoverBy {
        /// Price change in percent.
        Change => "change",
        /// Traded USD.
        Volume => "volume",
        /// Open-interest change in percent.
        OiChange => "oi_change",
        /// Current hourly funding rate.
        Funding => "funding",
    }
}

name_enum! {
    /// Windows of the smart-money signal endpoints.
    SignalWindow {
        /// Ten minutes.
        M10 => "10m",
        /// One hour.
        H1 => "1h",
        /// One day.
        H24 => "24h",
    }
}

name_enum! {
    /// Topics of the live stream.
    Topic {
        /// Liquidations on every venue (`liquidation`).
        Liquidations => "liquidations",
        /// Whale trades (`whale_trade`).
        Whales => "whales",
        /// Polymarket whale fills (`poly_whale`).
        Poly => "poly",
        /// Large trades (`large_trade`).
        LargeTrades => "large_trades",
        /// Position changes of tracked wallets (`position_change`).
        Positions => "positions",
        /// HLP net-delta flips (`hlp_flip`).
        Hlp => "hlp",
        /// Mid prices (`mids`).
        Mids => "mids",
    }
}

/// Wire name of an exchange.
#[must_use]
pub const fn exchange_name(e: Exchange) -> &'static str {
    match e {
        Exchange::Hyperliquid => "hyperliquid",
        Exchange::Binance => "binance",
        Exchange::Bybit => "bybit",
        Exchange::Okx => "okx",
    }
}

/// Wire name of a side.
#[must_use]
pub const fn side_name(s: Side) -> &'static str {
    match s {
        Side::Long => "long",
        Side::Short => "short",
    }
}

/// Wire name of a position change kind.
#[must_use]
pub const fn kind_name(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Opened => "opened",
        ChangeKind::Increased => "increased",
        ChangeKind::Reduced => "reduced",
        ChangeKind::Closed => "closed",
        ChangeKind::Flipped => "flipped",
    }
}

/// Which liquidations a list covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LiquidationScope {
    /// Hyperliquid only (`/api/liquidations`).
    Hyperliquid,
    /// Every venue (`/api/all_liquidations`).
    All,
    /// One other venue.
    Exchange(Exchange),
}

impl LiquidationScope {
    pub(crate) const fn segment(self) -> &'static str {
        match self {
            Self::Hyperliquid | Self::Exchange(Exchange::Hyperliquid) => "liquidations",
            Self::All => "all_liquidations",
            Self::Exchange(Exchange::Binance) => "binance_liquidations",
            Self::Exchange(Exchange::Bybit) => "bybit_liquidations",
            Self::Exchange(Exchange::Okx) => "okx_liquidations",
        }
    }
}

macro_rules! setter {
    ($(#[$m:meta])* $name:ident, $ty:ty) => {
        $(#[$m])*
        #[must_use]
        pub fn $name(mut self, v: $ty) -> Self {
            self.$name = Some(v);
            self
        }
    };
}

/// Query of the liquidation lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LiquidationQuery {
    /// Only this coin.
    pub coin: Option<String>,
    /// Smallest event in USD.
    pub min_usd: Option<f64>,
    /// Most events in `data` (server maximum 5000).
    pub limit: Option<u32>,
}

impl LiquidationQuery {
    /// Only this coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coin = Some(coin.into());
        self
    }
    setter!(
        /// Smallest event in USD.
        min_usd,
        f64
    );
    setter!(
        /// Most events in `data`.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(c) = &self.coin {
            check_coin(c)?;
            q.push(("coin", c.clone()));
        }
        push(
            &mut q,
            "min_usd",
            self.min_usd.map(|v| finite("min_usd", v)).transpose()?,
        );
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of the trade lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TradeQuery {
    /// Only this coin.
    pub coin: Option<String>,
    /// Most trades (server maximum 5000).
    pub limit: Option<u32>,
}

impl TradeQuery {
    /// Only this coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coin = Some(coin.into());
        self
    }
    setter!(
        /// Most trades.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(c) = &self.coin {
            check_coin(c)?;
            q.push(("coin", c.clone()));
        }
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/buyers.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BuyersQuery {
    /// Smallest trade in USD (server default 5000).
    pub min_usd: Option<f64>,
    /// Up to 20 coins.
    pub coins: Vec<String>,
    /// Most trades in `data` (server maximum 5000).
    pub limit: Option<u32>,
}

impl BuyersQuery {
    setter!(
        /// Smallest trade in USD.
        min_usd,
        f64
    );
    setter!(
        /// Most trades in `data`.
        limit,
        u32
    );
    /// Adds a coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coins.push(coin.into());
        self
    }

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(
            &mut q,
            "min_usd",
            self.min_usd.map(|v| finite("min_usd", v)).transpose()?,
        );
        if !self.coins.is_empty() {
            q.push(("coins", coin_list(&self.coins)?));
        }
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

pub(crate) fn coin_list(coins: &[String]) -> Result<String> {
    if coins.len() > MAX_SYMBOLS {
        return Err(Error::invalid(format!(
            "at most {MAX_SYMBOLS} coins per request"
        )));
    }
    for c in coins {
        check_coin(c)?;
    }
    Ok(coins.join(","))
}

/// Query of `/api/positions.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PositionsQuery {
    /// Only this coin.
    pub coin: Option<String>,
    /// Positions per side (server maximum 500).
    pub limit: Option<u32>,
    /// Main-dex or HIP-3 coins only.
    pub market: Option<Market>,
}

impl PositionsQuery {
    /// Only this coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coin = Some(coin.into());
        self
    }
    setter!(
        /// Positions per side.
        limit,
        u32
    );
    setter!(
        /// Main-dex or HIP-3 coins only.
        market,
        Market
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(c) = &self.coin {
            check_coin(c)?;
            q.push(("coin", c.clone()));
        }
        push(&mut q, "limit", self.limit);
        push(&mut q, "market", self.market);
        Ok(q)
    }
}

/// Query of `/api/positions/near_liquidation.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NearLiquidationQuery {
    /// Largest distance to liquidation in percent, 0..=100 (server default 5).
    pub max_distance_pct: Option<f64>,
    /// Most positions (server maximum 1000).
    pub limit: Option<u32>,
}

impl NearLiquidationQuery {
    setter!(
        /// Largest distance to liquidation in percent.
        max_distance_pct,
        f64
    );
    setter!(
        /// Most positions.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(
            &mut q,
            "max_distance_pct",
            self.max_distance_pct
                .map(|v| float_in("max_distance_pct", v, 0.0, 100.0))
                .transpose()?,
        );
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/positions/changes.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangesQuery {
    /// Only this coin.
    pub coin: Option<String>,
    /// Only this kind of change.
    pub kind: Option<ChangeKind>,
    /// Only wallets carrying this tag.
    pub tag: Option<Tag>,
    /// Smallest `delta_usd`.
    pub min_usd: Option<f64>,
    /// Look-back, 1..=24 (server default 24).
    pub hours: Option<u32>,
    /// Most changes (server maximum 5000).
    pub limit: Option<u32>,
}

impl ChangesQuery {
    /// Only this coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coin = Some(coin.into());
        self
    }
    setter!(
        /// Only this kind of change.
        kind,
        ChangeKind
    );
    setter!(
        /// Only wallets carrying this tag.
        tag,
        Tag
    );
    setter!(
        /// Smallest `delta_usd`.
        min_usd,
        f64
    );
    setter!(
        /// Look-back in hours, 1..=24.
        hours,
        u32
    );
    setter!(
        /// Most changes.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(c) = &self.coin {
            check_coin(c)?;
            q.push(("coin", c.clone()));
        }
        push(&mut q, "kind", self.kind.map(kind_name));
        push(&mut q, "tag", self.tag);
        push(
            &mut q,
            "min_usd",
            self.min_usd.map(|v| finite("min_usd", v)).transpose()?,
        );
        push(
            &mut q,
            "hours",
            self.hours.map(|h| hours_in("hours", h, 24)).transpose()?,
        );
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/position_snapshots`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SnapshotsQuery {
    /// Only this coin.
    pub symbol: Option<String>,
    /// Look-back, 1..=24 (server default 24).
    pub hours: Option<u32>,
    /// Only this side.
    pub side: Option<Side>,
    /// Smallest distance to liquidation in percent.
    pub min_distance_pct: Option<f64>,
    /// Largest distance to liquidation in percent.
    pub max_distance_pct: Option<f64>,
    /// Most snapshots (server maximum 5000).
    pub limit: Option<u32>,
}

impl SnapshotsQuery {
    /// Only this coin.
    #[must_use]
    pub fn symbol(mut self, coin: impl Into<String>) -> Self {
        self.symbol = Some(coin.into());
        self
    }
    setter!(
        /// Look-back in hours, 1..=24.
        hours,
        u32
    );
    setter!(
        /// Only this side.
        side,
        Side
    );
    setter!(
        /// Smallest distance to liquidation in percent.
        min_distance_pct,
        f64
    );
    setter!(
        /// Largest distance to liquidation in percent.
        max_distance_pct,
        f64
    );
    setter!(
        /// Most snapshots.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(c) = &self.symbol {
            check_coin(c)?;
            q.push(("symbol", c.clone()));
        }
        push(
            &mut q,
            "hours",
            self.hours.map(|h| hours_in("hours", h, 24)).transpose()?,
        );
        push(&mut q, "side", self.side.map(side_name));
        let min = self
            .min_distance_pct
            .map(|v| float_in("min_distance_pct", v, 0.0, 100.0))
            .transpose()?;
        let max = self
            .max_distance_pct
            .map(|v| float_in("max_distance_pct", v, 0.0, 100.0))
            .transpose()?;
        if let (Some(lo), Some(hi)) = (min, max)
            && hi < lo
        {
            return Err(Error::invalid(
                "max_distance_pct must not be below min_distance_pct",
            ));
        }
        push(&mut q, "min_distance_pct", min);
        push(&mut q, "max_distance_pct", max);
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/liquidation_levels/{coin}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelsQuery {
    /// Band width in percent of the mark, 0.05..=5 (server default 0.5).
    pub band_pct: Option<f64>,
    /// Range around the mark in percent, 1..=50 (server default 20).
    pub range_pct: Option<f64>,
}

impl LevelsQuery {
    setter!(
        /// Band width in percent of the mark.
        band_pct,
        f64
    );
    setter!(
        /// Range around the mark in percent.
        range_pct,
        f64
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(
            &mut q,
            "band_pct",
            self.band_pct
                .map(|v| float_in("band_pct", v, 0.05, 5.0))
                .transpose()?,
        );
        push(
            &mut q,
            "range_pct",
            self.range_pct
                .map(|v| float_in("range_pct", v, 1.0, 50.0))
                .transpose()?,
        );
        Ok(q)
    }
}

/// Query of `/api/candles/{coin}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CandleQuery {
    /// One of [`CANDLE_INTERVALS`] (server default `1h`).
    pub interval: Option<String>,
    /// Start in epoch milliseconds (server default: 24 hours before the end).
    pub start_time: Option<i64>,
    /// End in epoch milliseconds (server default: now).
    pub end_time: Option<i64>,
}

impl CandleQuery {
    /// Candle interval.
    #[must_use]
    pub fn interval(mut self, v: impl Into<String>) -> Self {
        self.interval = Some(v.into());
        self
    }
    setter!(
        /// Start in epoch milliseconds.
        start_time,
        i64
    );
    setter!(
        /// End in epoch milliseconds.
        end_time,
        i64
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(i) = &self.interval {
            one_of("interval", i, CANDLE_INTERVALS)?;
            q.push(("interval", i.clone()));
        }
        time_range(self.start_time, self.end_time)?;
        push(&mut q, "start_time", self.start_time);
        push(&mut q, "end_time", self.end_time);
        Ok(q)
    }
}

/// Query of `/api/bars` and `/api/bars/{coin}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BarQuery {
    /// One of [`BAR_INTERVALS`] (server default `1m`).
    pub interval: Option<String>,
    /// Start in epoch milliseconds.
    pub start_time: Option<i64>,
    /// End in epoch milliseconds.
    pub end_time: Option<i64>,
    /// Most bars per symbol, newest kept (server maximum 2880).
    pub limit: Option<u32>,
}

impl BarQuery {
    /// Bar interval.
    #[must_use]
    pub fn interval(mut self, v: impl Into<String>) -> Self {
        self.interval = Some(v.into());
        self
    }
    setter!(
        /// Start in epoch milliseconds.
        start_time,
        i64
    );
    setter!(
        /// End in epoch milliseconds.
        end_time,
        i64
    );
    setter!(
        /// Most bars per symbol.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(i) = &self.interval {
            one_of("interval", i, BAR_INTERVALS)?;
            q.push(("interval", i.clone()));
        }
        time_range(self.start_time, self.end_time)?;
        push(&mut q, "start_time", self.start_time);
        push(&mut q, "end_time", self.end_time);
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/open_interest/changes.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OiChangesQuery {
    /// Imbalance-set window (server default `1h`).
    pub window: Option<Window>,
    /// Most rows (server maximum 1000).
    pub limit: Option<u32>,
}

impl OiChangesQuery {
    setter!(
        /// Window: `5m 15m 1h 4h 24h`.
        window,
        Window
    );
    setter!(
        /// Most rows.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        if let Some(w) = self.window {
            check_window(w, Window::IMBALANCE, "open-interest changes")?;
            q.push(("window", w.label().to_owned()));
        }
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/funding/history/{coin}`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FundingHistoryQuery {
    /// Start in epoch milliseconds (server default: 7 days before the end).
    pub start_time: Option<i64>,
    /// End in epoch milliseconds (server default: now).
    pub end_time: Option<i64>,
}

impl FundingHistoryQuery {
    setter!(
        /// Start in epoch milliseconds.
        start_time,
        i64
    );
    setter!(
        /// End in epoch milliseconds.
        end_time,
        i64
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        time_range(self.start_time, self.end_time)?;
        if let (Some(s), Some(e)) = (self.start_time, self.end_time)
            && e - s > MAX_CANDLE_MS
        {
            return Err(Error::invalid("the range may cover at most 30 days"));
        }
        push(&mut q, "start_time", self.start_time);
        push(&mut q, "end_time", self.end_time);
        Ok(q)
    }
}

/// Query of `/api/movers.json`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoversQuery {
    /// Ranked quantity (server default `change`).
    pub by: Option<MoverBy>,
    /// Imbalance-set window (server default `1h`).
    pub window: Option<Window>,
    /// Rows per side (server maximum 100).
    pub limit: Option<u32>,
}

impl MoversQuery {
    setter!(
        /// Ranked quantity.
        by,
        MoverBy
    );
    setter!(
        /// Window: `5m 15m 1h 4h 24h`.
        window,
        Window
    );
    setter!(
        /// Rows per side.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(&mut q, "by", self.by);
        if let Some(w) = self.window {
            check_window(w, Window::IMBALANCE, "movers")?;
            q.push(("window", w.label().to_owned()));
        }
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Query of `/api/user/{address}/fills`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FillsQuery {
    /// Most fills (server default 100, maximum 2000).
    pub limit: Option<u32>,
    /// Window length in minutes, 1..=4320.
    pub minutes: Option<u32>,
    /// Window start in epoch milliseconds.
    pub since_ms: Option<i64>,
}

fn minutes_in(v: u32) -> Result<u32> {
    if (1..=4_320).contains(&v) {
        Ok(v)
    } else {
        Err(Error::invalid("minutes must be between 1 and 4320"))
    }
}

impl FillsQuery {
    setter!(
        /// Most fills.
        limit,
        u32
    );
    setter!(
        /// Window length in minutes.
        minutes,
        u32
    );
    setter!(
        /// Window start in epoch milliseconds.
        since_ms,
        i64
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(&mut q, "limit", self.limit);
        push(&mut q, "minutes", self.minutes.map(minutes_in).transpose()?);
        push(
            &mut q,
            "since_ms",
            self.since_ms.map(|v| time_in("since_ms", v)).transpose()?,
        );
        Ok(q)
    }
}

/// Query of `/api/user/{address}/flow`. A window is required.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowQuery {
    /// Window length in minutes, 1..=4320.
    pub minutes: Option<u32>,
    /// Window start in epoch milliseconds.
    pub since_ms: Option<i64>,
    /// Only this coin.
    pub coin: Option<String>,
}

impl FlowQuery {
    /// A window of the last `minutes` minutes.
    #[must_use]
    pub fn minutes_window(minutes: u32) -> Self {
        Self {
            minutes: Some(minutes),
            ..Self::default()
        }
    }
    setter!(
        /// Window length in minutes.
        minutes,
        u32
    );
    setter!(
        /// Window start in epoch milliseconds.
        since_ms,
        i64
    );
    /// Only this coin.
    #[must_use]
    pub fn coin(mut self, coin: impl Into<String>) -> Self {
        self.coin = Some(coin.into());
        self
    }

    pub(crate) fn query(&self) -> Result<Query> {
        if self.minutes.is_none() && self.since_ms.is_none() {
            return Err(Error::invalid("flow needs `minutes` or `since_ms`"));
        }
        let mut q = Query::new();
        push(&mut q, "minutes", self.minutes.map(minutes_in).transpose()?);
        push(
            &mut q,
            "since_ms",
            self.since_ms.map(|v| time_in("since_ms", v)).transpose()?,
        );
        if let Some(c) = &self.coin {
            check_coin(c)?;
            q.push(("coin", c.clone()));
        }
        Ok(q)
    }
}

/// Query of `/api/poly/whales`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolyQuery {
    /// Smallest fill in USD (server default 1000).
    pub min_usd: Option<f64>,
    /// Most fills (server maximum 1000).
    pub limit: Option<u32>,
}

impl PolyQuery {
    setter!(
        /// Smallest fill in USD.
        min_usd,
        f64
    );
    setter!(
        /// Most fills.
        limit,
        u32
    );

    pub(crate) fn query(&self) -> Result<Query> {
        let mut q = Query::new();
        push(
            &mut q,
            "min_usd",
            self.min_usd.map(|v| finite("min_usd", v)).transpose()?,
        );
        push(&mut q, "limit", self.limit);
        Ok(q)
    }
}

/// Comma-separated topic list for `/api/stream`.
pub(crate) fn topics_param(topics: &[Topic]) -> String {
    let mut names: Vec<&str> = Vec::with_capacity(topics.len());
    for t in topics {
        if !names.contains(&t.as_str()) {
            names.push(t.as_str());
        }
    }
    names.join(",")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn pairs(q: &Query) -> Vec<(&str, &str)> {
        q.iter().map(|(k, v)| (*k, v.as_str())).collect()
    }

    #[test]
    fn coin_syntax() {
        for ok in ["BTC", "kPEPE", "xyz:TSLA", "A1", "abcdefghijklmnopqrst"] {
            assert!(is_valid_coin(ok), "{ok}");
        }
        for bad in [
            "",
            ":",
            "BTC:",
            ":BTC",
            "a:b:c",
            "BTC/USD",
            "a b",
            "../x",
            "abcdefghijklmnopqrstu",
            "BTC\n",
        ] {
            assert!(!is_valid_coin(bad), "{bad:?}");
        }
    }

    #[test]
    fn dex_rules() {
        assert!(check_dex("xyz").is_ok());
        assert!(check_dex("").is_err());
        assert!(check_dex("x:y").is_err());
        assert!(check_dex(&"a".repeat(21)).is_err());
    }

    #[test]
    fn address_rules() {
        assert!(check_address(&format!("0x{}", "ab".repeat(20))).is_ok());
        assert!(check_address(&format!("0X{}", "AB".repeat(20))).is_ok());
        assert!(check_address("0x1234").is_err());
        assert!(check_address(&"ab".repeat(20)).is_err());
        assert!(check_address(&format!("0x{}", "zz".repeat(20))).is_err());
    }

    #[test]
    fn default_queries_send_nothing() {
        assert!(LiquidationQuery::default().query().unwrap().is_empty());
        assert!(TradeQuery::default().query().unwrap().is_empty());
        assert!(PositionsQuery::default().query().unwrap().is_empty());
        assert!(ChangesQuery::default().query().unwrap().is_empty());
        assert!(SnapshotsQuery::default().query().unwrap().is_empty());
        assert!(BarQuery::default().query().unwrap().is_empty());
    }

    #[test]
    fn liquidation_query_values() {
        let q = LiquidationQuery::default()
            .coin("BTC")
            .min_usd(1500.5)
            .limit(10)
            .query()
            .unwrap();
        assert_eq!(
            pairs(&q),
            [("coin", "BTC"), ("min_usd", "1500.5"), ("limit", "10")]
        );
        assert!(LiquidationQuery::default().coin("BT C").query().is_err());
        assert!(
            LiquidationQuery::default()
                .min_usd(f64::NAN)
                .query()
                .is_err()
        );
        assert!(
            LiquidationQuery::default()
                .min_usd(f64::INFINITY)
                .query()
                .is_err()
        );
    }

    #[test]
    fn small_floats_never_use_exponents() {
        let q = NearLiquidationQuery::default()
            .max_distance_pct(1e-7)
            .query()
            .unwrap();
        assert_eq!(pairs(&q), [("max_distance_pct", "0.0000001")]);
    }

    #[test]
    fn windows_are_checked_against_the_endpoint_set() {
        assert!(OiChangesQuery::default().window(Window::H1).query().is_ok());
        let e = OiChangesQuery::default()
            .window(Window::M10)
            .query()
            .unwrap_err();
        assert!(e.to_string().contains("10m"), "{e}");
        assert!(MoversQuery::default().window(Window::D7).query().is_err());
        assert!(check_window(Window::H2, Window::TOTALS, "totals").is_ok());
        assert!(check_window(Window::H2, Window::IMBALANCE, "flow").is_err());
    }

    #[test]
    fn ranges_are_checked() {
        assert!(ChangesQuery::default().hours(0).query().is_err());
        assert!(ChangesQuery::default().hours(25).query().is_err());
        assert!(ChangesQuery::default().hours(24).query().is_ok());
        assert!(
            NearLiquidationQuery::default()
                .max_distance_pct(101.0)
                .query()
                .is_err()
        );
        assert!(
            NearLiquidationQuery::default()
                .max_distance_pct(-1.0)
                .query()
                .is_err()
        );
        assert!(LevelsQuery::default().band_pct(0.01).query().is_err());
        assert!(LevelsQuery::default().range_pct(51.0).query().is_err());
        assert!(
            LevelsQuery::default()
                .band_pct(0.5)
                .range_pct(20.0)
                .query()
                .is_ok()
        );
        assert!(FillsQuery::default().minutes(4_321).query().is_err());
        assert!(FillsQuery::default().minutes(0).query().is_err());
        assert!(FillsQuery::default().since_ms(-1).query().is_err());
    }

    #[test]
    fn snapshot_distance_order() {
        let ok = SnapshotsQuery::default()
            .min_distance_pct(1.0)
            .max_distance_pct(5.0)
            .side(Side::Long)
            .query()
            .unwrap();
        assert_eq!(
            pairs(&ok),
            [
                ("side", "long"),
                ("min_distance_pct", "1"),
                ("max_distance_pct", "5")
            ]
        );
        assert!(
            SnapshotsQuery::default()
                .min_distance_pct(5.0)
                .max_distance_pct(1.0)
                .query()
                .is_err()
        );
    }

    #[test]
    fn candle_and_bar_intervals() {
        assert!(CandleQuery::default().interval("1M").query().is_ok());
        assert!(CandleQuery::default().interval("1m ").query().is_err());
        assert!(CandleQuery::default().interval("7m").query().is_err());
        assert!(BarQuery::default().interval("4h").query().is_ok());
        assert!(BarQuery::default().interval("3m").query().is_err());
        assert!(
            CandleQuery::default()
                .start_time(10)
                .end_time(10)
                .query()
                .is_err()
        );
        assert!(
            CandleQuery::default()
                .start_time(10)
                .end_time(11)
                .query()
                .is_ok()
        );
        assert!(CandleQuery::default().start_time(-5).query().is_err());
    }

    #[test]
    fn funding_range_limit() {
        let day = 24 * 3_600_000;
        assert!(
            FundingHistoryQuery::default()
                .start_time(0)
                .end_time(30 * day)
                .query()
                .is_ok()
        );
        assert!(
            FundingHistoryQuery::default()
                .start_time(0)
                .end_time(31 * day)
                .query()
                .is_err()
        );
    }

    #[test]
    fn flow_needs_a_window() {
        assert!(FlowQuery::default().query().is_err());
        let q = FlowQuery::minutes_window(60).coin("ETH").query().unwrap();
        assert_eq!(pairs(&q), [("minutes", "60"), ("coin", "ETH")]);
        assert!(FlowQuery::default().since_ms(1).query().is_ok());
    }

    #[test]
    fn coin_lists() {
        let many: Vec<String> = (0..21).map(|i| format!("C{i}")).collect();
        assert!(coin_list(&many).is_err());
        assert_eq!(coin_list(&many[..2]).unwrap(), "C0,C1");
        assert!(coin_list(&["BTC".into(), "bad coin".into()]).is_err());
        let q = BuyersQuery::default()
            .coin("BTC")
            .coin("ETH")
            .query()
            .unwrap();
        assert_eq!(pairs(&q), [("coins", "BTC,ETH")]);
    }

    #[test]
    fn names_round_trip() {
        for m in Market::ALL {
            assert_eq!(m.as_str().parse::<Market>().unwrap(), *m);
        }
        assert!("everything".parse::<Market>().is_err());
        assert_eq!("oi_change".parse::<MoverBy>().unwrap(), MoverBy::OiChange);
        assert_eq!(Topic::LargeTrades.to_string(), "large_trades");
        assert_eq!("24h".parse::<SignalWindow>().unwrap(), SignalWindow::H24);
        assert_eq!(Tag::ALL.len(), 6);
    }

    #[test]
    fn topics_are_deduplicated_in_order() {
        assert_eq!(
            topics_param(&[Topic::Mids, Topic::Whales, Topic::Mids]),
            "mids,whales"
        );
        assert_eq!(topics_param(&[]), "");
    }

    #[test]
    fn scopes_map_to_paths() {
        assert_eq!(LiquidationScope::Hyperliquid.segment(), "liquidations");
        assert_eq!(LiquidationScope::All.segment(), "all_liquidations");
        assert_eq!(
            LiquidationScope::Exchange(Exchange::Okx).segment(),
            "okx_liquidations"
        );
        assert_eq!(
            LiquidationScope::Exchange(Exchange::Hyperliquid).segment(),
            "liquidations"
        );
    }

    #[test]
    fn change_kinds_and_sides() {
        assert_eq!(kind_name(ChangeKind::Flipped), "flipped");
        assert_eq!(side_name(Side::Short), "short");
        assert_eq!(exchange_name(Exchange::Bybit), "bybit");
        let q = ChangesQuery::default()
            .kind(ChangeKind::Opened)
            .tag(Tag::Smart)
            .query()
            .unwrap();
        assert_eq!(pairs(&q), [("kind", "opened"), ("tag", "smart")]);
    }
}
