//! Response types. They match the server's JSON exactly: a missing field is
//! a decode error, so server drift fails loudly. Domain objects that the
//! server serializes directly (trades, positions, bars, ...) are the
//! `hldl-core` types, re-exported here.
//!
//! Times are epoch milliseconds (UTC), USD amounts are floating point.

use std::collections::BTreeMap;

pub use hldl_core::{
    AccountSnapshot, Address, AssetCtx, Bar, ChangeKind, CoinFlow, CvdPoint, Exchange,
    FundingVenue, HlpDeltaPoint, HlpFlip, HlpNet, HlpStrategy, HlpSummary, LiqLevel, Liquidation,
    Millis, NearLiqSnapshot, OiChange, OiPoint, PolyTrade, PolyTrader, Position, PositionChange,
    Side, Tags, Trade, TradeSide, TraderStats, WhaleInfo,
};
use serde::{Deserialize, Serialize};

pub use crate::ordered::OrderedMap;

/// An object plus the label and tags of the wallet it names.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Labeled<T> {
    /// The object itself.
    #[serde(flatten)]
    pub item: T,
    /// The operator's name for the wallet, when one is configured.
    pub label: Option<String>,
    /// Why the wallet is tracked.
    pub tags: Tags,
}

// ---------------------------------------------------------------- health

/// Health of one upstream feed. `last_error` is only sent on `/api/status.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feed {
    /// Feed name, e.g. `hyperliquid_trades`.
    pub name: String,
    /// The connection is open.
    pub connected: bool,
    /// Time of the last message.
    pub last_message: Option<Millis>,
    /// Messages received.
    pub messages: u64,
    /// Reconnects since start.
    pub reconnects: u64,
    /// Errors since start.
    pub errors: u64,
    /// Sanitized text of the last error.
    #[serde(default)]
    pub last_error: Option<String>,
}

/// `GET /health`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Health {
    /// `ok` or `degraded`.
    pub status: String,
    /// Seconds since start.
    pub uptime_secs: i64,
    /// Registered feeds.
    pub feeds: Vec<Feed>,
}

/// `GET /api/status.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// `ok` or `degraded`.
    pub status: String,
    /// Server version.
    pub version: String,
    /// Seconds since start.
    pub uptime_secs: i64,
    /// Registered feeds, with `last_error`.
    pub feeds: Vec<Feed>,
    /// Proxy budget left now.
    pub hl_budget_remaining: u32,
    /// Proxy budget refill per minute.
    pub hl_budget_per_min: u32,
    /// Open SSE streams.
    pub open_streams: usize,
    /// Snapshot status when `HLDL_DATA_DIR` is set (`enabled`, `last_snapshot`, `failures`, ...).
    #[serde(default)]
    pub persistence: Option<serde_json::Value>,
}

/// `GET /api/poly/health`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyHealth {
    /// `ok`, `degraded` or `disabled`.
    pub status: String,
    /// Polymarket feeds.
    pub feeds: Vec<Feed>,
    /// Whale fills held.
    pub whale_trades: usize,
    /// Leaderboard entries held.
    pub leaders: usize,
}

// ---------------------------------------------------------- liquidations

/// A liquidation row; `label` and `tags` are present when `user` is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationRow {
    /// The event.
    #[serde(flatten)]
    pub liquidation: Liquidation,
    /// Label of `user`.
    #[serde(default)]
    pub label: Option<String>,
    /// Tags of `user`.
    #[serde(default)]
    pub tags: Tags,
}

/// `GET /api/{scope}_liquidations/{window}.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationList {
    /// Window label.
    pub window: String,
    /// `hyperliquid`, `all`, `binance`, `bybit` or `okx`.
    pub exchange: String,
    /// Matches in the window (before `limit`).
    pub count: u64,
    /// USD of all matches.
    pub total_usd: f64,
    /// USD of liquidated longs.
    pub long_usd: f64,
    /// USD of liquidated shorts.
    pub short_usd: f64,
    /// Liquidated longs.
    pub long_count: u64,
    /// Liquidated shorts.
    pub short_count: u64,
    /// `data` holds fewer events than `count`.
    pub truncated: bool,
    /// Newest first.
    pub data: Vec<LiquidationRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// Count and USD by side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SideTotals {
    /// Events.
    pub count: u64,
    /// USD.
    pub total_usd: f64,
    /// Liquidated longs.
    pub long_count: u64,
    /// USD of liquidated longs.
    pub long_usd: f64,
    /// Liquidated shorts.
    pub short_count: u64,
    /// USD of liquidated shorts.
    pub short_usd: f64,
}

