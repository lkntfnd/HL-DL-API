//! Contract tests: the real `hldl-server` router, filled with synthetic data
//! and served on `127.0.0.1:0`, called through every client method. A field
//! the server renames or drops fails here as a decode error.
//!
//! These bind local TCP ports; run them outside a sandbox that forbids that.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::too_many_lines)]

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{Router, routing::post};
use futures_util::StreamExt as _;
use hldl_client::{
    BarQuery, BuyersQuery, CandleQuery, ChangeKind, ChangesQuery, Client, Error, Event, Exchange,
    FillsQuery, FlowQuery, FundingHistoryQuery, FundingSort, LevelsQuery, LiquidationQuery, Market,
    MoverBy, MoversQuery, NearLiquidationQuery, OiChangesQuery, PolyQuery, PositionsQuery,
    ReconnectPolicy, Side, SignalWindow, SnapshotsQuery, Tag, Topic, TradeQuery, Window,
};
use hldl_core::{
    AccountSnapshot, Address, AssetCtx, Coin, FundingVenue, HlpStrategy, Liquidation, Millis,
    PolyTrade, PolyTrader, Position, PredictedFunding, SmartRankings, Store, StoreConfig, Trade,
    TradeSide, TraderStats, now_ms,
};
use hldl_server::{AppState, ServerConfig, auth, server::serve};
use hldl_sources::{InfoClient, SourcesConfig};
use tokio::{
    net::TcpListener,
    sync::{oneshot, watch},
    task::JoinHandle,
};

const KEY: &str = "hldl_contract_key_0123456789abcdef";
const MIN: Millis = 60_000;
const WALLET: &str = "0x00000000000000000000000000000000000000aa";

fn addr(n: u8) -> Address {
    Address([n; 20])
}

fn offline_sources(info_url: &str) -> SourcesConfig {
    SourcesConfig {
        hl_info_url: info_url.to_owned(),
        binance: false,
        bybit: false,
        okx: false,
        polymarket: false,
        ..SourcesConfig::default()
    }
}

fn config(info_url: &str) -> ServerConfig {
    ServerConfig {
        key_hashes: vec![auth::parse_hash_hex(&auth::hash_key_hex(KEY.as_bytes())).unwrap()],
        sources: SourcesConfig {
            // The proxy tests spend far more than the default per-key share.
            hl_weight_per_min: 1_200,
            whale_poll_share: 0.0,
            ..offline_sources(info_url)
        },
        upstream_share_per_key: 1.0,
        ..ServerConfig::default()
    }
}

fn ctx(coin: &str, dex: &str, mark: f64, updated: Millis) -> AssetCtx {
    AssetCtx {
        coin: Coin::from(coin),
        dex: Arc::from(dex),
        mark_px: mark,
        mid_px: Some(mark),
        oracle_px: mark,
        funding: 0.0001,
        open_interest: 1_000.0,
        open_interest_usd: 1_000.0 * mark,
        day_volume_usd: 5_000_000.0,
        prev_day_px: Some(mark * 0.95),
        max_leverage: 20,
        updated,
    }
}

fn liq(
    exchange: Exchange,
    coin: &str,
    side: Side,
    usd: f64,
    age: Millis,
    user: Option<u8>,
) -> Liquidation {
    Liquidation {
        exchange,
        coin: Coin::from(coin),
        side,
        px: 100.0,
        sz: usd / 100.0,
        notional: usd,
        time: now_ms() - age,
        user: user.map(addr),
    }
}

fn position(owner: u8, coin: &str, side: Side, notional: f64, mark: f64, liq_px: f64) -> Position {
    Position {
        address: addr(owner),
        coin: Coin::from(coin),
        side,
        size: notional / mark,
        entry_px: mark,
        mark_px: Some(mark),
        notional,
        unrealized_pnl: 10.0,
        leverage: Some(10.0),
        liquidation_px: Some(liq_px),
        updated: now_ms(),
    }
}

fn account(owner: u8, positions: Vec<Position>) -> AccountSnapshot {
    AccountSnapshot {
        address: addr(owner),
        account_value: 1_000_000.0,
        total_notional: positions.iter().map(|p| p.notional).sum(),
        positions,
        updated: now_ms(),
    }
}

fn trader(owner: u8, month: f64) -> TraderStats {
    TraderStats {
        address: addr(owner),
        display_name: Some(format!("trader{owner}")),
        account_value: 5.0e6,
        pnl_day: 1.0e5,
        pnl_week: 4.0e5,
        pnl_month: month,
        pnl_all_time: 9.0e6,
        roi_day: 0.02,
        roi_week: 0.08,
        roi_month: 0.3,
        roi_all_time: 1.8,
        volume_month: 2.0e8,
    }
}

fn hlp_strategy(btc_notional: f64) -> HlpStrategy {
    HlpStrategy {
        address: addr(90),
        name: Some("HLP Strategy A".to_owned()),
        account_value: 7.0e7,
        positions: vec![position(
            90,
            "BTC",
            Side::Long,
            btc_notional.abs(),
            100_000.0,
            50_000.0,
        )]
        .into_iter()
        .map(|mut p| {
            if btc_notional < 0.0 {
                p.side = Side::Short;
            }
            p
        })
        .collect(),
        updated: now_ms(),
    }
}

