//! Response types.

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
    #[serde(flatten)]
    pub item: T,
    pub label: Option<String>,
    pub tags: Tags,
}

/// Health of one upstream feed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Feed {
    pub name: String,
    pub connected: bool,
    pub last_message: Option<Millis>,
    pub messages: u64,
    pub reconnects: u64,
    pub errors: u64,
    #[serde(default)]
    pub last_error: Option<String>,
}

/// `GET /health`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Health {
    pub status: String,
    /// Seconds since start.
    pub uptime_secs: i64,
    pub feeds: Vec<Feed>,
}

/// `GET /api/status.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub status: String,
    pub version: String,
    /// Seconds since start.
    pub uptime_secs: i64,
    pub feeds: Vec<Feed>,
    pub hl_budget_remaining: u32,
    pub hl_budget_per_min: u32,
    pub open_streams: usize,
    #[serde(default)]
    pub persistence: Option<serde_json::Value>,
}

/// `GET /api/poly/health`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyHealth {
    pub status: String,
    pub feeds: Vec<Feed>,
    pub whale_trades: usize,
    pub leaders: usize,
}

/// A liquidation row; `label` and `tags` are present when `user` is known.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationRow {
    #[serde(flatten)]
    pub liquidation: Liquidation,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub tags: Tags,
}

/// `GET /api/{scope}_liquidations/{window}.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationList {
    pub window: String,
    pub exchange: String,
    pub count: u64,
    /// USD of all matches.
    pub total_usd: f64,
    /// USD of liquidated longs.
    pub long_usd: f64,
    /// USD of liquidated shorts.
    pub short_usd: f64,
    pub long_count: u64,
    pub short_count: u64,
    pub truncated: bool,
    pub data: Vec<LiquidationRow>,
    pub updated: Millis,
}

/// Count and USD by side.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SideTotals {
    pub count: u64,
    /// USD.
    pub total_usd: f64,
    pub long_count: u64,
    /// USD of liquidated longs.
    pub long_usd: f64,
    pub short_count: u64,
    /// USD of liquidated shorts.
    pub short_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinTotals {
    pub coin: String,
    #[serde(flatten)]
    pub totals: SideTotals,
}

/// One window of the stats.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowStats {
    #[serde(flatten)]
    pub totals: SideTotals,
    pub by_exchange: OrderedMap<SideTotals>,
    /// Top 20 coins by USD.
    pub top_coins: Vec<CoinTotals>,
}

/// `GET /api/liquidations/stats.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationStats {
    pub exchange: String,
    pub windows: OrderedMap<WindowStats>,
    pub updated: Millis,
}

/// One window of the rolling totals.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TotalsWindow {
    #[serde(flatten)]
    pub totals: SideTotals,
    pub by_exchange: OrderedMap<SideTotals>,
}

/// `GET /api/all_liquidations/totals.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationTotals {
    pub windows: OrderedMap<TotalsWindow>,
    pub updated: Millis,
}

/// A trade with the label and tags of each known counterparty.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeRow {
    #[serde(flatten)]
    pub trade: Trade,
    #[serde(default)]
    pub buyer_label: Option<String>,
    #[serde(default)]
    pub buyer_tags: Option<Tags>,
    #[serde(default)]
    pub seller_label: Option<String>,
    #[serde(default)]
    pub seller_tags: Option<Tags>,
}

/// `GET /api/trades.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TradeList {
    pub count: usize,
    pub data: Vec<TradeRow>,
    pub updated: Millis,
}

/// A wallet of the whale registry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhaleWallet {
    #[serde(flatten)]
    pub info: WhaleInfo,
    pub label: Option<String>,
}

/// `GET /api/whales/wallets.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WhaleWallets {
    pub count: usize,
    /// By `volume_usd`, descending.
    pub data: Vec<WhaleWallet>,
    pub updated: Millis,
}

/// One buyer of `/api/buyers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buyer {
    pub address: Address,
    pub label: Option<String>,
    pub tags: Tags,
    /// USD bought.
    pub buy_usd: f64,
    pub trades: u64,
    pub last_time: Millis,
}

/// `GET /api/buyers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Buyers {
    /// The applied `min_usd`.
    pub min_usd: f64,
    pub coins: Option<Vec<String>>,
    pub count: usize,
    /// USD of all matching trades.
    pub total_usd: f64,
    pub truncated: bool,
    pub by_buyer: Vec<Buyer>,
    pub data: Vec<TradeRow>,
    pub updated: Millis,
}