/// Totals of one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinTotals {
    /// Coin.
    pub coin: String,
    /// Totals.
    #[serde(flatten)]
    pub totals: SideTotals,
}

/// One window of the stats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowStats {
    /// Totals over all venues of the scope.
    #[serde(flatten)]
    pub totals: SideTotals,
    /// Totals per venue.
    pub by_exchange: OrderedMap<SideTotals>,
    /// Top 20 coins by USD.
    pub top_coins: Vec<CoinTotals>,
}

/// `GET /api/liquidations/stats.json` and `/api/all_liquidations/stats.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationStats {
    /// `hyperliquid` or `all`.
    pub exchange: String,
    /// One entry per window of the liquidation set.
    pub windows: OrderedMap<WindowStats>,
    /// Server time of the view.
    pub updated: Millis,
}

/// One window of the rolling totals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TotalsWindow {
    /// Totals over all venues.
    #[serde(flatten)]
    pub totals: SideTotals,
    /// Totals per venue.
    pub by_exchange: OrderedMap<SideTotals>,
}

/// `GET /api/all_liquidations/totals.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationTotals {
    /// One entry per window of the totals set.
    pub windows: OrderedMap<TotalsWindow>,
    /// Server time of the view.
    pub updated: Millis,
}

// ----------------------------------------------------- trades and whales

/// A trade with the label and tags of each known counterparty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeRow {
    /// The trade.
    #[serde(flatten)]
    pub trade: Trade,
    /// Label of the buyer.
    #[serde(default)]
    pub buyer_label: Option<String>,
    /// Tags of the buyer, present when the buyer is known.
    #[serde(default)]
    pub buyer_tags: Option<Tags>,
    /// Label of the seller.
    #[serde(default)]
    pub seller_label: Option<String>,
    /// Tags of the seller, present when the seller is known.
    #[serde(default)]
    pub seller_tags: Option<Tags>,
}

/// `GET /api/trades.json`, `/api/large_trades.json`, `/api/whales.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeList {
    /// Trades returned.
    pub count: usize,
    /// Newest first.
    pub data: Vec<TradeRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// A wallet of the whale registry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhaleWallet {
    /// Registry data.
    #[serde(flatten)]
    pub info: WhaleInfo,
    /// Operator label.
    pub label: Option<String>,
}

/// `GET /api/whales/wallets.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhaleWallets {
    /// Wallets returned.
    pub count: usize,
    /// By `volume_usd`, descending.
    pub data: Vec<WhaleWallet>,
    /// Server time of the view.
    pub updated: Millis,
}

/// One buyer of `/api/buyers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buyer {
    /// Wallet.
    pub address: Address,
    /// Operator label.
    pub label: Option<String>,
    /// Tags.
    pub tags: Tags,
    /// USD bought.
    pub buy_usd: f64,
    /// Trades.
    pub trades: u64,
    /// Time of the newest trade.
    pub last_time: Millis,
}

/// `GET /api/buyers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buyers {
    /// The applied `min_usd`.
    pub min_usd: f64,
    /// The applied coin filter.
    pub coins: Option<Vec<String>>,
    /// Matching trades (before `limit`).
    pub count: usize,
    /// USD of all matching trades.
    pub total_usd: f64,
    /// `data` holds fewer trades than `count`.
    pub truncated: bool,
    /// Largest buyers first, at most 50.
    pub by_buyer: Vec<Buyer>,
    /// Newest first.
    pub data: Vec<TradeRow>,
    /// Server time of the view.
    pub updated: Millis,
}

// ------------------------------------------------------------ order flow

/// Flow of one window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowSummary {
    /// Window label.
    pub window: String,
    /// All coins together (`coin` is `ALL`).
    pub total: CoinFlow,
    /// By volume, largest first.
    pub coins: Vec<CoinFlow>,
}

/// `GET /api/orderflow.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderFlow {
    /// One summary per imbalance window.
    pub windows: OrderedMap<FlowSummary>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/cvd/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cvd {
    /// Coin.
    pub coin: String,
    /// Window label.
    pub window: String,
    /// Per minute, oldest first.
    pub points: Vec<CvdPoint>,
    /// Server time of the view.
    pub updated: Millis,
}

