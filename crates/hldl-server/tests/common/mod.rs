//! Shared helpers: an app over a store filled with synthetic data.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::{net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Request, StatusCode},
};
use bytes::Bytes;
use hldl_core::{
    AccountSnapshot, Address, AssetCtx, Coin, Exchange, Liquidation, Millis, PolyTrade, PolyTrader,
    Position, Side, Store, StoreConfig, Trade, TradeSide, now_ms,
};
use hldl_server::{AppState, ServerConfig, auth};
use hldl_sources::{InfoClient, SourcesConfig};
use http_body_util::BodyExt;
use tokio::sync::watch;
use tower::ServiceExt;

pub const KEY: &str = "hldl_test_key_0123456789abcdef";
/// A second valid key, for checks that one key does not affect another.
pub const KEY2: &str = "hldl_test_key_second_fedcba9876";
pub const MIN: Millis = 60_000;

pub fn key_hash() -> [u8; 32] {
    auth::parse_hash_hex(&auth::hash_key_hex(KEY.as_bytes())).unwrap()
}

/// Config with one key, no feeds, and an upstream that is never reachable.
pub fn test_config() -> ServerConfig {
    ServerConfig {
        key_hashes: vec![
            key_hash(),
            auth::parse_hash_hex(&auth::hash_key_hex(KEY2.as_bytes())).unwrap(),
        ],
        sources: offline_sources("http://127.0.0.1:9/info"),
        ..ServerConfig::default()
    }
}

pub fn offline_sources(info_url: &str) -> SourcesConfig {
    SourcesConfig {
        hl_info_url: info_url.to_owned(),
        binance: false,
        bybit: false,
        okx: false,
        polymarket: false,
        ..SourcesConfig::default()
    }
}

pub struct TestApp {
    pub router: Router,
    pub store: Arc<Store>,
    pub state: AppState,
    // Keeps streams open: they end when this is dropped or set.
    pub shutdown: watch::Sender<bool>,
}

pub fn app_with(cfg: ServerConfig, seed: bool) -> TestApp {
    let store = Arc::new(Store::new(StoreConfig::default()));
    if seed {
        seed_store(&store);
    }
    let info = Arc::new(InfoClient::new(&cfg.sources).expect("info client"));
    let (tx, rx) = watch::channel(false);
    let state = AppState::new(cfg, Arc::clone(&store), info, rx);
    TestApp {
        router: hldl_server::router(state.clone()),
        store,
        state,
        shutdown: tx,
    }
}

pub fn app() -> TestApp {
    app_with(test_config(), true)
}

pub fn addr(n: u8) -> Address {
    Address([n; 20])
}

pub fn liq(
    exchange: Exchange,
    coin: &str,
    side: Side,
    notional: f64,
    age_ms: Millis,
) -> Liquidation {
    Liquidation {
        exchange,
        coin: Coin::from(coin),
        side,
        px: 100.0,
        sz: notional / 100.0,
        notional,
        time: now_ms() - age_ms,
        user: None,
    }
}

pub fn ctx(coin: &str, dex: &str, mark: f64) -> AssetCtx {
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
        updated: now_ms(),
    }
}

pub fn position(
    owner: Address,
    coin: &str,
    side: Side,
    notional: f64,
    mark: f64,
    liq_px: f64,
) -> Position {
    Position {
        address: owner,
        coin: Coin::from(coin),
        side,
        size: notional / mark,
        entry_px: mark,
        mark_px: Some(mark),
        notional,
        unrealized_pnl: 0.0,
        leverage: Some(10.0),
        liquidation_px: Some(liq_px),
        updated: now_ms(),
    }
}

