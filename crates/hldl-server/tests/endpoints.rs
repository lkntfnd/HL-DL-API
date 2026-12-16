//! Endpoint behaviour on a store filled with synthetic data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Duration;

use axum::{body::Body, http::StatusCode};
use common::*;
use hldl_core::{Exchange, Side};
use hldl_server::ServerConfig;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

#[tokio::test]
async fn input_validation() {
    let t = app();
    let cases = [
        (
            "/api/user/0x123/positions",
            StatusCode::BAD_REQUEST,
            "invalid_address",
        ),
        (
            "/api/hl/clearinghouse/nothex",
            StatusCode::BAD_REQUEST,
            "invalid_address",
        ),
        (
            "/api/liquidations/abc.json",
            StatusCode::BAD_REQUEST,
            "invalid_window",
        ),
        (
            "/api/liquidations/2h.json",
            StatusCode::BAD_REQUEST,
            "window_not_allowed",
        ),
        (
            "/api/imbalance/10m.json",
            StatusCode::BAD_REQUEST,
            "window_not_allowed",
        ),
        (
            "/api/cvd/BTC?window=7d",
            StatusCode::BAD_REQUEST,
            "window_not_allowed",
        ),
        ("/api/orderbook/DOGE", StatusCode::NOT_FOUND, "unknown_coin"),
        ("/api/candles/DOGE", StatusCode::NOT_FOUND, "unknown_coin"),
        (
            "/api/orderbook/BTC-USD",
            StatusCode::BAD_REQUEST,
            "invalid_coin",
        ),
        (
            "/api/price/aaaaaaaaaaaaaaaaaaaaaaaaa",
            StatusCode::BAD_REQUEST,
            "invalid_coin",
        ),
        (
            "/api/candles/BTC?interval=2m",
            StatusCode::BAD_REQUEST,
            "invalid_interval",
        ),
        (
            "/api/candles/BTC?start_time=10&end_time=5",
            StatusCode::BAD_REQUEST,
            "invalid_time_range",
        ),
        (
            "/api/hl/clearinghouse/0x0000000000000000000000000000000000000001?dex=nodex",
            StatusCode::NOT_FOUND,
            "unknown_dex",
        ),
        (
            "/api/all_liquidations/1h.json?limit=abc",
            StatusCode::BAD_REQUEST,
            "invalid_query",
        ),
        (
            "/api/all_liquidations/1h.json?coin=DOGE",
            StatusCode::NOT_FOUND,
            "unknown_coin",
        ),
        (
            "/api/user/0x0000000000000000000000000000000000000001/flow",
            StatusCode::BAD_REQUEST,
            "window_required",
        ),
        (
            "/api/stream?topics=bogus",
            StatusCode::BAD_REQUEST,
            "invalid_topic",
        ),
    ];
    for (uri, status, code) in cases {
        let r = get(&t.router, uri).await;
        assert_eq!(
            r.status,
            status,
            "{uri}: {}",
            String::from_utf8_lossy(&r.body)
        );
        assert_eq!(r.code(), code, "{uri}");
    }
}

#[tokio::test]
async fn limit_is_clamped() {
    let t = app();
    let r = get(&t.router, "/api/all_liquidations/24h.json?limit=0").await;
    assert_eq!(r.status, StatusCode::OK);
    let j = r.json();
    assert_eq!(j["data"].as_array().unwrap().len(), 1);
    assert_eq!(j["count"], 5);
    assert_eq!(j["truncated"], true);
    let j = get(&t.router, "/api/all_liquidations/24h.json?limit=999999999")
        .await
        .json();
    assert_eq!(j["data"].as_array().unwrap().len(), 5);
    assert_eq!(j["truncated"], false);
}

#[tokio::test]
async fn liquidation_lists() {
    let t = app();
    let j = get(&t.router, "/api/liquidations/1h.json").await.json();
    assert_eq!(j["window"], "1h");
    assert_eq!(j["exchange"], "hyperliquid");
    assert_eq!(j["count"], 2);
    assert!(approx(f(&j["total_usd"]), 150_000.0));
    assert!(approx(f(&j["long_usd"]), 100_000.0));
    assert!(approx(f(&j["short_usd"]), 50_000.0));
    let data = j["data"].as_array().unwrap();
    assert!(
        data[0]["time"].as_i64() > data[1]["time"].as_i64(),
        "newest first"
    );
    assert!(j["updated"].is_i64());

    let j = get(&t.router, "/api/liquidations/7d.json").await.json();
    assert_eq!(j["count"], 3);

    let j = get(&t.router, "/api/all_liquidations/1h.json").await.json();
    assert_eq!(j["count"], 3);
    assert!(approx(f(&j["total_usd"]), 350_000.0));
    assert!(approx(f(&j["short_usd"]), 250_000.0));

    let j = get(
        &t.router,
        "/api/all_liquidations/4h.json?coin=BTC&min_usd=50000",
    )
    .await
    .json();
    assert_eq!(j["count"], 2);
    assert!(approx(f(&j["total_usd"]), 300_000.0));

    for (path, count, usd) in [
        ("binance", 1, 200_000.0),
        ("bybit", 1, 10_000.0),
        ("okx", 1, 5_000.0),
    ] {
        let j = get(&t.router, &format!("/api/{path}_liquidations/24h.json"))
            .await
            .json();
        assert_eq!(j["exchange"], path);
        assert_eq!(j["count"], count, "{path}");
        assert!(approx(f(&j["total_usd"]), usd), "{path}");
    }
}