// ------------------------------------------------------------- positions

/// `GET /api/positions.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopPositions {
    /// The coin filter.
    pub coin: Option<String>,
    /// `all`, `crypto` or `hip3`.
    pub market: String,
    /// Largest notional first.
    pub longs: Vec<Labeled<Position>>,
    /// Largest notional first.
    pub shorts: Vec<Labeled<Position>>,
    /// Server time of the view.
    pub updated: Millis,
}

/// Longs and shorts of one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSides {
    /// Largest notional first.
    pub longs: Vec<Labeled<Position>>,
    /// Largest notional first.
    pub shorts: Vec<Labeled<Position>>,
}

/// `GET /api/positions/all.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllPositions {
    /// `all`, `crypto` or `hip3`.
    pub market: String,
    /// Per coin.
    pub coins: OrderedMap<PositionSides>,
    /// Server time of the view.
    pub updated: Millis,
}

/// A position close to its liquidation price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearPosition {
    /// The position with label and tags.
    #[serde(flatten)]
    pub position: Labeled<Position>,
    /// Distance from mark to liquidation in percent of the mark.
    pub distance_to_liq_pct: Option<f64>,
}

/// `GET /api/positions/near_liquidation.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearLiquidation {
    /// The applied maximum distance.
    pub max_distance_pct: f64,
    /// Positions returned.
    pub count: usize,
    /// Closest to liquidation first.
    pub data: Vec<NearPosition>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/positions/changes.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionChanges {
    /// Look-back in hours.
    pub hours: u32,
    /// Matches (before `limit`).
    pub count: usize,
    /// `data` holds fewer changes than `count`.
    pub truncated: bool,
    /// Newest first.
    pub data: Vec<Labeled<PositionChange>>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/position_snapshots`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSnapshots {
    /// The coin filter.
    pub symbol: Option<String>,
    /// Look-back in hours.
    pub hours: u32,
    /// Matches (before `limit`).
    pub count: usize,
    /// `data` holds fewer snapshots than `count`.
    pub truncated: bool,
    /// Newest first.
    pub data: Vec<Labeled<NearLiqSnapshot>>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/liquidation_levels/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationLevels {
    /// Coin.
    pub coin: String,
    /// Mark used for the bands.
    pub mark_px: f64,
    /// Applied band width.
    pub band_pct: f64,
    /// Applied range.
    pub range_pct: f64,
    /// Long USD over all bands.
    pub total_long_usd: f64,
    /// Short USD over all bands.
    pub total_short_usd: f64,
    /// Positions counted.
    pub positions: u64,
    /// Price ascending; empty bands are left out.
    pub levels: Vec<LiqLevel>,
    /// Server time of the view.
    pub updated: Millis,
}

// ------------------------------------------------------------------- HLP

/// `GET /api/hlp/positions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpPositions {
    /// `None` until a vault was read.
    pub summary: Option<HlpSummary>,
    /// Net exposure per coin, largest first.
    pub combined: Vec<HlpNet>,
    /// Present with `include_strategies=true`.
    #[serde(default)]
    pub strategies: Option<Vec<Labeled<HlpStrategy>>>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/hlp/deltas`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpDeltas {
    /// The look-back served.
    pub hours: u32,
    /// Samples returned.
    pub count: usize,
    /// Per minute, oldest first.
    pub points: Vec<HlpDeltaPoint>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/hlp/flips`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpFlips {
    /// Flips returned.
    pub count: usize,
    /// Newest first.
    pub data: Vec<HlpFlip>,
    /// Server time of the view.
    pub updated: Millis,
}

/// The current HLP net delta against its recent samples.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpSentiment {
    /// Current net delta in USD.
    pub net_delta_usd: f64,
    /// Mean of the samples.
    pub mean_usd: f64,
    /// Standard deviation of the samples.
    pub std_usd: f64,
    /// `(net - mean) / std`; 0 with fewer than 30 samples.
    pub z_score: f64,
    /// Share of samples at or below the current delta, 0..=100.
    pub percentile: f64,
    /// Samples used.
    pub samples: u32,
    /// Look-back in hours.
    pub window_hours: u32,
    /// `retail_heavily_short`, `retail_short`, `neutral`, `retail_long` or
    /// `retail_heavily_long`.
    pub signal: String,
}

/// `GET /api/hlp/sentiment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpSentimentReport {
    /// Look-back in hours.
    pub hours: u32,
    /// `None` until a vault was read.
    pub sentiment: Option<HlpSentiment>,
    /// Server time of the view.
    pub updated: Millis,
}

