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
    // ------------------------------------------------------- health, status

    /// `GET /health` (public): liveness and feed health.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn health(&self) -> Result<Health> {
        self.get(&["health"], &Query::new()).await
    }

    /// `GET /api/poly/health` (public): Polymarket feeds.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn poly_health(&self) -> Result<PolyHealth> {
        self.get(&["api", "poly", "health"], &Query::new()).await
    }

    /// `GET /api/status.json`: health plus version and upstream budget.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn status(&self) -> Result<Status> {
        self.get(&["api", "status.json"], &Query::new()).await
    }

    /// `GET /api/alerts/rules.json`: configured rules and channels, without
    /// secrets (`{"enabled": false, ...}` when alerts are off).
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn alert_rules(&self) -> Result<serde_json::Value> {
        self.get(&["api", "alerts", "rules.json"], &Query::new())
            .await
    }

    /// `GET /api/alerts/recent.json?limit=`: newest fired alerts first (1..=1000).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a limit outside 1..=1000, or any other [`Error`].
    pub async fn alerts_recent(&self, limit: u32) -> Result<serde_json::Value> {
        if !(1..=1000).contains(&limit) {
            return Err(Error::InvalidInput(
                "limit must be between 1 and 1000".into(),
            ));
        }
        let q: Query = vec![("limit", limit.to_string())];
        self.get(&["api", "alerts", "recent.json"], &q).await
    }

    /// `GET /api/alerts/stats.json`: fired, suppressed and per-channel delivery counters.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn alert_stats(&self) -> Result<serde_json::Value> {
        self.get(&["api", "alerts", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/openapi.json`: the OpenAPI 3.1 description of this server.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn openapi(&self) -> Result<serde_json::Value> {
        self.get(&["api", "openapi.json"], &Query::new()).await
    }

    /// `GET /metrics`: Prometheus text. The server serves it only with
    /// `HLDL_METRICS=true`; otherwise the error code is `not_found`.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn metrics(&self) -> Result<String> {
        self.get_text(&["metrics"]).await
    }

    // --------------------------------------------------------- liquidations

    /// `GET /api/{scope}/{window}.json`: liquidations of `scope` in `window`
    /// (`10m 1h 4h 12h 24h 2d 7d`).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a window outside the liquidation set or a
    /// bad query; otherwise any [`Error`].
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

    /// `GET /api/liquidations/{window}.json`: Hyperliquid liquidations.
    ///
    /// # Errors
    /// As [`liquidations_in`](Self::liquidations_in).
    pub async fn liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Hyperliquid, window, q)
            .await
    }

    /// `GET /api/all_liquidations/{window}.json`: every venue.
    ///
    /// # Errors
    /// As [`liquidations_in`](Self::liquidations_in).
    pub async fn all_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::All, window, q).await
    }

    /// `GET /api/binance_liquidations/{window}.json`.
    ///
    /// # Errors
    /// As [`liquidations_in`](Self::liquidations_in).
    pub async fn binance_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Binance), window, q)
            .await
    }

    /// `GET /api/bybit_liquidations/{window}.json`.
    ///
    /// # Errors
    /// As [`liquidations_in`](Self::liquidations_in).
    pub async fn bybit_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Bybit), window, q)
            .await
    }

    /// `GET /api/okx_liquidations/{window}.json`.
    ///
    /// # Errors
    /// As [`liquidations_in`](Self::liquidations_in).
    pub async fn okx_liquidations(
        &self,
        window: Window,
        q: &LiquidationQuery,
    ) -> Result<LiquidationList> {
        self.liquidations_in(LiquidationScope::Exchange(Exchange::Okx), window, q)
            .await
    }

    /// `GET /api/liquidations/stats.json`: every window, Hyperliquid only.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn liquidation_stats(&self) -> Result<LiquidationStats> {
        self.get(&["api", "liquidations", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/all_liquidations/stats.json`: every window and venue.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn all_liquidation_stats(&self) -> Result<LiquidationStats> {
        self.get(&["api", "all_liquidations", "stats.json"], &Query::new())
            .await
    }

    /// `GET /api/all_liquidations/totals.json`: rolling totals
    /// (`5m 15m 1h 2h 3h 4h`) with the split per venue.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn liquidation_totals(&self) -> Result<LiquidationTotals> {
        self.get(&["api", "all_liquidations", "totals.json"], &Query::new())
            .await
    }

    // ------------------------------------------------------ trades, whales

    /// `GET /api/trades.json`: latest trades (15 minutes retained).
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn trades(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "trades.json"], &q.query()?).await
    }

    /// `GET /api/large_trades.json`: trades above the large-trade threshold.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn large_trades(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "large_trades.json"], &q.query()?).await
    }

    /// `GET /api/whales.json`: trades above the whale threshold.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn whales(&self, q: &TradeQuery) -> Result<TradeList> {
        self.get(&["api", "whales.json"], &q.query()?).await
    }

    /// `GET /api/whale_addresses.txt`: one whale address per line, highest
    /// volume first.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn whale_addresses(&self) -> Result<Vec<String>> {
        let text = self.get_text(&["api", "whale_addresses.txt"]).await?;
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// `GET /api/whales/wallets.json`: the whale registry.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn whale_wallets(&self) -> Result<WhaleWallets> {
        self.get(&["api", "whales", "wallets.json"], &Query::new())
            .await
    }

    /// `GET /api/buyers.json`: taker buys with the largest buyers.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn buyers(&self, q: &BuyersQuery) -> Result<Buyers> {
        self.get(&["api", "buyers.json"], &q.query()?).await
    }

    // ------------------------------------------------------------ order flow

    /// `GET /api/orderflow.json`: flow of every imbalance window.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn orderflow(&self) -> Result<OrderFlow> {
        self.get(&["api", "orderflow.json"], &Query::new()).await
    }

    /// `GET /api/imbalance/{window}.json` (`5m 15m 1h 4h 24h`).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for another window; otherwise any [`Error`].
    pub async fn imbalance(&self, window: Window) -> Result<FlowSummary> {
        let file = window_segment(window, Window::IMBALANCE, "imbalance")?;
        self.get(&["api", "imbalance", &file], &Query::new()).await
    }

    /// `GET /api/cvd/{coin}?window=`: per-minute cumulative volume delta
    /// (`window`: `5m 15m 1h 4h 24h`, server default `1h`).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or window; otherwise any [`Error`].
    pub async fn cvd(&self, coin: &str, window: Option<Window>) -> Result<Cvd> {
        check_coin(coin)?;
        let mut q = Query::new();
        if let Some(w) = window {
            check_window(w, Window::IMBALANCE, "cvd")?;
            q.push(("window", w.label().to_owned()));
        }
        self.get(&["api", "cvd", coin], &q).await
    }

    // ------------------------------------------------------------- positions

    /// `GET /api/positions.json`: top longs and shorts of tracked wallets.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn positions(&self, q: &PositionsQuery) -> Result<TopPositions> {
        self.get(&["api", "positions.json"], &q.query()?).await
    }

    /// `GET /api/positions/all.json`: top 50 per side for every coin.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn positions_all(&self, market: Option<Market>) -> Result<AllPositions> {
        let q = market
            .map(|m| one("market", m.as_str()))
            .unwrap_or_default();
        self.get(&["api", "positions", "all.json"], &q).await
    }

    /// `GET /api/positions/near_liquidation.json`: positions close to their
    /// liquidation price, closest first.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn near_liquidation(&self, q: &NearLiquidationQuery) -> Result<NearLiquidation> {
        self.get(&["api", "positions", "near_liquidation.json"], &q.query()?)
            .await
    }

    /// `GET /api/positions/changes.json`: opened, increased, reduced, closed
    /// and flipped positions.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn position_changes(&self, q: &ChangesQuery) -> Result<PositionChanges> {
        self.get(&["api", "positions", "changes.json"], &q.query()?)
            .await
    }

    /// `GET /api/position_snapshots`: per-minute snapshots of positions near
    /// liquidation.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn position_snapshots(&self, q: &SnapshotsQuery) -> Result<PositionSnapshots> {
        self.get(&["api", "position_snapshots"], &q.query()?).await
    }

    /// `GET /api/liquidation_levels/{coin}`: liquidation prices of tracked
    /// positions grouped into price bands.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or query; otherwise any [`Error`].
    pub async fn liquidation_levels(
        &self,
        coin: &str,
        q: &LevelsQuery,
    ) -> Result<LiquidationLevels> {
        check_coin(coin)?;
        self.get(&["api", "liquidation_levels", coin], &q.query()?)
            .await
    }

    // ------------------------------------------------------------------- HLP

    /// `GET /api/hlp/positions`: combined HLP exposure, optionally with every
    /// strategy vault.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn hlp_positions(&self, include_strategies: bool) -> Result<HlpPositions> {
        let q = if include_strategies {
            one("include_strategies", "true")
        } else {
            Query::new()
        };
        self.get(&["api", "hlp", "positions"], &q).await
    }

    /// `GET /api/hlp/deltas?hours=`: per-minute net delta (`hours` 1..=168,
    /// server default 24).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for `hours` out of range; otherwise any [`Error`].
    pub async fn hlp_deltas(&self, hours: Option<u32>) -> Result<HlpDeltas> {
        let q = hours
            .map(|h| hours_in("hours", h, 168).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "hlp", "deltas"], &q).await
    }

    /// `GET /api/hlp/flips?limit=`: times the net delta changed sign
    /// (`limit` server default 50, maximum 500).
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn hlp_flips(&self, limit: Option<u32>) -> Result<HlpFlips> {
        let q = limit
            .map(|l| one("limit", l.to_string()))
            .unwrap_or_default();
        self.get(&["api", "hlp", "flips"], &q).await
    }

    /// `GET /api/hlp/sentiment?hours=`: the net delta against its samples
    /// (`hours` 1..=168, server default 24).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for `hours` out of range; otherwise any [`Error`].
    pub async fn hlp_sentiment(&self, hours: Option<u32>) -> Result<HlpSentimentReport> {
        let q = hours
            .map(|h| hours_in("hours", h, 168).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "hlp", "sentiment"], &q).await
    }

    /// `GET /api/hlp/liquidators/status`: Hyperliquid liquidations seen and
    /// the health of the feed that detects them.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn hlp_liquidators_status(&self) -> Result<LiquidatorStatus> {
        self.get(&["api", "hlp", "liquidators", "status"], &Query::new())
            .await
    }

    // ----------------------------------------------------------- smart money

    /// `GET /api/smart_money/rankings.json`: top and bottom leaderboard wallets.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn smart_rankings(&self) -> Result<SmartRankings> {
        self.get(&["api", "smart_money", "rankings.json"], &Query::new())
            .await
    }

    /// `GET /api/smart_money/leaderboard.json?limit=`: smart wallets with
    /// their positions (`limit` 1..=500, server default 50).
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn smart_leaderboard(&self, limit: Option<u32>) -> Result<SmartLeaderboard> {
        let q = limit
            .map(|l| one("limit", l.to_string()))
            .unwrap_or_default();
        self.get(&["api", "smart_money", "leaderboard.json"], &q)
            .await
    }

    /// `GET /api/smart_money/signals_{window}.json`: change of smart and dumb
    /// net positioning per coin.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn smart_signals(&self, window: SignalWindow) -> Result<SmartSignals> {
        let file = format!("signals_{}.json", window.as_str());
        self.get(&["api", "smart_money", &file], &Query::new())
            .await
    }

    // ---------------------------------------------------------------- market

    /// `GET /api/prices`: every known coin.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn prices(&self) -> Result<Prices> {
        self.get(&["api", "prices"], &Query::new()).await
    }

    /// `GET /api/price/{coin}`.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin; otherwise any [`Error`]
    /// (`unknown_coin`, `no_price`).
    pub async fn price(&self, coin: &str) -> Result<Price> {
        check_coin(coin)?;
        self.get(&["api", "price", coin], &Query::new()).await
    }

    /// `GET /api/orderbook/{coin}`: Hyperliquid `l2Book`, unchanged.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin; otherwise any [`Error`].
    pub async fn orderbook(&self, coin: &str) -> Result<OrderBook> {
        check_coin(coin)?;
        self.get(&["api", "orderbook", coin], &Query::new()).await
    }

    /// `GET /api/candles/{coin}`: Hyperliquid `candleSnapshot`, unchanged.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or query; otherwise any [`Error`].
    pub async fn candles(&self, coin: &str, q: &CandleQuery) -> Result<Vec<Candle>> {
        check_coin(coin)?;
        self.get(&["api", "candles", coin], &q.query()?).await
    }

    /// `GET /api/hip3/meta`: HIP-3 markets.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn hip3_meta(&self) -> Result<Hip3Meta> {
        self.get(&["api", "hip3", "meta"], &Query::new()).await
    }

    /// `GET /api/hip3/prices`: prices of `dex:` coins.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn hip3_prices(&self) -> Result<Prices> {
        self.get(&["api", "hip3", "prices"], &Query::new()).await
    }

    /// `GET /api/bars?symbols=`: trade-derived OHLCV bars of 1 to 20 coins.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for no coin, more than 20, a bad coin or a bad
    /// query; otherwise any [`Error`].
    pub async fn bars<S: AsRef<str>>(&self, symbols: &[S], q: &BarQuery) -> Result<MultiBars> {
        if symbols.is_empty() {
            return Err(Error::invalid("bars needs at least one symbol"));
        }
        let symbols: Vec<String> = symbols.iter().map(|s| s.as_ref().to_owned()).collect();
        let mut query = vec![("symbols", coin_list(&symbols)?)];
        query.extend(q.query()?);
        self.get(&["api", "bars"], &query).await
    }

    /// `GET /api/bars/{coin}`: trade-derived OHLCV bars of one coin.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or query; otherwise any [`Error`].
    pub async fn coin_bars(&self, coin: &str, q: &BarQuery) -> Result<CoinBars> {
        check_coin(coin)?;
        self.get(&["api", "bars", coin], &q.query()?).await
    }

    /// `GET /api/universe`: every known coin with market flags.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn universe(&self) -> Result<Universe> {
        self.get(&["api", "universe"], &Query::new()).await
    }

    /// `GET /api/ticks/latest`: every mid price.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn ticks_latest(&self) -> Result<Ticks> {
        self.get(&["api", "ticks", "latest"], &Query::new()).await
    }

    // ------------------------------------------------- open interest, funding

    /// `GET /api/open_interest/{coin}?hours=`: per-minute open interest,
    /// funding and mark (`hours` 1..=48, server default 24).
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or `hours`; otherwise any [`Error`].
    pub async fn open_interest(&self, coin: &str, hours: Option<u32>) -> Result<OiSeries> {
        check_coin(coin)?;
        let q = hours
            .map(|h| hours_in("hours", h, 48).map(|h| one("hours", h.to_string())))
            .transpose()?
            .unwrap_or_default();
        self.get(&["api", "open_interest", coin], &q).await
    }

    /// `GET /api/open_interest/changes.json`: open-interest change per coin.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn open_interest_changes(&self, q: &OiChangesQuery) -> Result<OiChanges> {
        self.get(&["api", "open_interest", "changes.json"], &q.query()?)
            .await
    }

    /// `GET /api/funding.json?sort=`: funding of every coin with predictions.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn funding(&self, sort: Option<FundingSort>) -> Result<FundingList> {
        let q = sort.map(|s| one("sort", s.as_str())).unwrap_or_default();
        self.get(&["api", "funding.json"], &q).await
    }

    /// `GET /api/funding/{coin}`: funding of one coin.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin; otherwise any [`Error`].
    pub async fn funding_coin(&self, coin: &str) -> Result<FundingRow> {
        check_coin(coin)?;
        self.get(&["api", "funding", coin], &Query::new()).await
    }

    /// `GET /api/funding/history/{coin}`: Hyperliquid `fundingHistory`,
    /// unchanged, oldest first.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad coin or query; otherwise any [`Error`].
    pub async fn funding_history(
        &self,
        coin: &str,
        q: &FundingHistoryQuery,
    ) -> Result<Vec<FundingHistoryRow>> {
        check_coin(coin)?;
        self.get(&["api", "funding", "history", coin], &q.query()?)
            .await
    }

    /// `GET /api/movers.json`: top gainers and losers by one measure.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn movers(&self, q: &MoversQuery) -> Result<Movers> {
        self.get(&["api", "movers.json"], &q.query()?).await
    }

    // ---------------------------------------------------------------- wallets

    /// `GET /api/hl/clearinghouse/{address}`: raw `clearinghouseState`.
    /// `dex` is a HIP-3 dex; `None` is the main dex.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad address; otherwise any [`Error`].
    pub async fn clearinghouse(&self, address: &str, dex: Option<&str>) -> Result<Value> {
        let a = check_address(address)?.to_string();
        let q = dex_query(dex)?;
        self.get(&["api", "hl", "clearinghouse", &a], &q).await
    }

    /// `GET /api/account/{address}`: the same data as
    /// [`clearinghouse`](Self::clearinghouse) under its older path.
    ///
    /// # Errors
    /// As [`clearinghouse`](Self::clearinghouse).
    pub async fn account(&self, address: &str, dex: Option<&str>) -> Result<Value> {
        let a = check_address(address)?.to_string();
        let q = dex_query(dex)?;
        self.get(&["api", "account", &a], &q).await
    }

    /// `GET /api/hl/open_orders/{address}`: raw `frontendOpenOrders`, a JSON
    /// array, optionally of one coin.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad address or coin; otherwise any [`Error`].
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

    /// `GET /api/user/{address}/positions`: parsed account snapshot.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad address; otherwise any [`Error`].
    pub async fn user_positions(&self, address: &str) -> Result<AccountSnapshot> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "positions"], &Query::new())
            .await
    }

    /// `GET /api/user/{address}/fills`: fills of a wallet, newest first.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad address or query; otherwise any
    /// [`Error`] (`upstream_busy`, `key_upstream_quota`, `fills_window_too_large`).
    pub async fn user_fills(&self, address: &str, q: &FillsQuery) -> Result<Fills> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "fills"], &q.query()?).await
    }

    /// `GET /api/user/{address}/flow`: net buying or selling of a wallet over
    /// a window. The query must carry `minutes` or `since_ms`.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a bad address, a missing window or a bad
    /// coin; otherwise any [`Error`].
    pub async fn user_flow(&self, address: &str, q: &FlowQuery) -> Result<WalletFlow> {
        let a = check_address(address)?.to_string();
        self.get(&["api", "user", &a, "flow"], &q.query()?).await
    }

    // ------------------------------------------------------------ polymarket

    /// `GET /api/poly/whales`: large Polymarket fills, newest first.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn poly_whales(&self, q: &PolyQuery) -> Result<PolyWhales> {
        self.get(&["api", "poly", "whales"], &q.query()?).await
    }

    /// `GET /api/poly/profitable-traders`: the Polymarket leaderboard.
    ///
    /// # Errors
    /// Any [`Error`].
    pub async fn poly_profitable_traders(&self) -> Result<PolyTraders> {
        self.get(&["api", "poly", "profitable-traders"], &Query::new())
            .await
    }
}