/// Flow of one window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FlowSummary {
    pub window: String,
    pub total: CoinFlow,
    pub coins: Vec<CoinFlow>,
}

/// `GET /api/orderflow.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderFlow {
    pub windows: OrderedMap<FlowSummary>,
    pub updated: Millis,
}

/// `GET /api/cvd/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Cvd {
    pub coin: String,
    pub window: String,
    pub points: Vec<CvdPoint>,
    pub updated: Millis,
}

/// `GET /api/positions.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopPositions {
    pub coin: Option<String>,
    pub market: String,
    pub longs: Vec<Labeled<Position>>,
    pub shorts: Vec<Labeled<Position>>,
    pub updated: Millis,
}

/// Longs and shorts of one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSides {
    pub longs: Vec<Labeled<Position>>,
    pub shorts: Vec<Labeled<Position>>,
}

/// `GET /api/positions/all.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AllPositions {
    pub market: String,
    pub coins: OrderedMap<PositionSides>,
    pub updated: Millis,
}

/// A position close to its liquidation price.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearPosition {
    #[serde(flatten)]
    pub position: Labeled<Position>,
    /// Distance from mark to liquidation in percent of the mark.
    pub distance_to_liq_pct: Option<f64>,
}

/// `GET /api/positions/near_liquidation.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NearLiquidation {
    pub max_distance_pct: f64,
    pub count: usize,
    pub data: Vec<NearPosition>,
    pub updated: Millis,
}

/// `GET /api/positions/changes.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionChanges {
    pub hours: u32,
    pub count: usize,
    pub truncated: bool,
    pub data: Vec<Labeled<PositionChange>>,
    pub updated: Millis,
}

/// `GET /api/position_snapshots`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSnapshots {
    pub symbol: Option<String>,
    pub hours: u32,
    pub count: usize,
    pub truncated: bool,
    pub data: Vec<Labeled<NearLiqSnapshot>>,
    pub updated: Millis,
}

/// `GET /api/liquidation_levels/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidationLevels {
    pub coin: String,
    pub mark_px: f64,
    pub band_pct: f64,
    pub range_pct: f64,
    /// Long USD over all bands.
    pub total_long_usd: f64,
    /// Short USD over all bands.
    pub total_short_usd: f64,
    pub positions: u64,
    pub levels: Vec<LiqLevel>,
    pub updated: Millis,
}

/// `GET /api/hlp/positions`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpPositions {
    pub summary: Option<HlpSummary>,
    pub combined: Vec<HlpNet>,
    #[serde(default)]
    pub strategies: Option<Vec<Labeled<HlpStrategy>>>,
    pub updated: Millis,
}

/// `GET /api/hlp/deltas`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpDeltas {
    pub hours: u32,
    pub count: usize,
    pub points: Vec<HlpDeltaPoint>,
    pub updated: Millis,
}

/// `GET /api/hlp/flips`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpFlips {
    pub count: usize,
    pub data: Vec<HlpFlip>,
    pub updated: Millis,
}

/// The current HLP net delta against its recent samples.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpSentiment {
    /// Current net delta in USD.
    pub net_delta_usd: f64,
    pub mean_usd: f64,
    pub std_usd: f64,
    pub z_score: f64,
    pub percentile: f64,
    pub samples: u32,
    pub window_hours: u32,
    pub signal: String,
}

/// `GET /api/hlp/sentiment`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HlpSentimentReport {
    pub hours: u32,
    pub sentiment: Option<HlpSentiment>,
    pub updated: Millis,
}

/// Liquidations in one window.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CountUsd {
    pub count: u64,
    /// USD.
    pub usd: f64,
}

/// A feed with its health verdict.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FeedStatus {
    #[serde(flatten)]
    pub feed: Feed,
    pub healthy: bool,
}

/// `GET /api/hlp/liquidators/status`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiquidatorStatus {
    pub last_liquidation: Option<Millis>,
    pub windows: OrderedMap<CountUsd>,
    pub feed: Option<FeedStatus>,
    pub updated: Millis,
}

/// `GET /api/smart_money/rankings.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartRankings {
    pub smart: Vec<Labeled<TraderStats>>,
    pub dumb: Vec<Labeled<TraderStats>>,
    pub rankings_updated: Millis,
    pub updated: Millis,
}