/// Liquidations in one window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CountUsd {
    /// Events.
    pub count: u64,
    /// USD.
    pub usd: f64,
}

/// A feed with its health verdict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedStatus {
    /// The feed.
    #[serde(flatten)]
    pub feed: Feed,
    /// Connected and heard from within the last minute.
    pub healthy: bool,
}

/// `GET /api/hlp/liquidators/status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidatorStatus {
    /// Newest Hyperliquid liquidation since the server started.
    pub last_liquidation: Option<Millis>,
    /// `1h` and `24h`.
    pub windows: OrderedMap<CountUsd>,
    /// The feed that detects liquidations.
    pub feed: Option<FeedStatus>,
    /// Server time of the view.
    pub updated: Millis,
}

// ----------------------------------------------------------- smart money

/// `GET /api/smart_money/rankings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartRankings {
    /// Top wallets by 30-day PnL, best first.
    pub smart: Vec<Labeled<TraderStats>>,
    /// Bottom wallets by 30-day PnL, worst first.
    pub dumb: Vec<Labeled<TraderStats>>,
    /// When the leaderboard was read; 0 before the first read.
    pub rankings_updated: Millis,
    /// Server time of the view.
    pub updated: Millis,
}

/// A large position of a wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopPosition {
    /// Coin.
    pub coin: String,
    /// Side.
    pub side: Side,
    /// USD.
    pub notional: f64,
}

/// Tracked positions of one wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSummary {
    /// False until the wallet's first snapshot.
    pub tracked: bool,
    /// Open positions.
    pub count: usize,
    /// Long USD.
    pub long_usd: f64,
    /// Short USD.
    pub short_usd: f64,
    /// Long minus short USD.
    pub net_usd: f64,
    /// Unrealized PnL.
    pub unrealized_pnl: f64,
    /// Largest positions, at most 5.
    pub top: Vec<TopPosition>,
    /// Time of the snapshot.
    pub updated: Option<Millis>,
}

/// One smart wallet with its positions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LeaderRow {
    /// 1 is the highest 30-day PnL.
    pub rank: usize,
    /// Leaderboard stats.
    #[serde(flatten)]
    pub stats: Labeled<TraderStats>,
    /// Tracked positions.
    pub positions: PositionSummary,
}

/// `GET /api/smart_money/leaderboard.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartLeaderboard {
    /// Rows returned.
    pub count: usize,
    /// Rank order.
    pub data: Vec<LeaderRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// Change of smart-money positioning in one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartSignal {
    /// Coin.
    pub coin: String,
    /// Smart cohort net USD (long minus short).
    pub smart_net_usd: f64,
    /// Change of `smart_net_usd` over the window.
    pub smart_net_change_usd: f64,
    /// Dumb cohort net USD.
    pub dumb_net_usd: f64,
    /// Change of `dumb_net_usd` over the window.
    pub dumb_net_change_usd: f64,
    /// Smart wallets long.
    pub smart_long_wallets: u32,
    /// Smart wallets short.
    pub smart_short_wallets: u32,
    /// `accumulating`, `distributing` or `mixed`.
    pub signal: String,
}

/// `GET /api/smart_money/signals_{window}.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartSignals {
    /// Window label.
    pub window: String,
    /// Rows returned.
    pub count: usize,
    /// Largest `|smart_net_change_usd|` first.
    pub data: Vec<SmartSignal>,
    /// Server time of the view.
    pub updated: Millis,
}

// ---------------------------------------------------------------- market