fn seed(store: &Store) {
    let now = now_ms();
    store.set_mids([
        (store.intern("BTC"), 100_000.0),
        (store.intern("ETH"), 4_000.0),
        (store.intern("xyz:TSLA"), 250.0),
    ]);
    // Open-interest history: one old sample, then the current one.
    let ctxs = |at: Millis, scale: f64| {
        vec![
            ctx("BTC", "", 100_000.0 * scale, at),
            ctx("ETH", "", 4_000.0 * scale, at),
            ctx("xyz:TSLA", "xyz", 250.0 * scale, at),
        ]
    };
    store.set_asset_ctxs(ctxs(now - 2 * 60 * MIN, 0.9));
    store.set_asset_ctxs(ctxs(now, 1.0));
    store.set_predicted_funding([PredictedFunding {
        coin: Coin::from("BTC"),
        venues: vec![FundingVenue {
            venue: Arc::from("binance"),
            rate_hourly: 0.0000125,
            rate: 0.0001,
            interval_hours: 8.0,
            next_funding_time: Some(now + 3_600_000),
        }],
        updated: now,
    }]);

    for l in [
        liq(
            Exchange::Hyperliquid,
            "BTC",
            Side::Long,
            1_000.0,
            3 * 24 * 60 * MIN,
            None,
        ),
        liq(
            Exchange::Okx,
            "ETH",
            Side::Long,
            5_000.0,
            20 * 60 * MIN,
            None,
        ),
        liq(
            Exchange::Bybit,
            "BTC",
            Side::Long,
            10_000.0,
            100 * MIN,
            None,
        ),
        liq(
            Exchange::Hyperliquid,
            "ETH",
            Side::Short,
            50_000.0,
            30 * MIN,
            None,
        ),
        liq(
            Exchange::Binance,
            "BTC",
            Side::Short,
            200_000.0,
            3 * MIN,
            None,
        ),
        liq(
            Exchange::Hyperliquid,
            "BTC",
            Side::Long,
            100_000.0,
            2 * MIN,
            Some(10),
        ),
    ] {
        store.ingest_liquidation(l);
    }

    for (i, (notional, buyer, seller)) in [(30_000.0, 1u8, 2u8), (150_000.0, 3, 4), (500.0, 5, 6)]
        .into_iter()
        .enumerate()
    {
        store.ingest_trade(Trade {
            coin: store.intern("BTC"),
            side: TradeSide::Buy,
            px: 100_000.0,
            sz: notional / 100_000.0,
            notional,
            time: now - 1_000 * (3 - i64::try_from(i).unwrap()),
            tid: 1 + u64::try_from(i).unwrap(),
            hash: None,
            buyer: Some(addr(buyer)),
            seller: Some(addr(seller)),
        });
    }
    let mut labels = std::collections::HashMap::new();
    labels.insert(addr(1), Arc::from("Desk One"));
    store.set_labels(labels);

    // Smart money: wallets 10 (smart) and 11 (dumb) are ranked and tracked.
    store.set_smart_rankings(SmartRankings {
        smart: vec![trader(10, 1.5e6)],
        dumb: vec![trader(11, -1.5e6)],
        updated: now,
    });
    store.upsert_account(account(
        10,
        vec![position(
            10,
            "BTC",
            Side::Long,
            100_000.0,
            100_000.0,
            80_000.0,
        )],
    ));
    store.upsert_account(account(
        11,
        vec![position(
            11,
            "BTC",
            Side::Long,
            250_000.0,
            100_000.0,
            98_000.0,
        )],
    ));
    // An old sample, then bigger smart positions and a closed dumb one.
    store.minute_tick(now - 15 * MIN);
    store.upsert_account(account(
        10,
        vec![
            position(10, "BTC", Side::Long, 500_000.0, 100_000.0, 80_000.0),
            position(10, "ETH", Side::Short, 400_000.0, 4_000.0, 4_100.0),
        ],
    ));
    store.upsert_account(account(11, vec![]));

    // HLP: net long, then net short a minute later: one flip.
    store.upsert_hlp_strategy(hlp_strategy(2_000_000.0));
    store.minute_tick(now - 3 * MIN);
    store.upsert_hlp_strategy(hlp_strategy(-3_000_000.0));
    store.minute_tick(now - 2 * MIN);

    store.ingest_poly_trade(PolyTrade {
        wallet: Arc::from("0xpoly"),
        name: Some(Arc::from("trader")),
        market: Arc::from("Will it rain?"),
        slug: Some(Arc::from("will-it-rain")),
        outcome: Arc::from("Yes"),
        side: TradeSide::Buy,
        price: 0.5,
        size: 10_000.0,
        usd: 5_000.0,
        time: now - 1_000,
        tx: Arc::from("0xtx"),
    });
    store.set_poly_leaders(vec![PolyTrader {
        wallet: Arc::from("0xleader"),
        name: Some(Arc::from("leader")),
        pnl: 1_000_000.0,
        volume: 5_000_000.0,
        rank: 1,
    }]);
}

/// A running server over a seeded store.
struct Server {
    store: Arc<Store>,
    addr: SocketAddr,
    stop: Option<oneshot::Sender<()>>,
    streams: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl Server {
    async fn start(cfg: ServerConfig, store: Arc<Store>, bind: &str) -> Self {
        let info = Arc::new(InfoClient::new(&cfg.sources).unwrap());
        let (streams, rx) = watch::channel(false);
        let state = AppState::new(cfg, Arc::clone(&store), info, rx);
        let router: Router = hldl_server::router(state);
        let listener = TcpListener::bind(bind).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            serve(listener, router, 1024, async {
                let _ = stopped.await;
            })
            .await;
        });
        Self {
            store,
            addr,
            stop: Some(stop),
            streams,
            task,
        }
    }

    async fn seeded(info_url: &str) -> Self {
        let store = Arc::new(Store::new(StoreConfig::default()));
        seed(&store);
        Self::start(config(info_url), store, "127.0.0.1:0").await
    }

    fn client(&self) -> Client {
        Client::new(format!("http://{}", self.addr), KEY).unwrap()
    }

    /// Ends open streams, stops accepting and waits for the serve loop.
    async fn stop(mut self) -> Arc<Store> {
        let _ = self.streams.send(true);
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        tokio::time::timeout(Duration::from_secs(15), &mut self.task)
            .await
            .expect("server did not stop")
            .unwrap();
        Arc::clone(&self.store)
    }
}