/// A large position of a wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopPosition {
    pub coin: String,
    pub side: Side,
    /// USD.
    pub notional: f64,
}

/// Tracked positions of one wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionSummary {
    pub tracked: bool,
    pub count: usize,
    /// Long USD.
    pub long_usd: f64,
    /// Short USD.
    pub short_usd: f64,
    /// Long minus short USD.
    pub net_usd: f64,
    pub unrealized_pnl: f64,
    pub top: Vec<TopPosition>,
    pub updated: Option<Millis>,
}

/// One smart wallet with its positions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LeaderRow {
    pub rank: usize,
    #[serde(flatten)]
    pub stats: Labeled<TraderStats>,
    pub positions: PositionSummary,
}

/// `GET /api/smart_money/leaderboard.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartLeaderboard {
    pub count: usize,
    pub data: Vec<LeaderRow>,
    pub updated: Millis,
}

/// Change of smart-money positioning in one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartSignal {
    pub coin: String,
    /// Smart cohort net USD (long minus short).
    pub smart_net_usd: f64,
    /// Change of `smart_net_usd` over the window.
    pub smart_net_change_usd: f64,
    /// Dumb cohort net USD.
    pub dumb_net_usd: f64,
    /// Change of `dumb_net_usd` over the window.
    pub dumb_net_change_usd: f64,
    pub smart_long_wallets: u32,
    pub smart_short_wallets: u32,
    pub signal: String,
}

/// `GET /api/smart_money/signals_{window}.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SmartSignals {
    pub window: String,
    pub count: usize,
    /// Largest `|smart_net_change_usd|` first.
    pub data: Vec<SmartSignal>,
    pub updated: Millis,
}

/// Market data of one coin; fields are `None` when unknown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PriceRow {
    pub dex: Option<String>,
    pub mid: Option<f64>,
    pub mark: Option<f64>,
    pub oracle: Option<f64>,
    /// Hourly funding rate (a fraction).
    pub funding: Option<f64>,
    pub open_interest: Option<f64>,
    /// Open interest in USD.
    pub open_interest_usd: Option<f64>,
    /// 24 hour volume in USD.
    pub volume_24h_usd: Option<f64>,
    pub max_leverage: Option<u32>,
    pub updated: Option<Millis>,
}

/// `GET /api/prices`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Prices {
    pub count: usize,
    pub data: OrderedMap<PriceRow>,
    pub updated: Millis,
}

/// `GET /api/price/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub coin: String,
    #[serde(flatten)]
    pub row: PriceRow,
    pub updated_at: Millis,
}

/// `GET /api/hip3/meta`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hip3Meta {
    pub total_symbols: usize,
    pub dexes: Vec<String>,
    pub dex_summary: OrderedMap<usize>,
    pub symbols: Vec<AssetCtx>,
    pub updated: Millis,
}

/// `GET /api/bars?symbols=...`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MultiBars {
    pub interval: String,
    pub start_time: Millis,
    pub end_time: Millis,
    pub data: OrderedMap<Vec<Bar>>,
    pub updated: Millis,
}

/// `GET /api/bars/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoinBars {
    pub coin: String,
    pub interval: String,
    pub start_time: Millis,
    pub end_time: Millis,
    pub count: usize,
    pub data: Vec<Bar>,
    pub updated: Millis,
}

/// One coin of the universe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UniverseRow {
    pub dex: String,
    pub max_leverage: Option<u32>,
    pub has_bars: bool,
    pub has_oi_history: bool,
    pub mark: Option<f64>,
    pub mid: Option<f64>,
    /// Change against the price 24 hours ago, in percent.
    pub change_24h_pct: Option<f64>,
}

/// `GET /api/universe`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Universe {
    pub count: usize,
    pub data: OrderedMap<UniverseRow>,
    pub updated: Millis,
}

/// `GET /api/ticks/latest`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticks {
    pub count: usize,
    pub time: Millis,
    pub mids: OrderedMap<f64>,
}

/// One price level of an order book (Hyperliquid `l2Book`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookLevel {
    pub px: String,
    pub sz: String,
    pub n: u64,
}

/// `GET /api/orderbook/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OrderBook {
    pub coin: String,
    pub time: Millis,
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