/// Market data of one coin; fields are `None` when unknown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PriceRow {
    /// Perp dex; empty for the main dex.
    pub dex: Option<String>,
    /// Mid price.
    pub mid: Option<f64>,
    /// Mark price.
    pub mark: Option<f64>,
    /// Oracle price.
    pub oracle: Option<f64>,
    /// Hourly funding rate (a fraction).
    pub funding: Option<f64>,
    /// Open interest in coin units.
    pub open_interest: Option<f64>,
    /// Open interest in USD.
    pub open_interest_usd: Option<f64>,
    /// 24 hour volume in USD.
    pub volume_24h_usd: Option<f64>,
    /// Highest leverage.
    pub max_leverage: Option<u32>,
    /// Time of the market context.
    pub updated: Option<Millis>,
}

/// `GET /api/prices` and `/api/hip3/prices`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prices {
    /// Coins returned.
    pub count: usize,
    /// Per coin, sorted.
    pub data: OrderedMap<PriceRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/price/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Price {
    /// Coin.
    pub coin: String,
    /// Market data.
    #[serde(flatten)]
    pub row: PriceRow,
    /// Server time of the view.
    pub updated_at: Millis,
}

/// `GET /api/hip3/meta`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hip3Meta {
    /// HIP-3 markets.
    pub total_symbols: usize,
    /// Dex names.
    pub dexes: Vec<String>,
    /// Markets per dex.
    pub dex_summary: OrderedMap<usize>,
    /// Sorted by coin.
    pub symbols: Vec<AssetCtx>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/bars?symbols=...`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MultiBars {
    /// Interval label.
    pub interval: String,
    /// Resolved start.
    pub start_time: Millis,
    /// Resolved end.
    pub end_time: Millis,
    /// Per symbol in request order, bars oldest first.
    pub data: OrderedMap<Vec<Bar>>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/bars/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinBars {
    /// Coin.
    pub coin: String,
    /// Interval label.
    pub interval: String,
    /// Resolved start.
    pub start_time: Millis,
    /// Resolved end.
    pub end_time: Millis,
    /// Bars returned.
    pub count: usize,
    /// Oldest first.
    pub data: Vec<Bar>,
    /// Server time of the view.
    pub updated: Millis,
}

/// One coin of the universe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UniverseRow {
    /// Perp dex; empty for the main dex.
    pub dex: String,
    /// Highest leverage.
    pub max_leverage: Option<u32>,
    /// Trade-derived bars exist.
    pub has_bars: bool,
    /// Open-interest samples exist for the last hour.
    pub has_oi_history: bool,
    /// Mark price, else the mid.
    pub mark: Option<f64>,
    /// Mid price.
    pub mid: Option<f64>,
    /// Change against the price 24 hours ago, in percent.
    pub change_24h_pct: Option<f64>,
}

/// `GET /api/universe`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Universe {
    /// Coins returned.
    pub count: usize,
    /// Per coin, sorted.
    pub data: OrderedMap<UniverseRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/ticks/latest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticks {
    /// Coins returned.
    pub count: usize,
    /// When the mids were read.
    pub time: Millis,
    /// Mid per coin, sorted.
    pub mids: OrderedMap<f64>,
}

/// One price level of an order book (Hyperliquid `l2Book`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookLevel {
    /// Price, decimal string.
    pub px: String,
    /// Size in coin units, decimal string.
    pub sz: String,
    /// Orders at this level.
    pub n: u64,
}

/// `GET /api/orderbook/{coin}`: Hyperliquid `l2Book`, unchanged.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderBook {
    /// Coin.
    pub coin: String,
    /// Time of the book.
    pub time: Millis,
    /// `[bids, asks]`.
    pub levels: Vec<Vec<BookLevel>>,
}

impl OrderBook {
    /// Bid levels, best first.
    #[must_use]
    pub fn bids(&self) -> &[BookLevel] {
        self.levels.first().map_or(&[], Vec::as_slice)
    }

    /// Ask levels, best first.
    #[must_use]
    pub fn asks(&self) -> &[BookLevel] {
        self.levels.get(1).map_or(&[], Vec::as_slice)
    }
}

/// One candle (Hyperliquid `candleSnapshot`, unchanged). Numbers are decimal strings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    /// Open time.
    pub t: Millis,
    /// Close time.
    #[serde(rename = "T")]
    pub close_time: Millis,
    /// Coin.
    pub s: String,
    /// Interval.
    pub i: String,
    /// Open.
    pub o: String,
    /// Close.
    pub c: String,
    /// High.
    pub h: String,
    /// Low.
    pub l: String,
    /// Volume in coin units.
    pub v: String,
    /// Trades.
    pub n: u64,
}

// ------------------------------------------------------ OI, funding, movers

/// `GET /api/open_interest/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OiSeries {
    /// Coin.
    pub coin: String,
    /// Look-back in hours.
    pub hours: u32,
    /// Samples returned.
    pub count: usize,
    /// At most one per minute, oldest first.
    pub points: Vec<OiPoint>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/open_interest/changes.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OiChanges {
    /// Window label.
    pub window: String,
    /// Rows returned.
    pub count: usize,
    /// Largest `|change_usd|` first.
    pub data: Vec<OiChange>,
    /// Server time of the view.
    pub updated: Millis,
}

/// Funding of one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingRow {
    /// Coin.
    pub coin: String,
    /// Perp dex; empty for the main dex.
    pub dex: Option<String>,
    /// Current hourly rate (a fraction).
    pub funding_hourly: Option<f64>,
    /// `funding_hourly * 8760 * 100`.
    pub funding_annualized_pct: Option<f64>,
    /// Predicted funding per venue.
    pub predicted: Vec<FundingVenue>,
    /// Time of the predictions.
    pub predicted_updated: Option<Millis>,
    /// Time of the market context.
    pub updated: Option<Millis>,
}

