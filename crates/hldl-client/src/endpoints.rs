//! One typed method per endpoint of the HTTP API.

use hldl_core::{Exchange, Window};
use serde_json::Value;

use crate::{
    client::Client,
    error::{Error, Result},
    params::{
        BarQuery, BuyersQuery, CandleQuery, ChangesQuery, FillsQuery, FlowQuery,
        FundingHistoryQuery, FundingSort, LevelsQuery, LiquidationQuery, LiquidationScope, Market,
        MoversQuery, NearLiquidationQuery, OiChangesQuery, PolyQuery, PositionsQuery, Query,
        SignalWindow, SnapshotsQuery, TradeQuery, check_address, check_coin, check_dex,
        check_window, coin_list, hours_in,
    },
    types::{
        AccountSnapshot, AllPositions, Buyers, Candle, CoinBars, Cvd, Fills, FlowSummary,
        FundingHistoryRow, FundingList, FundingRow, Health, Hip3Meta, HlpDeltas, HlpFlips,
        HlpPositions, HlpSentimentReport, LiquidationLevels, LiquidationList, LiquidationStats,
        LiquidationTotals, LiquidatorStatus, Movers, MultiBars, NearLiquidation, OiChanges,
        OiSeries, OrderBook, OrderFlow, PolyHealth, PolyTraders, PolyWhales, PositionChanges,
        PositionSnapshots, Price, Prices, SmartLeaderboard, SmartRankings, SmartSignals, Status,
        Ticks, TopPositions, TradeList, Universe, WalletFlow, WhaleWallets,
    },
};

fn window_segment(w: Window, allowed: &[Window], set: &str) -> Result<String> {
    check_window(w, allowed, set)?;
    Ok(format!("{}.json", w.label()))
}