/// One candle (Hyperliquid `candleSnapshot`, unchanged).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    pub t: Millis,
    #[serde(rename = "T")]
    pub close_time: Millis,
    pub s: String,
    pub i: String,
    pub o: String,
    pub c: String,
    pub h: String,
    pub l: String,
    pub v: String,
    pub n: u64,
}

/// `GET /api/open_interest/{coin}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OiSeries {
    pub coin: String,
    pub hours: u32,
    pub count: usize,
    pub points: Vec<OiPoint>,
    pub updated: Millis,
}

/// `GET /api/open_interest/changes.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OiChanges {
    pub window: String,
    pub count: usize,
    /// Largest `|change_usd|` first.
    pub data: Vec<OiChange>,
    pub updated: Millis,
}

/// Funding of one coin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingRow {
    pub coin: String,
    pub dex: Option<String>,
    /// Current hourly rate (a fraction).
    pub funding_hourly: Option<f64>,
    pub funding_annualized_pct: Option<f64>,
    pub predicted: Vec<FundingVenue>,
    pub predicted_updated: Option<Millis>,
    pub updated: Option<Millis>,
}

/// `GET /api/funding.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingList {
    pub sort: String,
    pub count: usize,
    pub data: Vec<FundingRow>,
    pub updated: Millis,
}

/// One row of `/api/funding/history/{coin}` (Hyperliquid `fundingHistory`, unchanged).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundingHistoryRow {
    pub coin: String,
    #[serde(rename = "fundingRate")]
    pub funding_rate: String,
    pub premium: String,
    pub time: Millis,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoverRow {
    pub coin: String,
    pub value: f64,
    pub mark: Option<f64>,
}

/// `GET /api/movers.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Movers {
    pub by: String,
    pub window: String,
    pub gainers: Vec<MoverRow>,
    pub losers: Vec<MoverRow>,
    pub updated: Millis,
}

/// One fill of a wallet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserFill {
    pub coin: String,
    pub px: f64,
    pub sz: f64,
    pub side: TradeSide,
    pub time: Millis,
    pub dir: String,
    pub closed_pnl: f64,
    pub fee: f64,
    pub start_position: f64,
    pub hash: String,
    pub tid: u64,
    pub crossed: bool,
    pub liquidation: bool,
}

/// Totals of one page of fills.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSummary {
    pub total_pnl: f64,
    pub total_volume: f64,
    pub total_fees: f64,
}

/// `GET /api/user/{address}/fills`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fills {
    pub address: Address,
    pub since_ms: Millis,
    pub order: String,
    pub limit: usize,
    pub count: usize,
    pub truncated: bool,
    pub newest_ms: Option<Millis>,
    pub oldest_ms: Option<Millis>,
    pub page_summary: PageSummary,
    pub fills: Vec<UserFill>,
    pub timestamp: Millis,
}

/// Flow of one coin of a wallet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WalletCoinFlow {
    pub bought_sz: f64,
    pub sold_sz: f64,
    pub net_sz: f64,
    /// USD bought.
    pub bought_usd: f64,
    /// USD sold.
    pub sold_usd: f64,
    /// Bought minus sold USD.
    pub net_usd: f64,
    pub count: u64,
}

/// `GET /api/user/{address}/flow`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WalletFlow {
    pub address: Address,
    pub since_ms: Millis,
    pub coin: Option<String>,
    pub count: u64,
    pub first_ms: Option<Millis>,
    pub last_ms: Option<Millis>,
    pub truncated: bool,
    /// USD bought.
    pub bought_usd: f64,
    /// USD sold.
    pub sold_usd: f64,
    /// Bought minus sold USD.
    pub net_usd: f64,
    #[serde(default)]
    pub bought_sz: Option<f64>,
    #[serde(default)]
    pub sold_sz: Option<f64>,
    #[serde(default)]
    pub net_sz: Option<f64>,
    #[serde(default)]
    pub coins: Option<BTreeMap<String, WalletCoinFlow>>,
    pub timestamp: Millis,
}

/// `GET /api/poly/whales`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyWhales {
    /// The applied `min_usd`.
    pub min_usd: f64,
    pub count: usize,
    pub data: Vec<PolyTrade>,
    pub updated: Millis,
}

/// `GET /api/poly/profitable-traders`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolyTraders {
    pub count: usize,
    pub data: Vec<PolyTrader>,
    pub updated: Millis,
}

/// Body of a `mids` event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidsBatch {
    pub time: Millis,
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