/// `GET /api/funding.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingList {
    /// `rate` or `abs`.
    pub sort: String,
    /// Rows returned.
    pub count: usize,
    /// Sorted per `sort`.
    pub data: Vec<FundingRow>,
    /// Server time of the view.
    pub updated: Millis,
}

/// One row of `/api/funding/history/{coin}` (Hyperliquid `fundingHistory`, unchanged).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingHistoryRow {
    /// Coin.
    pub coin: String,
    /// Rate, decimal string.
    #[serde(rename = "fundingRate")]
    pub funding_rate: String,
    /// Premium, decimal string.
    pub premium: String,
    /// Time of the funding payment.
    pub time: Millis,
}

/// One mover.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoverRow {
    /// Coin.
    pub coin: String,
    /// The ranked quantity.
    pub value: f64,
    /// Mark price.
    pub mark: Option<f64>,
}

/// `GET /api/movers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Movers {
    /// Ranked quantity.
    pub by: String,
    /// Window label.
    pub window: String,
    /// Highest values first.
    pub gainers: Vec<MoverRow>,
    /// Lowest values first.
    pub losers: Vec<MoverRow>,
    /// Server time of the view.
    pub updated: Millis,
}

// ---------------------------------------------------------------- wallets

/// One fill of a wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserFill {
    /// Coin.
    pub coin: String,
    /// Price.
    pub px: f64,
    /// Size in coin units.
    pub sz: f64,
    /// Aggressor side.
    pub side: TradeSide,
    /// Time.
    pub time: Millis,
    /// Direction, e.g. `Open Long`.
    pub dir: String,
    /// Realized PnL.
    pub closed_pnl: f64,
    /// Fee.
    pub fee: f64,
    /// Position before the fill.
    pub start_position: f64,
    /// Transaction hash.
    pub hash: String,
    /// Trade id.
    pub tid: u64,
    /// The wallet was the taker.
    pub crossed: bool,
    /// The fill was a liquidation.
    pub liquidation: bool,
}

/// Totals of one page of fills.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSummary {
    /// Sum of closed PnL.
    pub total_pnl: f64,
    /// Sum of notional.
    pub total_volume: f64,
    /// Sum of fees.
    pub total_fees: f64,
}

/// `GET /api/user/{address}/fills`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fills {
    /// Wallet.
    pub address: Address,
    /// Resolved start of the window.
    pub since_ms: Millis,
    /// `newest_first`.
    pub order: String,
    /// Applied limit.
    pub limit: usize,
    /// Fills returned.
    pub count: usize,
    /// The window holds more fills than `limit`.
    pub truncated: bool,
    /// Newest fill returned.
    pub newest_ms: Option<Millis>,
    /// Oldest fill returned; the cursor for paging backwards.
    pub oldest_ms: Option<Millis>,
    /// Totals of the returned page only.
    pub page_summary: PageSummary,
    /// Newest first.
    pub fills: Vec<UserFill>,
    /// Server time of the view.
    pub timestamp: Millis,
}