fn dex_query(dex: Option<&str>) -> Result<Query> {
    dex.map(|d| check_dex(d).map(|()| one("dex", d)))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn one(key: &'static str, value: impl Into<String>) -> Query {
    vec![(key, value.into())]
}

impl Client {
    /// `GET /health` (public).
    pub async fn health(&self) -> Result<Health> {
        self.get(&["health"], &Query::new()).await
    }

    /// `GET /api/poly/health` (public).
    pub async fn poly_health(&self) -> Result<PolyHealth> {
        self.get(&["api", "poly", "health"], &Query::new()).await
    }

    /// `GET /api/status.json`.
    pub async fn status(&self) -> Result<Status> {
        self.get(&["api", "status.json"], &Query::new()).await
    }

    /// `GET /api/alerts/rules.json`.
    pub async fn alert_rules(&self) -> Result<serde_json::Value> {
        self.get(&["api", "alerts", "rules.json"], &Query::new())
            .await
    }

    /// `GET /api/alerts/recent.json?limit=`.
    pub async fn alerts_recent(&self, limit: u32) -> Result<serde_json::Value> {
        if !(1..=1000).contains(&limit) {
            return Err(Error::InvalidInput(
                "limit must be between 1 and 1000".into(),
            ));
        }
        let q: Query = vec![("limit", limit.to_string())];
        self.get(&["api", "alerts", "recent.json"], &q).await
    }

    /// `GET /api/alerts/stats.json`.
    pub async fn alert_stats(&self) -> Result<serde_json::Value> {
        self.get(&["api", "alerts", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/openapi.json`.
    pub async fn openapi(&self) -> Result<serde_json::Value> {
        self.get(&["api", "openapi.json"], &Query::new()).await
    }

    /// `GET /metrics`.
    pub async fn metrics(&self) -> Result<String> {
        self.get_text(&["metrics"]).await
    }

    /// `GET /api/{scope}/{window}.json`.
    pub async fn liquidations_in(
        &self,
        scope: LiquidationScope,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        let file = window_segment(window, Window::LIQUIDATIONS, "liquidations")?;
        self.get(&["api", scope.segment(), &file], &q.query()?)
            .await
    }

    /// `GET /api/liquidations/{window}.json`.
    pub async fn liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Hyperliquid, window, q)
            .await
    }

    /// `GET /api/all_liquidations/{window}.json`.
    pub async fn all_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::All, window, q).await
    }

    /// `GET /api/binance_liquidations/{window}.json`.
    pub async fn binance_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Binance), window, q)
            .await
    }

    /// `GET /api/bybit_liquidations/{window}.json`.
    pub async fn bybit_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Bybit), window, q)
            .await
    }

    /// `GET /api/okx_liquidations/{window}.json`.
    pub async fn okx_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Okx), window, q)
            .await
    }

    /// `GET /api/liquidations/stats.json`.
    pub async fn liquidation_stats(&self) -> Result<LiquidationStats> {
        self.get(&["api", "liquidations", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/all_liquidations/stats.json`.
    pub async fn all_liquidation_stats(&self) -> Result<LiquidationStats> {
        self.get(&["api", "all_liquidations", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/all_liquidations/totals.json`.
    pub async fn liquidation_totals(&self) -> Result<LiquidationTotals> {
        self.get(&["api", "all_liquidations", "totals.json"], &Query::new())
            .await
    }

    /// `GET /api/trades.json`.
    pub async fn trades(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "trades.json"], &q.query()?).await
    }

    /// `GET /api/large_trades.json`.
    pub async fn large_trades(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "large_trades.json"], &q.query()?).await
    }

    /// `GET /api/whales.json`.
    pub async fn whales(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "whales.json"], &q.query()?).await
    }

    /// `GET /api/whale_addresses.txt`.
    pub async fn whale_addresses(&self) -> Result<Vec<String>> {
        let text = self.get_text(&["api", "whale_addresses.txt"]).await?;
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// `GET /api/whales/wallets.json`.
    pub async fn whale_wallets(&self) -> Result<WhaleWallets> {
        self.get(&["api", "whales", "wallets.json"], &Query::new())
            .await
    }

    /// `GET /api/buyers.json`.
    pub async fn buyers(&self, q: &BuyersQuery) -> Result<Buyers> {
        self.get(&["api", "buyers.json"], &q.query()?).await
    }

    /// `GET /api/orderflow.json`.
    pub async fn orderflow(&self) -> Result<OrderFlow> {
        self.get(&["api", "orderflow.json"], &Query::new()).await
    }

    /// `GET /api/imbalance/{window}.json` (`5m 15m 1h 4h 24h`).
    pub async fn imbalance(&self, window: Window) -> Result<FlowSummary> {
        let file = window_segment(window, Window::IMBALANCE, "imbalance")?;
        self.get(&["api", "imbalance", &file], &Query::new()).await
    }

    /// `GET /api/cvd/{coin}?window=`.
    pub async fn cvd(&self, coin: &str, window: Option<Window>) -> Result<Cvd> {
        check_coin(coin)?;
        let mut q = Query::new();
        if let Some(w) = window {
            check_window(w, Window::IMBALANCE, "cvd")?;
            q.push(("window", w.label().to_owned()));
        }
        self.get(&["api", "cvd", coin], &q).await
    }

    /// `GET /api/positions.json`.
    pub async fn positions(&self, q: &PositionsQuery) -> Result<TopPositions> {
        self.get(&["api", "positions.json"], &q.query()?).await
    }

    /// `GET /api/positions/all.json`.
    pub async fn positions_all(&self, market: Option<Market>) -> Result<AllPositions> {
        let q = market
            .map(|m| one("market", m.as_str()))
            .unwrap_or_default();
        self.get(&["api", "positions", "all.json"], &q).await
    }

    /// `GET /api/positions/near_liquidation.json`.
    pub async fn near_liquidation(&self, q: &NearLiquidationQuery) -> Result<NearLiquidation> {
        self.get(&["api", "positions", "near_liquidation.json"], &q.query()?)
            .await
    }

    /// `GET /api/positions/changes.json`.
    pub async fn position_changes(&self, q: &ChangesQuery) -> Result<PositionChanges> {
        self.get(&["api", "positions", "changes.json"], &q.query()?)
            .await
    }

    /// `GET /api/position_snapshots`.
    pub async fn position_snapshots(&self, q: &SnapshotsQuery) -> Result<PositionSnapshots> {
        self.get(&["api", "position_snapshots"], &q.query()?).await
    }

    /// `GET /api/liquidation_levels/{coin}`.
    pub async fn liquidation_levels(
        &self,
        coin: &str,
        q: &LevelsQuery,
    ) -> Result<LiquidationLevels> {
        check_coin(coin)?;
        self.get(&["api", "liquidation_levels", coin], &q.query()?)
            .await
    }

    /// `GET /api/hlp/positions`.
    pub async fn hlp_positions(&self, include_strategies: bool) -> Result<HlpPositions> {
        let q = if include_strategies {
            one("include_strategies", "true")
        } else {
            Query::new()
        };
        self.get(&["api", "hlp", "positions"], &q).await
    }

    /// `GET /api/hlp/deltas?hours=`.
    pub async fn hlp_deltas(&self, hours: Option<u32>) -> Result<HlpDeltas> {
        let q = hours
            .map(|h| hours_in("hours", h, 168).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "hlp", "deltas"], &q).await
    }

    /// `GET /api/hlp/flips?limit=`.
    pub async fn hlp_flips(&self, limit: Option<u32>) -> Result<HlpFlips> {
        let q = limit
            .map(|l| one("limit", l.to_string()))
            .unwrap_or_default();
        self.get(&["api", "hlp", "flips"], &q).await
    }

    /// `GET /api/hlp/sentiment?hours=`.
    pub async fn hlp_sentiment(&self, hours: Option<u32>) -> Result<HlpSentimentReport> {
        let q = hours
            .map(|h| hours_in("hours", h, 168).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "hlp", "sentiment"], &q).await
    }

    /// `GET /api/hlp/liquidators/status`.
    pub async fn hlp_liquidators_status(&self) -> Result<LiquidatorStatus> {
        self.get(&["api", "hlp", "liquidators", "status"], &Query::new())
            .await
    }

    /// `GET /api/smart_money/rankings.json`.
    pub async fn smart_rankings(&self) -> Result<SmartRankings> {
        self.get(&["api", "smart_money", "rankings.json"], &Query::new())
            .await
    }

    /// `GET /api/smart_money/leaderboard.json?limit=`.
    pub async fn smart_leaderboard(&self, limit: Option<u32>) -> Result<SmartLeaderboard> {
        let q = limit
            .map(|l| one("limit", l.to_string()))
            .unwrap_or_default();
        self.get(&["api", "smart_money", "leaderboard.json"], &q)
            .await
    }

    /// `GET /api/smart_money/signals_{window}.json`.
    pub async fn smart_signals(&self, window: SignalWindow) -> Result<SmartSignals> {
        let file = format!("signals_{}.json", window.as_str());
        self.get(&["api", "smart_money", &file], &Query::new())
            .await
    }

    /// `GET /api/prices`.
    pub async fn prices(&self) -> Result<Prices> {
        self.get(&["api", "prices"], &Query::new()).await
    }

    /// `GET /api/price/{coin}`.
    pub async fn price(&self, coin: &str) -> Result<Price> {
        check_coin(coin)?;
        self.get(&["api", "price", coin], &Query::new()).await
    }

    /// `GET /api/orderbook/{coin}`.
    pub async fn orderbook(&self, coin: &str) -> Result<OrderBook> {
        check_coin(coin)?;
        self.get(&["api", "orderbook", coin], &Query::new()).await
    }

    /// `GET /api/candles/{coin}`.
    pub async fn candles(&self, coin: &str, q: &CandleQuery) -> Result<Vec<Candle>> {
        check_coin(coin)?;
        self.get(&["api", "candles", coin], &q.query()?).await
    }

    /// `GET /api/hip3/meta`.
    pub async fn hip3_meta(&self) -> Result<Hip3Meta> {
        self.get(&["api", "hip3", "meta"], &Query::new()).await
    }

    /// `GET /api/hip3/prices`.
    pub async fn hip3_prices(&self) -> Result<Prices> {
        self.get(&["api", "hip3", "prices"], &Query::new()).await
    }

    /// `GET /api/bars?symbols=`.
    pub async fn bars<S: AsRef<str>>(&self, symbols: &[S], q: &BarQuery) -> Result<MultiBars> {
        if symbols.is_empty() {
            return Err(Error::invalid("bars needs at least one symbol"));
        }
        let symbols: Vec<String> = symbols.iter().map(|s| s.as_ref().to_owned()).collect();
        let mut query = vec![("symbols", coin_list(&symbols)?)];
        query.extend(q.query()?);
        self.get(&["api", "bars"], &query).await
    }

    /// `GET /api/bars/{coin}`.
    pub async fn coin_bars(&self, coin: &str, q: &BarQuery) -> Result<CoinBars> {
        check_coin(coin)?;
        self.get(&["api", "bars", coin], &q.query()?).await
    }

    /// `GET /api/universe`.
    pub async fn universe(&self) -> Result<Universe> {
        self.get(&["api", "universe"], &Query::new()).await
    }

    /// `GET /api/ticks/latest`.
    pub async fn ticks_latest(&self) -> Result<Ticks> {
        self.get(&["api", "ticks", "latest"], &Query::new()).await
    }

    /// `GET /api/open_interest/{coin}?hours=`.
    pub async fn open_interest(&self, coin: &str, hours: Option<u32>) -> Result<OiSeries> {
        check_coin(coin)?;
        let q = hours
            .map(|h| hours_in("hours", h, 48).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "open_interest", coin], &q).await
    }

    /// `GET /api/open_interest/changes.json`.
    pub async fn open_interest_changes(&self, q: &OiChangesQuery) -> Result<OiChanges> {
        self.get(&["api", "open_interest", "changes.json"], &q.query()?)
            .await
    }

    /// `GET /api/funding.json?sort=`.
    pub async fn funding(&self, sort: Option<FundingSort>) -> Result<FundingList> {
        let q = sort.map(|s| one("sort", s.as_str())).unwrap_or_default();
        self.get(&["api", "funding.json"], &q).await
    }

    /// `GET /api/funding/{coin}`.
    pub async fn funding_coin(&self, coin: &str) -> Result<FundingRow> {
        check_coin(coin)?;
        self.get(&["api", "funding", coin], &Query::new()).await
    }

    /// `GET /api/funding/history/{coin}`.
    pub async fn funding_history(
        &self,
        coin: &str,
        q: &FundingHistoryQuery,
    ) -> Result<Vec<FundingHistoryRow>> {
        check_coin(coin)?;
        self.get(&["api", "funding", "history", coin], &q.query()?)
            .await
    }

    /// `GET /api/movers.json`.
    pub async fn movers(&self, q: &MoversQuery) -> Result<Movers> {
        self.get(&["api", "movers.json"], &q.query()?).await
    }

    /// `GET /api/hl/clearinghouse/{address}`.
    pub async fn clearinghouse(&self, address: &str, dex: Option<&str>) -> Result<Value> {
        let a = check_address(address)?.to_string();
        let q = dex_query(dex)?;
        self.get(&["api", "hl", "clearinghouse", &a], &q).await
    }

    /// `GET /api/account/{address}`.
    pub async fn account(&self, address: &str, dex: Option<&str>) -> Result<Value> {
        let a = check_address(address)?.to_string();
        let q = dex_query(dex)?;
        self.get(&["api", "account", &a], &q).await
    }

    /// `GET /api/hl/open_orders/{address}`.
    pub async fn open_orders(
        &self,
        address: &str,
        coin: Option<&str>,
        dex: Option<&str>,
    ) -> Result<Value> {
        let a = check_address(address)?.to_string();
        let mut q = Query::new();
        if let Some(c) = coin {
            check_coin(c)?;
            q.push(("coin", c.to_owned()));
        }
        q.extend(dex_query(dex)?);
        self.get(&["api", "hl", "open_orders", &a], &q).await
    }

    /// `GET /api/user/{address}/positions`.
    pub async fn user_positions(&self, address: &str) -> Result<AccountSnapshot> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "positions"], &Query::new())
            .await
    }

    /// `GET /api/user/{address}/fills`.
    pub async fn user_fills(&self, address: &str, q: &FillsQuery) -> Result<Fills> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "fills"], &q.query()?).await
    }

    /// `GET /api/user/{address}/flow`.
    pub async fn user_flow(&self, address: &str, q: &FlowQuery) -> Result<WalletFlow> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "flow"], &q.query()?).await
    }

    /// `GET /api/poly/whales`.
    pub async fn poly_whales(&self, q: &PolyQuery) -> Result<PolyWhales> {
        self.get(&["api", "poly", "whales"], &q.query()?).await
    }

    /// `GET /api/poly/profitable-traders`.
    pub async fn poly_profitable_traders(&self) -> Result<PolyTraders> {
        self.get(&["api", "poly", "profitable-traders"], &Query::new())
            .await
    }
}