#[tokio::test]
async fn liquidation_stats() {
    let t = app();
    let j = get(&t.router, "/api/all_liquidations/stats.json")
        .await
        .json();
    let w10 = &j["windows"]["10m"];
    assert_eq!(w10["count"], 2);
    assert!(approx(f(&w10["total_usd"]), 300_000.0));
    assert!(approx(
        f(&w10["by_exchange"]["binance"]["short_usd"]),
        200_000.0
    ));
    assert!(approx(
        f(&w10["by_exchange"]["hyperliquid"]["long_usd"]),
        100_000.0
    ));
    assert_eq!(w10["top_coins"][0]["coin"], "BTC");
    assert_eq!(w10["top_coins"][0]["count"], 2);
    let w24 = &j["windows"]["24h"];
    assert_eq!(w24["count"], 5);
    assert_eq!(w24["top_coins"][0]["coin"], "BTC");
    assert_eq!(w24["top_coins"][1]["coin"], "ETH");
    assert!(approx(f(&w24["top_coins"][1]["total_usd"]), 55_000.0));
    let keys: Vec<&String> = j["windows"].as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 7);

    let j = get(&t.router, "/api/liquidations/stats.json").await.json();
    assert_eq!(j["exchange"], "hyperliquid");
    let w = &j["windows"]["7d"];
    assert_eq!(w["count"], 3);
    assert_eq!(w["by_exchange"].as_object().unwrap().len(), 1);
}

#[tokio::test]
async fn liquidation_totals() {
    let t = app();
    let j = get(&t.router, "/api/all_liquidations/totals.json")
        .await
        .json();
    let w = &j["windows"];
    assert_eq!(w.as_object().unwrap().len(), 6);
    assert!(approx(f(&w["5m"]["total_usd"]), 300_000.0));
    assert!(approx(f(&w["5m"]["long_usd"]), 100_000.0));
    assert!(approx(f(&w["5m"]["short_usd"]), 200_000.0));
    assert_eq!(w["5m"]["by_exchange"].as_object().unwrap().len(), 4);
    assert!(approx(f(&w["1h"]["total_usd"]), 350_000.0));
    assert!(approx(f(&w["2h"]["total_usd"]), 360_000.0));
    assert_eq!(w["2h"]["by_exchange"]["bybit"]["long_count"], 1);
    assert_eq!(w["4h"]["count"], 4);
}

#[tokio::test]
async fn trades_and_whales() {
    let t = app();
    let j = get(&t.router, "/api/trades.json").await.json();
    assert_eq!(j["count"], 3);
    let j = get(&t.router, "/api/whales.json").await.json();
    assert_eq!(j["count"], 2);
    let j = get(&t.router, "/api/large_trades.json").await.json();
    assert_eq!(j["count"], 1);

    let r = get(&t.router, "/api/whale_addresses.txt").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain")
    );
    let text = String::from_utf8(r.body.to_vec()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4);
    let top: Vec<String> = [addr(3), addr(4)].iter().map(ToString::to_string).collect();
    assert!(top.contains(&lines[0].to_owned()) && top.contains(&lines[1].to_owned()));

    let j = get(&t.router, "/api/whales/wallets.json").await.json();
    assert_eq!(j["count"], 4);
}