/// Flow of one coin of a wallet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WalletCoinFlow {
    /// Size bought.
    pub bought_sz: f64,
    /// Size sold.
    pub sold_sz: f64,
    /// Bought minus sold size.
    pub net_sz: f64,
    /// USD bought.
    pub bought_usd: f64,
    /// USD sold.
    pub sold_usd: f64,
    /// Bought minus sold USD.
    pub net_usd: f64,
    /// Fills.
    pub count: u64,
}

/// `GET /api/user/{address}/flow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WalletFlow {
    /// Wallet.
    pub address: Address,
    /// Resolved start of the window.
    pub since_ms: Millis,
    /// The coin filter.
    pub coin: Option<String>,
    /// Fills in the window.
    pub count: u64,
    /// Oldest fill.
    pub first_ms: Option<Millis>,
    /// Newest fill.
    pub last_ms: Option<Millis>,
    /// Always false: every fill in the window is aggregated.
    pub truncated: bool,
    /// USD bought.
    pub bought_usd: f64,
    /// USD sold.
    pub sold_usd: f64,
    /// Bought minus sold USD.
    pub net_usd: f64,
    /// Size bought; only with a coin filter.
    #[serde(default)]
    pub bought_sz: Option<f64>,
    /// Size sold; only with a coin filter.
    #[serde(default)]
    pub sold_sz: Option<f64>,
    /// Net size; only with a coin filter.
    #[serde(default)]
    pub net_sz: Option<f64>,
    /// Per-coin breakdown; only without a coin filter.
    #[serde(default)]
    pub coins: Option<BTreeMap<String, WalletCoinFlow>>,
    /// Server time of the view.
    pub timestamp: Millis,
}

// ------------------------------------------------------------- polymarket

/// `GET /api/poly/whales`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyWhales {
    /// The applied `min_usd`.
    pub min_usd: f64,
    /// Fills returned.
    pub count: usize,
    /// Newest first.
    pub data: Vec<PolyTrade>,
    /// Server time of the view.
    pub updated: Millis,
}

/// `GET /api/poly/profitable-traders`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyTraders {
    /// Traders returned.
    pub count: usize,
    /// By rank.
    pub data: Vec<PolyTrader>,
    /// Server time of the view.
    pub updated: Millis,
}

// ----------------------------------------------------------------- stream