/// Synthetic data used by the API tests. Liquidation figures:
///
/// | exchange    | coin | side  | usd     | age    |
/// |-------------|------|-------|---------|--------|
/// | hyperliquid | BTC  | long  | 100_000 | 2 min  |
/// | binance     | BTC  | short | 200_000 | 3 min  |
/// | hyperliquid | ETH  | short |  50_000 | 30 min |
/// | bybit       | BTC  | long  |  10_000 | 100 min|
/// | okx         | ETH  | long  |   5_000 | 20 h   |
/// | hyperliquid | BTC  | long  |   1_000 | 3 d    |
pub fn seed_store(store: &Store) {
    store.set_mids([
        (store.intern("BTC"), 100_000.0),
        (store.intern("ETH"), 4_000.0),
        (store.intern("xyz:TSLA"), 250.0),
    ]);
    store.set_asset_ctxs([
        ctx("BTC", "", 100_000.0),
        ctx("ETH", "", 4_000.0),
        ctx("xyz:TSLA", "xyz", 250.0),
    ]);
    // Oldest first.
    for l in [
        liq(
            Exchange::Hyperliquid,
            "BTC",
            Side::Long,
            1_000.0,
            3 * 24 * 60 * MIN,
        ),
        liq(Exchange::Okx, "ETH", Side::Long, 5_000.0, 20 * 60 * MIN),
        liq(Exchange::Bybit, "BTC", Side::Long, 10_000.0, 100 * MIN),
        liq(
            Exchange::Hyperliquid,
            "ETH",
            Side::Short,
            50_000.0,
            30 * MIN,
        ),
        liq(Exchange::Binance, "BTC", Side::Short, 200_000.0, 3 * MIN),
        liq(Exchange::Hyperliquid, "BTC", Side::Long, 100_000.0, 2 * MIN),
    ] {
        store.ingest_liquidation(l);
    }
    let now = now_ms();
    for (i, (notional, buyer, seller)) in [(30_000.0, 1, 2), (150_000.0, 3, 4), (500.0, 5, 6)]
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
    // Positions: long whales on BTC, a short on ETH, one close to liquidation.
    store.upsert_account(AccountSnapshot {
        address: addr(10),
        account_value: 1_000_000.0,
        total_notional: 900_000.0,
        positions: vec![
            position(addr(10), "BTC", Side::Long, 500_000.0, 100_000.0, 80_000.0),
            position(addr(10), "ETH", Side::Short, 400_000.0, 4_000.0, 4_100.0),
        ],
        updated: now,
    });
    store.upsert_account(AccountSnapshot {
        address: addr(11),
        account_value: 300_000.0,
        total_notional: 250_000.0,
        positions: vec![position(
            addr(11),
            "BTC",
            Side::Long,
            250_000.0,
            100_000.0,
            98_000.0,
        )],
        updated: now,
    });
    store.ingest_poly_trade(PolyTrade {
        wallet: Arc::from("0xpoly"),
        name: None,
        market: Arc::from("Will it rain?"),
        slug: None,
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

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Resp {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "body is not JSON ({e}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }
    pub fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or_default().to_owned()
    }
}

pub fn request(method: &str, uri: &str) -> axum::http::request::Builder {
    let mut b = Request::builder().method(method).uri(uri);
    b = b.extension(ConnectInfo(SocketAddr::from(([192, 0, 2, 1], 40_000))));
    b
}

pub async fn send(router: &Router, req: Request<Body>) -> Resp {
    let resp = tokio::time::timeout(Duration::from_secs(10), router.clone().oneshot(req))
        .await
        .expect("request timed out")
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    Resp {
        status,
        headers,
        body,
    }
}

/// Authenticated GET with the `X-API-Key` header.
pub async fn get(router: &Router, uri: &str) -> Resp {
    send(
        router,
        request("GET", uri)
            .header("x-api-key", KEY)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

/// GET with a given key in `X-API-Key`.
pub async fn get_with(router: &Router, uri: &str, key: &str) -> Resp {
    send(
        router,
        request("GET", uri)
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

/// GET without credentials.
pub async fn get_anon(router: &Router, uri: &str) -> Resp {
    send(router, request("GET", uri).body(Body::empty()).unwrap()).await
}

pub fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}