#[tokio::test]
async fn positions_ordering() {
    let t = app();
    let j = get(&t.router, "/api/positions.json?coin=BTC").await.json();
    let longs = j["longs"].as_array().unwrap();
    assert_eq!(longs.len(), 2);
    assert!(f(&longs[0]["notional"]) > f(&longs[1]["notional"]));
    assert_eq!(j["shorts"].as_array().unwrap().len(), 0);

    let j = get(&t.router, "/api/positions.json").await.json();
    assert_eq!(j["shorts"][0]["coin"], "ETH");

    let j = get(&t.router, "/api/positions/near_liquidation.json")
        .await
        .json();
    let data = j["data"].as_array().unwrap();
    assert_eq!(data.len(), 2, "the 20% position is outside 5%");
    assert_eq!(data[0]["address"], addr(11).to_string());
    assert!(f(&data[0]["distance_to_liq_pct"]) < f(&data[1]["distance_to_liq_pct"]));

    let j = get(
        &t.router,
        "/api/positions/near_liquidation.json?max_distance_pct=50&limit=1",
    )
    .await
    .json();
    assert_eq!(j["data"].as_array().unwrap().len(), 1);

    let j = get(&t.router, "/api/positions/all.json").await.json();
    let coins = j["coins"].as_object().unwrap();
    assert_eq!(coins["BTC"]["longs"].as_array().unwrap().len(), 2);
    assert_eq!(coins["ETH"]["shorts"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn market_views() {
    let t = app();
    let j = get(&t.router, "/api/prices").await.json();
    assert_eq!(j["count"], 3);
    assert!(approx(f(&j["data"]["BTC"]["mid"]), 100_000.0));
    assert!(j["data"]["BTC"]["funding"].is_f64());

    let j = get(&t.router, "/api/price/btc").await.json();
    assert_eq!(j["coin"], "BTC");
    let j = get(&t.router, "/api/price/XYZ:tsla").await.json();
    assert_eq!(j["coin"], "xyz:TSLA");

    let j = get(&t.router, "/api/hip3/prices").await.json();
    assert_eq!(j["count"], 1);
    let j = get(&t.router, "/api/hip3/meta").await.json();
    assert_eq!(j["total_symbols"], 1);
    assert_eq!(j["dexes"][0], "xyz");
}

#[tokio::test]
async fn order_flow_views() {
    let t = app();
    let j = get(&t.router, "/api/orderflow.json").await.json();
    assert_eq!(j["windows"].as_object().unwrap().len(), 5);
    let j = get(&t.router, "/api/imbalance/1h.json").await.json();
    assert_eq!(j["window"], "1h");
    let j = get(&t.router, "/api/cvd/BTC").await.json();
    assert_eq!(j["coin"], "BTC");
    assert_eq!(j["window"], "1h");
    assert!(j["points"].is_array());
}

#[tokio::test]
async fn polymarket_views() {
    let t = app();
    let j = get(&t.router, "/api/poly/whales").await.json();
    assert_eq!(j["count"], 1);
    let j = get(&t.router, "/api/poly/whales?min_usd=10000")
        .await
        .json();
    assert_eq!(j["count"], 0);
    let j = get(&t.router, "/api/poly/profitable-traders").await.json();
    assert_eq!(j["data"][0]["rank"], 1);
}

#[tokio::test]
async fn stream_emits_liquidation_events() {
    let t = app();
    let req = request("GET", "/api/stream?topics=liquidations")
        .header("x-api-key", KEY)
        .body(Body::empty())
        .unwrap();
    let resp = t.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    let mut body = resp.into_body();

    t.store
        .ingest_liquidation(liq(Exchange::Okx, "BTC", Side::Short, 42_000.0, 0));
    let mut seen = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !seen.contains("event: liquidation") {
        let frame = tokio::time::timeout_at(deadline, body.frame())
            .await
            .expect("no SSE frame in time")
            .expect("stream ended")
            .unwrap();
        if let Ok(data) = frame.into_data() {
            seen.push_str(&String::from_utf8_lossy(&data));
        }
    }
    assert!(seen.contains("\"exchange\":\"okx\""), "{seen}");
    assert!(seen.contains("42000"), "{seen}");
}

#[tokio::test]
async fn stream_slots_are_capped_per_key() {
    let cfg = ServerConfig {
        max_streams_per_key: 1,
        ..test_config()
    };
    let t = app_with(cfg, false);
    let open = || {
        request("GET", "/api/stream")
            .header("x-api-key", KEY)
            .body(Body::empty())
            .unwrap()
    };
    let first = t.router.clone().oneshot(open()).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let second = send(&t.router, open()).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(second.code(), "too_many_streams");
    drop(first);
    let third = t.router.clone().oneshot(open()).await.unwrap();
    assert_eq!(third.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_tab_replaces_its_own_stream_under_the_per_key_cap() {
    let cfg = ServerConfig {
        max_streams_per_key: 1,
        ..test_config()
    };
    let t = app_with(cfg, false);
    let open = |uri: &str| {
        request("GET", uri)
            .header("x-api-key", KEY)
            .body(Body::empty())
            .unwrap()
    };
    let mut previous = None;
    for topics in [
        "liquidations",
        "whales",
        "mids",
        "liquidations,whales",
        "poly",
    ] {
        let uri = format!("/api/stream?topics={topics}&client=tab-0001");
        let resp = t.router.clone().oneshot(open(&uri)).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{topics}");
        if let Some(mut old) = previous.replace(resp.into_body()) {
            let ended = tokio::time::timeout(Duration::from_secs(5), async {
                while let Some(frame) = old.frame().await {
                    frame.unwrap();
                }
            })
            .await;
            assert!(ended.is_ok(), "the replaced stream ends at once");
        }
        assert_eq!(t.state.limits.streams.open(), 1);
    }
    let other = send(&t.router, open("/api/stream?client=tab-0002")).await;
    assert_eq!(
        other.status,
        StatusCode::TOO_MANY_REQUESTS,
        "another tab still meets the cap"
    );
    let bare = send(&t.router, open("/api/stream")).await;
    assert_eq!(
        bare.status,
        StatusCode::TOO_MANY_REQUESTS,
        "no client id, no takeover"
    );
    for bad in ["short", "has%20space", "tab/0001x"] {
        let r = send(&t.router, open(&format!("/api/stream?client={bad}"))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(r.code(), "invalid_param");
    }
    drop(previous);
    assert_eq!(t.state.limits.streams.open(), 0);
}

#[tokio::test]
async fn streams_end_on_shutdown() {
    let t = app_with(test_config(), false);
    let req = request("GET", "/api/stream")
        .header("x-api-key", KEY)
        .body(Body::empty())
        .unwrap();
    let resp = t.router.clone().oneshot(req).await.unwrap();
    let mut body = resp.into_body();
    t.shutdown.send(true).unwrap();
    let end = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(frame) = body.frame().await {
            frame.unwrap();
        }
    })
    .await;
    assert!(end.is_ok(), "stream did not end after shutdown");
}

#[tokio::test]
async fn upstream_failure_is_502_without_details() {
    let t = app();
    let r = get(&t.router, "/api/orderbook/BTC").await;
    assert_eq!(
        r.status,
        StatusCode::BAD_GATEWAY,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(r.code(), "upstream_error");
    let body = String::from_utf8_lossy(&r.body);
    assert!(
        !body.contains("127.0.0.1") && !body.contains("http"),
        "{body}"
    );
}

#[tokio::test]
async fn upstream_failures_are_remembered_briefly() {
    let t = app();
    let before = get(&t.router, "/api/status.json").await.json()["hl_budget_remaining"]
        .as_u64()
        .unwrap();
    for _ in 0..5 {
        let r = get(&t.router, "/api/orderbook/ETH").await;
        assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    }
    let after = get(&t.router, "/api/status.json").await.json()["hl_budget_remaining"]
        .as_u64()
        .unwrap();
    assert!(before - after <= 2, "{before} -> {after}");
}

#[tokio::test]
async fn per_key_upstream_quota() {
    let mut cfg = ServerConfig {
        upstream_share_per_key: 0.01,
        ..test_config()
    };
    cfg.sources.whale_poll_share = 0.5;
    let t = app_with(cfg, true);
    assert_eq!(
        get(&t.router, "/api/orderbook/BTC").await.status,
        StatusCode::BAD_GATEWAY
    );
    let r = get(&t.router, "/api/orderbook/ETH").await;
    assert_eq!(
        r.status,
        StatusCode::TOO_MANY_REQUESTS,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(r.code(), "key_upstream_quota");
    assert!(r.headers.contains_key("retry-after"));
    let r = get_with(&t.router, "/api/orderbook/ETH", KEY2).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn fills_refused_up_front_when_the_budget_cannot_cover_them() {
    let mut cfg = ServerConfig {
        upstream_share_per_key: 1.0,
        ..test_config()
    };
    cfg.sources.hl_weight_per_min = 40;
    cfg.sources.whale_poll_share = 0.5;
    let t = app_with(cfg, true);
    for coin in ["BTC", "ETH", "xyz:TSLA"] {
        let r = get(&t.router, &format!("/api/orderbook/{coin}")).await;
        assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    }
    let remaining = |r: &Resp| r.json()["hl_budget_remaining"].as_u64().unwrap();
    let before = remaining(&get_with(&t.router, "/api/status.json", KEY2).await);
    assert!(before <= 5, "{before}");
    let r = get_with(
        &t.router,
        "/api/user/0x0000000000000000000000000000000000000001/fills?minutes=60",
        KEY2,
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(r.code(), "upstream_busy");
    let secs: u64 = r.headers["retry-after"].to_str().unwrap().parse().unwrap();
    assert!(secs >= 1);
    let after = remaining(&get_with(&t.router, "/api/status.json", KEY2).await);
    assert!(after >= before, "{before} -> {after}");
}