/// Body of a `mids` event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidsBatch {
    /// Time of the batch.
    pub time: Millis,
    /// Coins whose mid changed (all coins in the first batch), sorted.
    pub mids: OrderedMap<f64>,
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const ADDR: &str = "0x0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn liquidation_row_with_and_without_wallet() {
        let with: LiquidationRow = serde_json::from_str(&format!(
            r#"{{"exchange":"hyperliquid","coin":"BTC","side":"long","px":100000.0,
            "sz":1.0,"notional":100000.0,"time":1765890000000,"user":"{ADDR}",
            "label":null,"tags":["whale"]}}"#
        ))
        .unwrap();
        assert_eq!(with.liquidation.exchange, Exchange::Hyperliquid);
        assert!(with.liquidation.user.is_some());
        assert_eq!(with.tags.names(), ["whale"]);
        let without: LiquidationRow = serde_json::from_str(
            r#"{"exchange":"binance","coin":"BTC","side":"short","px":1.0,
            "sz":1.0,"notional":1.0,"time":1}"#,
        )
        .unwrap();
        assert!(without.liquidation.user.is_none());
        assert!(without.label.is_none());
        assert!(without.tags.names().is_empty());
    }

    #[test]
    fn trade_row_counterparty_fields() {
        let t: TradeRow = serde_json::from_str(&format!(
            r#"{{"coin":"BTC","side":"buy","px":1.0,"sz":2.0,"notional":2.0,"time":5,
            "tid":9,"buyer":"{ADDR}","buyer_label":"Desk","buyer_tags":["whale","watchlist"],
            "seller_label":null,"seller_tags":[]}}"#
        ))
        .unwrap();
        assert_eq!(t.buyer_label.as_deref(), Some("Desk"));
        assert_eq!(t.buyer_tags.unwrap().names(), ["whale", "watchlist"]);
        assert!(t.seller_tags.is_some());
        assert!(t.trade.seller.is_none());
    }

    #[test]
    fn missing_required_field_is_an_error() {
        let r = serde_json::from_str::<SideTotals>(r#"{"count":1,"total_usd":2.0}"#);
        assert!(r.is_err());
    }

    #[test]
    fn near_position_nests_two_flattens() {
        let p: NearPosition = serde_json::from_str(&format!(
            r#"{{"address":"{ADDR}","coin":"BTC","side":"long","size":1.0,"entry_px":1.0,
            "mark_px":100000.0,"notional":2.0,"unrealized_pnl":0.0,"leverage":10.0,
            "liquidation_px":98000.0,"updated":1,"label":"x","tags":["whale"],
            "distance_to_liq_pct":2.0}}"#
        ))
        .unwrap();
        assert_eq!(p.distance_to_liq_pct, Some(2.0));
        assert_eq!(p.position.label.as_deref(), Some("x"));
        assert_eq!(p.position.item.liquidation_px, Some(98_000.0));
    }

    #[test]
    fn stats_windows_keep_order_and_flatten_totals() {
        let s: LiquidationStats = serde_json::from_str(
            r#"{"exchange":"all","windows":{"10m":{"count":2,"total_usd":3.0,"long_count":1,
            "long_usd":1.0,"short_count":1,"short_usd":2.0,
            "by_exchange":{"hyperliquid":{"count":1,"total_usd":1.0,"long_count":1,
            "long_usd":1.0,"short_count":0,"short_usd":0.0}},
            "top_coins":[{"coin":"BTC","count":2,"total_usd":3.0,"long_count":1,
            "long_usd":1.0,"short_count":1,"short_usd":2.0}]},
            "1h":{"count":0,"total_usd":0.0,"long_count":0,"long_usd":0.0,"short_count":0,
            "short_usd":0.0,"by_exchange":{},"top_coins":[]}},"updated":5}"#,
        )
        .unwrap();
        assert_eq!(s.windows.keys().collect::<Vec<_>>(), ["10m", "1h"]);
        let w = s.windows.get("10m").unwrap();
        assert_eq!(w.totals.count, 2);
        assert_eq!(w.top_coins[0].coin, "BTC");
        assert_eq!(w.by_exchange.get("hyperliquid").unwrap().long_count, 1);
    }

    #[test]
    fn raw_upstream_shapes() {
        let b: OrderBook = serde_json::from_str(
            r#"{"coin":"BTC","time":1,"levels":[[{"px":"99999.0","sz":"1.2","n":3}],
            [{"px":"100001.0","sz":"0.8","n":2}]]}"#,
        )
        .unwrap();
        assert_eq!(b.bids()[0].px, "99999.0");
        assert_eq!(b.asks()[0].n, 2);
        let c: Vec<Candle> = serde_json::from_str(
            r#"[{"t":1,"T":2,"s":"BTC","i":"1h","o":"1","c":"2","h":"3","l":"0.5","v":"9","n":4}]"#,
        )
        .unwrap();
        assert_eq!(c[0].close_time, 2);
        let f: Vec<FundingHistoryRow> = serde_json::from_str(
            r#"[{"coin":"BTC","fundingRate":"0.0000125","premium":"0.0001","time":7}]"#,
        )
        .unwrap();
        assert_eq!(f[0].funding_rate, "0.0000125");
    }

    #[test]
    fn wallet_flow_with_and_without_coin() {
        let base = r#""address":"0x0123456789abcdef0123456789abcdef01234567","since_ms":1,
            "count":0,"first_ms":null,"last_ms":null,"truncated":false,"bought_usd":0.0,
            "sold_usd":0.0,"net_usd":0.0,"timestamp":2"#;
        let all: WalletFlow = serde_json::from_str(&format!(
            r#"{{{base},"coin":null,"coins":{{"BTC":{{"bought_sz":1.0,"sold_sz":0.0,
            "net_sz":1.0,"bought_usd":1.0,"sold_usd":0.0,"net_usd":1.0,"count":1}}}}}}"#
        ))
        .unwrap();
        assert!(all.coins.unwrap().contains_key("BTC"));
        assert!(all.bought_sz.is_none());
        let one: WalletFlow = serde_json::from_str(&format!(
            r#"{{{base},"coin":"BTC","bought_sz":1.0,"sold_sz":0.0,"net_sz":1.0}}"#
        ))
        .unwrap();
        assert_eq!(one.net_sz, Some(1.0));
        assert!(one.coins.is_none());
    }
}