/// A mock Hyperliquid info endpoint answering by request `type`.
async fn mock_upstream() -> String {
    let app = Router::new().route(
        "/info",
        post(|body: String| async move {
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            let now = now_ms();
            let out = match v["type"].as_str().unwrap_or_default() {
                "l2Book" => serde_json::json!({
                    "coin": "BTC", "time": now,
                    "levels": [
                        [{"px": "99999.0", "sz": "1.2", "n": 3}, {"px": "99998.0", "sz": "2.0", "n": 1}],
                        [{"px": "100001.0", "sz": "0.8", "n": 2}]
                    ]
                }),
                "candleSnapshot" => serde_json::json!([
                    {"t": now - 3_600_000, "T": now - 1, "s": "BTC", "i": "1h", "o": "99800.0",
                     "c": "100000.0", "h": "100200.0", "l": "99700.0", "v": "812.5", "n": 10234}
                ]),
                "fundingHistory" => serde_json::json!([
                    {"coin": "BTC", "fundingRate": "0.0000125", "premium": "0.0001", "time": now - 3_600_000}
                ]),
                "clearinghouseState" => serde_json::json!({
                    "marginSummary": {"accountValue": "32697.51", "totalNtlPos": "11260.83",
                                      "totalRawUsd": "28447.58", "totalMarginUsed": "893.32"},
                    "withdrawable": "29157.25",
                    "assetPositions": [{"type": "oneWay", "position": {
                        "coin": "BTC", "szi": "0.2564", "leverage": {"type": "cross", "value": 40},
                        "entryPx": "43740.8", "positionValue": "11260.83", "unrealizedPnl": "45.68",
                        "liquidationPx": "40000.0", "marginUsed": "281.5", "maxLeverage": 40}}],
                    "time": now
                }),
                "frontendOpenOrders" => serde_json::json!([
                    {"coin": "BTC", "limitPx": "99000.0", "oid": 1, "side": "B", "sz": "0.1",
                     "timestamp": now},
                    {"coin": "ETH", "limitPx": "3900.0", "oid": 2, "side": "A", "sz": "1.0",
                     "timestamp": now}
                ]),
                "userFillsByTime" => serde_json::json!([
                    {"coin": "BTC", "px": "100000.0", "sz": "0.25", "side": "A", "time": now - 20_000,
                     "startPosition": "0.25", "dir": "Close Long", "closedPnl": "120.5",
                     "hash": "0xabc", "oid": 5, "crossed": true, "fee": "6.25", "tid": 123},
                    {"coin": "ETH", "px": "4000.0", "sz": "2.0", "side": "B", "time": now - 10_000,
                     "startPosition": "0.0", "dir": "Open Long", "closedPnl": "0.0",
                     "hash": "0xdef", "oid": 6, "crossed": false, "fee": "1.0", "tid": 124}
                ]),
                other => panic!("unexpected upstream request {other}"),
            };
            ([("content-type", "application/json")], out.to_string())
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/info")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

#[tokio::test(flavor = "multi_thread")]
async fn health_status_and_errors() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let h = c.health().await.unwrap();
    assert!(h.status == "ok" || h.status == "degraded");
    assert!(h.uptime_secs >= 0);
    // No key needed for the public routes.
    let anon = Client::builder(format!("http://{}", s.addr))
        .build()
        .unwrap();
    assert_eq!(anon.health().await.unwrap().status, h.status);
    let ph = anon.poly_health().await.unwrap();
    assert_eq!(ph.status, "disabled");

    let st = c.status().await.unwrap();
    assert!(!st.version.is_empty());
    assert!(st.hl_budget_per_min > 0);
    assert_eq!(st.open_streams, 0);

    // Alerts are off in this setup; the spec is public and parses.
    let rules = c.alert_rules().await.unwrap();
    assert_eq!(rules["enabled"], false);
    assert_eq!(c.alerts_recent(10).await.unwrap()["enabled"], false);
    assert_eq!(c.alert_stats().await.unwrap()["enabled"], false);
    assert!(
        c.alerts_recent(0)
            .await
            .unwrap_err()
            .to_string()
            .contains("limit")
    );
    let spec = anon.openapi().await.unwrap();
    assert_eq!(spec["openapi"], "3.1.0");
    // A body past the client's limit fails cleanly; the limit is per client.
    let small = Client::builder(format!("http://{}", s.addr))
        .max_response_bytes(64 << 10)
        .build()
        .unwrap();
    match small.openapi().await {
        Err(Error::TooLarge { endpoint, limit }) => {
            assert_eq!((endpoint.as_str(), limit), ("/api/openapi.json", 64 << 10));
        }
        other => panic!("expected TooLarge, got {other:?}"),
    }
    assert_eq!(small.health().await.unwrap().status, h.status);

    // Wrong key, no key, unknown coin, metrics off.
    let bad = Client::new(format!("http://{}", s.addr), "hldl_wrong_key_value").unwrap();
    let e = bad.status().await.unwrap_err();
    assert_eq!((e.status(), e.code()), (Some(401), Some("invalid_api_key")));
    let e = anon.status().await.unwrap_err();
    assert_eq!(e.code(), Some("missing_api_key"));
    let e = c.price("NOPE").await.unwrap_err();
    assert_eq!((e.status(), e.code()), (Some(404), Some("unknown_coin")));
    assert!(e.to_string().contains("unknown_coin"));
    let e = c.metrics().await.unwrap_err();
    assert_eq!(e.code(), Some("not_found"));
    assert!(!e.is_retryable());

    // Client-side validation never reaches the server.
    assert!(matches!(
        c.price("bad coin").await,
        Err(Error::InvalidInput(_))
    ));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn public_rate_limit_reports_retry_after() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = Client::builder(format!("http://{}", s.addr))
        .build()
        .unwrap();
    let mut limited = None;
    for _ in 0..200 {
        match c.health().await {
            Ok(_) => {}
            Err(e) => {
                limited = Some(e);
                break;
            }
        }
    }
    let e = limited.expect("the public limit was never reached");
    assert_eq!((e.status(), e.code()), (Some(429), Some("rate_limited")));
    assert!(e.retry_after().is_some_and(|d| d >= Duration::from_secs(1)));
    assert!(e.is_retryable());
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn liquidations() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();
    let none = LiquidationQuery::default();

    let hl = c.liquidations(Window::H1, &none).await.unwrap();
    assert_eq!(hl.window, "1h");
    assert_eq!(hl.exchange, "hyperliquid");
    assert_eq!(hl.count, 2);
    assert!(close(hl.total_usd, 150_000.0));
    assert!(close(hl.long_usd, 100_000.0) && close(hl.short_usd, 50_000.0));
    assert_eq!((hl.long_count, hl.short_count), (1, 1));
    assert!(!hl.truncated);
    assert_eq!(hl.data.len(), 2);
    let newest = &hl.data[0];
    assert_eq!(&*newest.liquidation.coin, "BTC");
    assert_eq!(newest.liquidation.user, Some(addr(10)));
    assert!(newest.tags.names().contains(&"smart"));
    assert!(hl.data[1].liquidation.user.is_none());

    let all = c.all_liquidations(Window::H1, &none).await.unwrap();
    assert_eq!((all.exchange.as_str(), all.count), ("all", 3));
    assert_eq!(
        c.binance_liquidations(Window::H1, &none)
            .await
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        c.bybit_liquidations(Window::H4, &none).await.unwrap().count,
        1
    );
    assert_eq!(
        c.okx_liquidations(Window::D2, &none).await.unwrap().count,
        1
    );

    let filtered = c
        .all_liquidations(
            Window::H24,
            &LiquidationQuery::default()
                .coin("ETH")
                .min_usd(10_000.0)
                .limit(1),
        )
        .await
        .unwrap();
    assert_eq!(filtered.count, 1);
    assert_eq!(&*filtered.data[0].liquidation.coin, "ETH");
    let truncated = c
        .all_liquidations(Window::H24, &LiquidationQuery::default().limit(1))
        .await
        .unwrap();
    assert!(truncated.truncated && truncated.data.len() == 1 && truncated.count > 1);
    let e = c
        .liquidations(Window::H24, &LiquidationQuery::default().coin("NOPE"))
        .await
        .unwrap_err();
    assert_eq!(e.code(), Some("unknown_coin"));

    // A window outside the set fails before the request.
    assert!(matches!(
        c.liquidations(Window::M5, &none).await,
        Err(Error::InvalidInput(_))
    ));

    let stats = c.liquidation_stats().await.unwrap();
    assert_eq!(stats.exchange, "hyperliquid");
    assert_eq!(
        stats.windows.keys().collect::<Vec<_>>(),
        ["10m", "1h", "4h", "12h", "24h", "2d", "7d"]
    );
    let w = stats.windows.get("1h").unwrap();
    assert_eq!(w.totals.count, 2);
    assert_eq!(w.by_exchange.keys().collect::<Vec<_>>(), ["hyperliquid"]);
    assert_eq!(w.top_coins[0].coin, "BTC");
    let all_stats = c.all_liquidation_stats().await.unwrap();
    assert_eq!(all_stats.exchange, "all");
    let w = all_stats.windows.get("1h").unwrap();
    assert_eq!(w.totals.count, 3);
    assert!(w.by_exchange.get("binance").is_some());

    let totals = c.liquidation_totals().await.unwrap();
    assert_eq!(
        totals.windows.keys().collect::<Vec<_>>(),
        ["5m", "15m", "1h", "2h", "3h", "4h"]
    );
    let t = totals.windows.get("15m").unwrap();
    assert_eq!(t.totals.count, 2);
    assert!(close(t.totals.total_usd, 300_000.0));
    assert!(close(
        t.by_exchange.get("binance").unwrap().short_usd,
        200_000.0
    ));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn trades_whales_buyers() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let trades = c.trades(&TradeQuery::default().coin("BTC")).await.unwrap();
    assert_eq!(trades.count, 3);
    assert_eq!(trades.data.len(), 3);
    let big = c.trades(&TradeQuery::default().limit(1)).await.unwrap();
    assert_eq!(big.data.len(), 1);

    let whales = c.whales(&TradeQuery::default()).await.unwrap();
    assert_eq!(whales.count, 2);
    let w = whales.data.iter().find(|t| t.trade.tid == 1).unwrap();
    assert_eq!(w.buyer_label.as_deref(), Some("Desk One"));
    assert!(w.buyer_tags.unwrap().names().contains(&"whale"));
    assert_eq!(w.trade.buyer, Some(addr(1)));

    let large = c.large_trades(&TradeQuery::default()).await.unwrap();
    assert_eq!(large.count, 1);
    assert_eq!(large.data[0].trade.tid, 2);

    let addrs = c.whale_addresses().await.unwrap();
    // The four counterparties of the whale trades plus the two ranked wallets.
    assert_eq!(addrs.len(), 6);
    for n in 1..=4 {
        assert!(addrs.contains(&addr(n).to_string()));
    }
    assert!(addrs.iter().all(|a| a.parse::<Address>().is_ok()));
    // Highest volume first: the 150k trade's counterparties.
    assert!(addrs[0] == addr(3).to_string() || addrs[0] == addr(4).to_string());

    let wallets = c.whale_wallets().await.unwrap();
    assert_eq!(wallets.count, wallets.data.len());
    assert_eq!(wallets.data.len(), 6);
    let first = &wallets.data[0];
    assert!(first.info.volume_usd >= wallets.data.last().unwrap().info.volume_usd);
    let desk = wallets
        .data
        .iter()
        .find(|w| w.info.address == addr(1))
        .unwrap();
    assert_eq!(desk.label.as_deref(), Some("Desk One"));
    assert!(desk.info.tags.names().contains(&"whale"));

    let buyers = c.buyers(&BuyersQuery::default().coin("BTC")).await.unwrap();
    assert_eq!(buyers.coins.as_deref(), Some(&["BTC".to_owned()][..]));
    assert_eq!(buyers.count, 2);
    assert!(close(buyers.total_usd, 180_000.0));
    assert!(!buyers.truncated);
    assert_eq!(buyers.by_buyer[0].address, addr(3));
    assert!(close(buyers.by_buyer[0].buy_usd, 150_000.0));
    assert_eq!(buyers.data.len(), 2);
    let small = c
        .buyers(&BuyersQuery::default().min_usd(100.0).limit(1))
        .await
        .unwrap();
    assert!(small.truncated);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn order_flow() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let flow = c.orderflow().await.unwrap();
    assert_eq!(
        flow.windows.keys().collect::<Vec<_>>(),
        ["5m", "15m", "1h", "4h", "24h"]
    );
    let h1 = flow.windows.get("1h").unwrap();
    assert_eq!(h1.window, "1h");
    assert_eq!(&*h1.total.coin, "ALL");
    assert!(close(h1.total.buy_usd, 180_500.0));
    assert!(close(h1.total.imbalance, 1.0));
    assert_eq!(&*h1.coins[0].coin, "BTC");

    let one = c.imbalance(Window::H1).await.unwrap();
    assert_eq!(one.window, "1h");
    assert_eq!(one.total.buy_count, 3);
    assert!(matches!(
        c.imbalance(Window::H2).await,
        Err(Error::InvalidInput(_))
    ));

    let cvd = c.cvd("BTC", Some(Window::H1)).await.unwrap();
    assert_eq!((cvd.coin.as_str(), cvd.window.as_str()), ("BTC", "1h"));
    assert!(!cvd.points.is_empty());
    let last = cvd.points.last().unwrap();
    assert!(close(last.cvd, 180_500.0));
    assert_eq!(c.cvd("BTC", None).await.unwrap().window, "1h");
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn positions_and_levels() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let top = c
        .positions(&PositionsQuery::default().coin("BTC"))
        .await
        .unwrap();
    assert_eq!(top.coin.as_deref(), Some("BTC"));
    assert_eq!(top.market, "all");
    assert_eq!(top.longs.len(), 1);
    assert_eq!(top.longs[0].item.address, addr(10));
    assert_eq!(top.longs[0].item.side, Side::Long);
    assert!(close(top.longs[0].item.notional, 500_000.0));
    assert!(top.longs[0].tags.names().contains(&"smart"));
    assert!(top.shorts.is_empty());
    let hip3 = c
        .positions(&PositionsQuery::default().market(Market::Hip3))
        .await
        .unwrap();
    assert_eq!(hip3.market, "hip3");
    assert!(hip3.longs.is_empty() && hip3.shorts.is_empty());

    let all = c.positions_all(Some(Market::Crypto)).await.unwrap();
    assert_eq!(all.market, "crypto");
    assert_eq!(all.coins.keys().collect::<Vec<_>>(), ["BTC", "ETH"]);
    assert_eq!(all.coins.get("ETH").unwrap().shorts.len(), 1);
    assert_eq!(c.positions_all(None).await.unwrap().market, "all");

    let near = c
        .near_liquidation(&NearLiquidationQuery::default().max_distance_pct(5.0))
        .await
        .unwrap();
    assert!(close(near.max_distance_pct, 5.0));
    assert_eq!(near.count, near.data.len());
    let eth = near
        .data
        .iter()
        .find(|p| &*p.position.item.coin == "ETH")
        .expect("ETH short is 2.5% from liquidation");
    assert!(close(eth.distance_to_liq_pct.unwrap(), 2.5));
    assert_eq!(eth.position.item.liquidation_px, Some(4_100.0));

    let changes = c.position_changes(&ChangesQuery::default()).await.unwrap();
    assert_eq!(changes.hours, 24);
    // A wallet's first snapshot is a baseline, not a change.
    assert_eq!(changes.count, 3);
    assert!(!changes.truncated);
    assert!(
        changes
            .data
            .iter()
            .any(|d| d.item.kind == ChangeKind::Opened)
    );
    assert!(
        changes
            .data
            .iter()
            .any(|d| d.item.kind == ChangeKind::Closed)
    );
    let closed = c
        .position_changes(
            &ChangesQuery::default()
                .kind(ChangeKind::Closed)
                .tag(Tag::Dumb)
                .coin("BTC")
                .hours(1)
                .min_usd(1.0)
                .limit(10),
        )
        .await
        .unwrap();
    assert_eq!(closed.count, 1);
    assert_eq!(closed.data[0].item.address, addr(11));
    assert!(closed.data[0].tags.names().contains(&"dumb"));

    let snaps = c
        .position_snapshots(
            &SnapshotsQuery::default()
                .symbol("BTC")
                .side(Side::Long)
                .hours(24),
        )
        .await
        .unwrap();
    assert_eq!(snaps.symbol.as_deref(), Some("BTC"));
    assert_eq!(snaps.count, snaps.data.len());
    let all_snaps = c
        .position_snapshots(&SnapshotsQuery::default())
        .await
        .unwrap();
    assert_eq!(all_snaps.hours, 24);
    assert!(
        all_snaps.data.iter().all(|d| d.item.distance_pct <= 15.0),
        "{:?}",
        all_snaps.data
    );

    let levels = c
        .liquidation_levels("BTC", &LevelsQuery::default().band_pct(1.0).range_pct(30.0))
        .await
        .unwrap();
    assert_eq!(levels.coin, "BTC");
    assert!(close(levels.mark_px, 100_000.0));
    assert!(close(levels.band_pct, 1.0) && close(levels.range_pct, 30.0));
    assert!(close(levels.total_long_usd, 500_000.0));
    assert_eq!(levels.positions, 1);
    assert_eq!(levels.levels.len(), 1);
    assert!(levels.levels[0].price_low <= 80_000.0 && levels.levels[0].price_high >= 80_000.0);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hlp() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let pos = c.hlp_positions(false).await.unwrap();
    let summary = pos.summary.expect("a vault was stored");
    assert_eq!(summary.strategies, 1);
    assert!(close(summary.net_delta_usd, -3_000_000.0));
    assert_eq!(pos.combined.len(), 1);
    assert_eq!(&*pos.combined[0].coin, "BTC");
    assert!(pos.strategies.is_none());
    let with = c.hlp_positions(true).await.unwrap();
    let strategies = with.strategies.unwrap();
    assert_eq!(strategies[0].item.name.as_deref(), Some("HLP Strategy A"));
    assert_eq!(strategies[0].item.positions.len(), 1);

    let deltas = c.hlp_deltas(Some(6)).await.unwrap();
    assert_eq!(deltas.hours, 6);
    assert_eq!(deltas.count, 2);
    assert!(close(deltas.points[0].net_delta_usd, 2_000_000.0));
    assert!(close(deltas.points[1].net_delta_usd, -3_000_000.0));
    assert_eq!(&*deltas.points[1].coins[0].0, "BTC");
    assert_eq!(c.hlp_deltas(None).await.unwrap().hours, 24);
    assert!(matches!(
        c.hlp_deltas(Some(0)).await,
        Err(Error::InvalidInput(_))
    ));

    let flips = c.hlp_flips(Some(10)).await.unwrap();
    assert_eq!(flips.count, 1);
    assert!(close(flips.data[0].from_delta_usd, 2_000_000.0));
    assert!(close(flips.data[0].to_delta_usd, -3_000_000.0));
    assert_eq!(flips.data[0].btc_px, Some(100_000.0));

    let sentiment = c.hlp_sentiment(Some(24)).await.unwrap();
    assert_eq!(sentiment.hours, 24);
    let v = sentiment.sentiment.expect("a vault was stored");
    assert!(close(v.net_delta_usd, -3_000_000.0));
    assert_eq!(v.samples, 2);
    assert_eq!(v.signal, "neutral", "fewer than 30 samples give z = 0");

    let status = c.hlp_liquidators_status().await.unwrap();
    assert!(status.last_liquidation.is_some());
    assert_eq!(status.windows.keys().collect::<Vec<_>>(), ["1h", "24h"]);
    assert_eq!(status.windows.get("1h").unwrap().count, 2);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn smart_money() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let r = c.smart_rankings().await.unwrap();
    assert_eq!(r.smart.len(), 1);
    assert_eq!(r.smart[0].item.address, addr(10));
    assert_eq!(r.smart[0].item.display_name.as_deref(), Some("trader10"));
    assert!(r.smart[0].tags.names().contains(&"smart"));
    assert_eq!(r.dumb[0].item.address, addr(11));
    assert!(r.rankings_updated > 0);

    let lb = c.smart_leaderboard(Some(5)).await.unwrap();
    assert_eq!(lb.count, 1);
    let row = &lb.data[0];
    assert_eq!(row.rank, 1);
    assert_eq!(row.stats.item.address, addr(10));
    assert!(row.positions.tracked);
    assert_eq!(row.positions.count, 2);
    assert!(close(row.positions.long_usd, 500_000.0));
    assert!(close(row.positions.net_usd, 100_000.0));
    assert_eq!(row.positions.top[0].coin, "BTC");
    assert_eq!(row.positions.top[0].side, Side::Long);

    for w in [SignalWindow::M10, SignalWindow::H1, SignalWindow::H24] {
        let sig = c.smart_signals(w).await.unwrap();
        assert_eq!(sig.window, w.as_str());
        assert_eq!(sig.count, sig.data.len());
    }
    let sig = c.smart_signals(SignalWindow::M10).await.unwrap();
    let btc = sig
        .data
        .iter()
        .find(|d| d.coin == "BTC")
        .expect("BTC signal");
    assert!(close(btc.smart_net_usd, 500_000.0));
    assert!(close(btc.smart_net_change_usd, 400_000.0));
    assert!(["accumulating", "distributing", "mixed"].contains(&btc.signal.as_str()));
    assert_eq!(btc.smart_long_wallets, 1);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn market_data() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let prices = c.prices().await.unwrap();
    assert_eq!(prices.count, 3);
    assert_eq!(
        prices.data.keys().collect::<Vec<_>>(),
        ["BTC", "ETH", "xyz:TSLA"]
    );
    let btc = prices.data.get("BTC").unwrap();
    assert_eq!(btc.mid, Some(100_000.0));
    assert_eq!(btc.max_leverage, Some(20));
    assert_eq!(btc.dex.as_deref(), Some(""));

    let p = c.price("BTC").await.unwrap();
    assert_eq!(p.coin, "BTC");
    assert_eq!(p.row.mark, Some(100_000.0));
    assert!(p.updated_at > 0);
    let tsla = c.price("xyz:TSLA").await.unwrap();
    assert_eq!(tsla.row.dex.as_deref(), Some("xyz"));
    // Lower-case lookups resolve on the server.
    assert_eq!(c.price("btc").await.unwrap().coin, "BTC");

    let meta = c.hip3_meta().await.unwrap();
    assert_eq!(meta.total_symbols, 1);
    assert_eq!(meta.dexes, ["xyz"]);
    assert_eq!(meta.dex_summary.get("xyz"), Some(&1));
    assert_eq!(&*meta.symbols[0].coin, "xyz:TSLA");
    let hp = c.hip3_prices().await.unwrap();
    assert_eq!(hp.data.keys().collect::<Vec<_>>(), ["xyz:TSLA"]);

    let uni = c.universe().await.unwrap();
    assert_eq!(uni.count, 3);
    let u = uni.data.get("BTC").unwrap();
    assert!(u.has_bars && u.has_oi_history);
    assert!(close(
        u.change_24h_pct.unwrap(),
        100.0 / 95.0 * 100.0 - 100.0
    ));
    assert!(!uni.data.get("ETH").unwrap().has_bars);

    let ticks = c.ticks_latest().await.unwrap();
    assert_eq!(ticks.count, 3);
    assert_eq!(ticks.mids.get("ETH"), Some(&4_000.0));
    assert!(ticks.time > 0);

    let bars = c
        .bars(
            &["BTC", "ETH"],
            &BarQuery::default().interval("1m").limit(10),
        )
        .await
        .unwrap();
    assert_eq!(bars.interval, "1m");
    assert_eq!(bars.data.keys().collect::<Vec<_>>(), ["BTC", "ETH"]);
    let btc_bars = bars.data.get("BTC").unwrap();
    assert!(!btc_bars.is_empty());
    assert_eq!(btc_bars.iter().map(|b| b.trades).sum::<u32>(), 3);
    assert!(bars.data.get("ETH").unwrap().is_empty());
    assert!(matches!(
        c.bars::<&str>(&[], &BarQuery::default()).await,
        Err(Error::InvalidInput(_))
    ));

    let one = c
        .coin_bars("BTC", &BarQuery::default().interval("1h"))
        .await
        .unwrap();
    assert_eq!(one.coin, "BTC");
    assert_eq!(one.count, one.data.len());
    assert!(close(
        one.data.iter().map(|b| b.volume_usd).sum::<f64>(),
        180_500.0
    ));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn derivatives() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();

    let oi = c.open_interest("BTC", Some(3)).await.unwrap();
    assert_eq!((oi.coin.as_str(), oi.hours), ("BTC", 3));
    assert_eq!(oi.count, 2);
    assert!(oi.points[0].time < oi.points[1].time);
    assert!(close(oi.points[1].open_interest_usd, 1_000.0 * 100_000.0));
    assert!(matches!(
        c.open_interest("BTC", Some(49)).await,
        Err(Error::InvalidInput(_))
    ));

    let ch = c
        .open_interest_changes(&OiChangesQuery::default().window(Window::H1).limit(5))
        .await
        .unwrap();
    assert_eq!(ch.window, "1h");
    assert_eq!(ch.count, ch.data.len());
    let btc = ch
        .data
        .iter()
        .find(|d| &*d.coin == "BTC")
        .expect("BTC change");
    assert!(btc.change_usd > 0.0 && btc.change_pct > 0.0);

    let f = c.funding(Some(FundingSort::Abs)).await.unwrap();
    assert_eq!(f.sort, "abs");
    assert_eq!(f.count, 3);
    let row = f.data.iter().find(|r| r.coin == "BTC").unwrap();
    assert!(close(row.funding_hourly.unwrap(), 0.0001));
    assert!(close(
        row.funding_annualized_pct.unwrap(),
        0.0001 * 8760.0 * 100.0
    ));
    assert_eq!(row.predicted.len(), 1);
    assert_eq!(&*row.predicted[0].venue, "binance");
    assert!(row.predicted_updated.is_some());
    let one = c.funding_coin("BTC").await.unwrap();
    assert_eq!(one.coin, "BTC");
    assert_eq!(one.predicted.len(), 1);
    assert_eq!(c.funding(None).await.unwrap().sort, "rate");

    let m = c
        .movers(
            &MoversQuery::default()
                .by(MoverBy::Volume)
                .window(Window::H24)
                .limit(5),
        )
        .await
        .unwrap();
    assert_eq!((m.by.as_str(), m.window.as_str()), ("volume", "24h"));
    assert!(!m.gainers.is_empty());
    let funding = c
        .movers(&MoversQuery::default().by(MoverBy::Funding))
        .await
        .unwrap();
    assert_eq!(funding.by, "funding");
    let change = c.movers(&MoversQuery::default()).await.unwrap();
    assert_eq!(change.by, "change");
    assert!(change.gainers.iter().all(|r| r.value > 0.0));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn upstream_proxy_endpoints() {
    let url = mock_upstream().await;
    let s = Server::seeded(&url).await;
    let c = s.client();

    let book = c.orderbook("BTC").await.unwrap();
    assert_eq!(book.coin, "BTC");
    assert_eq!(book.bids().len(), 2);
    assert_eq!(book.bids()[0].px, "99999.0");
    assert_eq!(book.asks()[0].n, 2);

    let candles = c
        .candles("BTC", &CandleQuery::default().interval("1h"))
        .await
        .unwrap();
    assert_eq!(candles.len(), 1);
    assert_eq!(
        (candles[0].s.as_str(), candles[0].i.as_str()),
        ("BTC", "1h")
    );
    assert_eq!(candles[0].n, 10_234);
    assert!(candles[0].close_time > candles[0].t);

    let history = c
        .funding_history("BTC", &FundingHistoryQuery::default())
        .await
        .unwrap();
    assert_eq!(history[0].funding_rate, "0.0000125");

    let ch = c.clearinghouse(WALLET, None).await.unwrap();
    assert_eq!(ch["assetPositions"][0]["position"]["coin"], "BTC");
    assert_eq!(c.account(WALLET, None).await.unwrap(), ch);
    assert!(matches!(
        c.clearinghouse("0x1234", None).await,
        Err(Error::InvalidInput(_))
    ));
    let e = c.clearinghouse(WALLET, Some("nodex")).await.unwrap_err();
    assert_eq!(e.code(), Some("unknown_dex"));

    let orders = c.open_orders(WALLET, None, None).await.unwrap();
    assert_eq!(orders.as_array().unwrap().len(), 2);
    let eth = c.open_orders(WALLET, Some("ETH"), None).await.unwrap();
    assert_eq!(eth.as_array().unwrap().len(), 1);
    assert_eq!(eth[0]["coin"], "ETH");

    let snap = c.user_positions(WALLET).await.unwrap();
    assert_eq!(snap.address, WALLET.parse::<Address>().unwrap());
    assert!(close(snap.account_value, 32_697.51));
    assert_eq!(snap.positions.len(), 1);
    assert_eq!(snap.positions[0].side, Side::Long);
    assert_eq!(snap.positions[0].liquidation_px, Some(40_000.0));

    let fills = c
        .user_fills(WALLET, &FillsQuery::default().minutes(60).limit(10))
        .await
        .unwrap();
    assert_eq!(fills.order, "newest_first");
    assert_eq!(fills.count, 2);
    assert!(!fills.truncated);
    assert_eq!(fills.fills[0].coin, "ETH");
    assert_eq!(fills.fills[0].side, TradeSide::Buy);
    assert_eq!(fills.fills[1].dir, "Close Long");
    assert!(close(fills.fills[1].closed_pnl, 120.5));
    assert!(close(fills.page_summary.total_pnl, 120.5));
    assert!(close(fills.page_summary.total_volume, 25_000.0 + 8_000.0));
    assert_eq!(fills.newest_ms, Some(fills.fills[0].time));
    assert_eq!(fills.oldest_ms, Some(fills.fills[1].time));

    let flow = c
        .user_flow(WALLET, &FlowQuery::minutes_window(60))
        .await
        .unwrap();
    assert_eq!(flow.count, 2);
    assert!(close(flow.bought_usd, 8_000.0) && close(flow.sold_usd, 25_000.0));
    assert!(close(flow.net_usd, -17_000.0));
    let coins = flow.coins.as_ref().unwrap();
    assert!(close(coins["BTC"].net_sz, -0.25));
    assert!(flow.bought_sz.is_none());
    let one = c
        .user_flow(WALLET, &FlowQuery::minutes_window(60).coin("ETH"))
        .await
        .unwrap();
    assert_eq!(one.coin.as_deref(), Some("ETH"));
    assert_eq!(one.net_sz, Some(2.0));
    assert!(one.coins.is_none());
    assert!(matches!(
        c.user_flow(WALLET, &FlowQuery::default()).await,
        Err(Error::InvalidInput(_))
    ));
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn polymarket() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();
    let w = c
        .poly_whales(&PolyQuery::default().min_usd(1_000.0).limit(10))
        .await
        .unwrap();
    assert_eq!(w.count, 1);
    assert!(close(w.min_usd, 1_000.0));
    assert_eq!(w.data[0].market.as_ref(), "Will it rain?");
    assert_eq!(w.data[0].side, TradeSide::Buy);
    assert!(close(w.data[0].usd, 5_000.0));
    assert_eq!(
        c.poly_whales(&PolyQuery::default().min_usd(10_000.0))
            .await
            .unwrap()
            .count,
        0
    );
    let t = c.poly_profitable_traders().await.unwrap();
    assert_eq!(t.count, 1);
    assert_eq!(t.data[0].rank, 1);
    assert_eq!(t.data[0].wallet.as_ref(), "0xleader");
    s.stop().await;
}

async fn next_matching<F: Fn(&Event) -> bool>(
    stream: &mut hldl_client::EventStream,
    pred: F,
) -> Event {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match stream.next().await {
                Some(Ok(e)) if pred(&e) => return e,
                Some(Ok(_)) => {}
                Some(Err(e)) => panic!("stream error: {e}"),
                None => panic!("stream ended"),
            }
        }
    })
    .await
    .expect("no matching event within 10 s")
}

/// Pushes `make()` into the store every 100 ms until aborted.
fn publish_loop(store: Arc<Store>, make: impl Fn(&Store) + Send + 'static) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            make(&store);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn live_stream_events() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let c = s.client();
    let mut stream = c.stream(&[
        Topic::Liquidations,
        Topic::Whales,
        Topic::LargeTrades,
        Topic::Poly,
        Topic::Positions,
        Topic::Hlp,
        Topic::Mids,
    ]);

    // Mids: the first snapshot carries every coin and comes without a trigger.
    let mids = next_matching(&mut stream, |e| matches!(e, Event::Mids(_))).await;
    let Event::Mids(batch) = mids else {
        unreachable!()
    };
    assert_eq!(batch.mids.get("BTC"), Some(&100_000.0));

    let publisher = publish_loop(Arc::clone(&s.store), |store| {
        store.ingest_liquidation(liq(
            Exchange::Binance,
            "BTC",
            Side::Short,
            200_000.0,
            0,
            None,
        ));
        store.ingest_trade(Trade {
            coin: store.intern("BTC"),
            side: TradeSide::Sell,
            px: 100_000.0,
            sz: 2.0,
            notional: 200_000.0,
            time: now_ms(),
            tid: 777,
            hash: None,
            buyer: Some(addr(1)),
            seller: Some(addr(2)),
        });
        store.ingest_poly_trade(PolyTrade {
            wallet: Arc::from("0xpoly"),
            name: None,
            market: Arc::from("Will it rain?"),
            slug: None,
            outcome: Arc::from("No"),
            side: TradeSide::Sell,
            price: 0.4,
            size: 1_000.0,
            usd: 400.0,
            time: now_ms(),
            tx: Arc::from("0xtx2"),
        });
        // Open and close a position: a change each time.
        store.upsert_account(account(
            40,
            vec![position(40, "ETH", Side::Long, 50_000.0, 4_000.0, 3_000.0)],
        ));
        store.upsert_account(account(40, vec![]));
    });
    let Event::Liquidation(l) =
        next_matching(&mut stream, |e| matches!(e, Event::Liquidation(_))).await
    else {
        unreachable!()
    };
    assert_eq!(
        (&*l.coin, l.exchange, l.side),
        ("BTC", Exchange::Binance, Side::Short)
    );
    let Event::WhaleTrade(t) =
        next_matching(&mut stream, |e| matches!(e, Event::WhaleTrade(_))).await
    else {
        unreachable!()
    };
    assert_eq!((t.tid, t.side), (777, TradeSide::Sell));
    assert!(matches!(
        next_matching(&mut stream, |e| matches!(e, Event::LargeTrade(_))).await,
        Event::LargeTrade(t) if t.notional == 200_000.0
    ));
    assert!(matches!(
        next_matching(&mut stream, |e| matches!(e, Event::PolyWhale(_))).await,
        Event::PolyWhale(p) if p.outcome.as_ref() == "No"
    ));
    assert!(matches!(
        next_matching(&mut stream, |e| matches!(e, Event::PositionChange(_))).await,
        Event::PositionChange(c) if &*c.coin == "ETH"
    ));
    publisher.abort();

    // The server counts the open stream.
    assert_eq!(c.status().await.unwrap().open_streams, 1);
    drop(stream);
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn stream_rejects_a_bad_key_without_retrying() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let bad = Client::new(format!("http://{}", s.addr), "hldl_wrong_key_value").unwrap();

    let mut plain = bad.stream(&[Topic::Liquidations]);
    let e = plain.next().await.unwrap().unwrap_err();
    assert_eq!(e.code(), Some("invalid_api_key"));
    assert!(plain.next().await.is_none());

    let mut again = bad.stream_reconnecting(&[Topic::Liquidations], ReconnectPolicy::default());
    let e = again.next().await.unwrap().unwrap_err();
    assert_eq!(e.code(), Some("invalid_api_key"));
    assert!(again.next().await.is_none(), "a bad key is fatal");
    s.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnecting_stream_survives_a_server_restart() {
    let s = Server::seeded("http://127.0.0.1:9/info").await;
    let addr = s.addr;
    let c = s.client();
    let policy = ReconnectPolicy {
        initial_delay: Duration::from_millis(50),
        max_delay: Duration::from_millis(200),
        ..ReconnectPolicy::default()
    };
    let mut stream = c.stream_reconnecting(&[Topic::Liquidations], policy);

    let first = publish_loop(Arc::clone(&s.store), |store| {
        store.ingest_liquidation(liq(Exchange::Okx, "ETH", Side::Long, 5_000.0, 0, None));
    });
    next_matching(
        &mut stream,
        |e| matches!(e, Event::Liquidation(l) if &*l.coin == "ETH"),
    )
    .await;
    first.abort();

    // Restart the server on the same port with the same data.
    let store = s.stop().await;
    let mut restarted = None;
    for _ in 0..50 {
        let cfg = config("http://127.0.0.1:9/info");
        let info = Arc::new(InfoClient::new(&cfg.sources).unwrap());
        let (_tx, rx) = watch::channel(false);
        let state = AppState::new(cfg.clone(), Arc::clone(&store), info, rx);
        if let Ok(listener) = TcpListener::bind(addr).await {
            let (stop, stopped) = oneshot::channel::<()>();
            let router = hldl_server::router(state);
            let task = tokio::spawn(async move {
                let _keep = _tx;
                serve(listener, router, 1024, async {
                    let _ = stopped.await;
                })
                .await;
            });
            restarted = Some((stop, task));
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let (stop, task) = restarted.expect("could not rebind the port");

    let second = publish_loop(Arc::clone(&store), |store| {
        store.ingest_liquidation(liq(Exchange::Bybit, "SOLX", Side::Long, 7_000.0, 0, None));
    });
    // Unknown coins are not validated on ingest, so this event is new data
    // the restarted server serves.
    let ev = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match stream.next().await {
                Some(Ok(Event::Liquidation(l))) if &*l.coin == "SOLX" => return l,
                Some(_) => {}
                None => panic!("the reconnecting stream ended"),
            }
        }
    })
    .await
    .expect("no event after the restart");
    assert_eq!(ev.exchange, Exchange::Bybit);
    second.abort();
    let _ = stop.send(());
    task.await.unwrap();
}

/// Keeps a seeded server up so the `hldl` binary can be tried against it:
/// `HLDL_SERVE_SECS=120 cargo test -p hldl-client --test contract serve_seeded -- --ignored --nocapture`.
/// The URL and the (test-only) key are printed to stderr.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "manual: serves synthetic data for HLDL_SERVE_SECS seconds"]
async fn serve_seeded_for_manual_use() {
    let secs: u64 = std::env::var("HLDL_SERVE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(60);
    let url = mock_upstream().await;
    let s = Server::seeded(&url).await;
    eprintln!("HLDL_URL=http://{} HLDL_KEY={KEY}", s.addr);
    let publisher = publish_loop(Arc::clone(&s.store), |store| {
        store.ingest_liquidation(liq(
            Exchange::Binance,
            "BTC",
            Side::Short,
            200_000.0,
            0,
            None,
        ));
    });
    tokio::time::sleep(Duration::from_secs(secs)).await;
    publisher.abort();
    s.stop().await;
}
