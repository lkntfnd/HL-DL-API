//! HLP, smart money, bars, open interest, funding, movers, liquidation map,
//! position changes and snapshots, buyers, labels, new stream topics and
//! metrics, on synthetic store data.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{collections::HashMap, sync::Arc, time::Duration};

use axum::{body::Body, http::StatusCode};
use common::*;
use hldl_core::{
    AccountSnapshot, Address, Coin, Exchange, FundingVenue, HlpStrategy, Millis, NearLiqSnapshot,
    Position, PredictedFunding, Side, SmartRankings, Store, TraderStats, now_ms,
};
use hldl_server::ServerConfig;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn minute(t: Millis) -> Millis {
    t - t.rem_euclid(MIN)
}

fn label(store: &Store, pairs: &[(Address, &str)]) {
    store.set_labels(
        pairs
            .iter()
            .map(|(a, l)| (*a, Arc::<str>::from(*l)))
            .collect::<HashMap<_, _>>(),
    );
}

async fn expect_error(t: &TestApp, uri: &str, status: StatusCode, code: &str) {
    let r = get(&t.router, uri).await;
    assert_eq!(
        r.status,
        status,
        "{uri}: {}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(r.code(), code, "{uri}");
}

fn strategy(n: u8, positions: Vec<Position>) -> HlpStrategy {
    HlpStrategy {
        address: addr(n),
        name: Some(format!("HLP Strategy {n}")),
        account_value: 1_000_000.0,
        positions,
        updated: now_ms(),
    }
}

#[tokio::test]
async fn hlp_routes() {
    let t = app();
    let s = &t.store;
    label(s, &[(addr(40), "HLP A")]);
    s.upsert_hlp_strategy(strategy(
        40,
        vec![position(
            addr(40),
            "BTC",
            Side::Long,
            1_000_000.0,
            100_000.0,
            50_000.0,
        )],
    ));
    s.upsert_hlp_strategy(strategy(
        41,
        vec![position(
            addr(41),
            "ETH",
            Side::Short,
            300_000.0,
            4_000.0,
            6_000.0,
        )],
    ));
    let base = minute(now_ms());
    s.hlp.write().sample(base - 3 * MIN, Some(100_000.0), None);
    // HLP turns net short: a flip at the next sample.
    s.upsert_hlp_strategy(strategy(
        40,
        vec![position(
            addr(40),
            "BTC",
            Side::Long,
            100_000.0,
            100_000.0,
            50_000.0,
        )],
    ));
    s.hlp.write().sample(base - 2 * MIN, Some(99_000.0), None);

    let r = get(&t.router, "/api/hlp/positions").await;
    assert_eq!(r.status, StatusCode::OK);
    let j = r.json();
    assert!(j.get("strategies").is_none(), "strategies are opt-in");
    assert_eq!(j["summary"]["strategies"], 2);
    assert!(approx(f(&j["summary"]["net_delta_usd"]), -200_000.0));
    let combined = j["combined"].as_array().unwrap();
    assert_eq!(combined[0]["coin"], "ETH", "largest |notional| first");

    let j = get(&t.router, "/api/hlp/positions?include_strategies=true")
        .await
        .json();
    let strategies = j["strategies"].as_array().unwrap();
    assert_eq!(strategies.len(), 2);
    let a = strategies
        .iter()
        .find(|x| x["address"] == addr(40).to_string())
        .unwrap();
    assert_eq!(a["label"], "HLP A");
    assert!(a["tags"].is_array());

    let j = get(&t.router, "/api/hlp/deltas?hours=1").await.json();
    assert_eq!(j["hours"], 1);
    assert_eq!(j["count"], 2);
    let pts = j["points"].as_array().unwrap();
    assert!(f(&pts[0]["time"]) < f(&pts[1]["time"]), "oldest first");

    let j = get(&t.router, "/api/hlp/flips?limit=5").await.json();
    assert_eq!(j["count"], 1);
    assert!(f(&j["data"][0]["from_delta_usd"]) > 0.0);
    assert!(f(&j["data"][0]["to_delta_usd"]) < 0.0);

    let j = get(&t.router, "/api/hlp/sentiment").await.json();
    assert_eq!(j["hours"], 24);
    assert!(j["sentiment"]["signal"].is_string());

    // Liquidations in the seed: HL BTC 100k (2 min), HL ETH 50k (30 min), HL BTC 1k (3 d).
    s.feeds.connected("hyperliquid_whales");
    s.feeds.message("hyperliquid_whales", now_ms());
    let j = get(&t.router, "/api/hlp/liquidators/status").await.json();
    assert_eq!(j["windows"]["1h"]["count"], 2);
    assert!(approx(f(&j["windows"]["1h"]["usd"]), 150_000.0));
    assert_eq!(j["windows"]["24h"]["count"], 2);
    assert!(f(&j["last_liquidation"]) > (now_ms() - 3 * MIN) as f64);
    assert_eq!(j["feed"]["name"], "hyperliquid_whales");
    assert_eq!(j["feed"]["healthy"], true);

    for (uri, code) in [
        ("/api/hlp/deltas?hours=0", "invalid_param"),
        ("/api/hlp/deltas?hours=169", "invalid_param"),
        ("/api/hlp/sentiment?hours=-3", "invalid_param"),
        (
            "/api/hlp/positions?include_strategies=maybe",
            "invalid_query",
        ),
    ] {
        expect_error(&t, uri, StatusCode::BAD_REQUEST, code).await;
    }
}

fn trader(n: u8, pnl: f64) -> TraderStats {
    TraderStats {
        address: addr(n),
        display_name: None,
        account_value: 1_000_000.0,
        pnl_day: pnl / 30.0,
        pnl_week: pnl / 4.0,
        pnl_month: pnl,
        pnl_all_time: pnl * 3.0,
        roi_day: 0.01,
        roi_week: 0.05,
        roi_month: 0.2,
        roi_all_time: 1.0,
        volume_month: 1e8,
    }
}

#[tokio::test]
async fn smart_money_routes() {
    let t = app();
    let s = &t.store;
    label(s, &[(addr(10), "Fund A")]);
    s.set_smart_rankings(SmartRankings {
        smart: vec![trader(10, 5e6), trader(12, 1e6)],
        dumb: vec![trader(11, -2e6)],
        updated: now_ms(),
    });
    let base = minute(now_ms());
    {
        let book = s.positions.read();
        s.smart.write().sample(base - 20 * MIN, &book);
    }
    // Smart wallet 10 adds to its BTC long.
    s.upsert_account(AccountSnapshot {
        address: addr(10),
        account_value: 1_000_000.0,
        total_notional: 1_000_000.0,
        positions: vec![
            position(addr(10), "BTC", Side::Long, 800_000.0, 100_000.0, 80_000.0),
            position(addr(10), "ETH", Side::Short, 400_000.0, 4_000.0, 4_100.0),
        ],
        updated: now_ms(),
    });
    {
        let book = s.positions.read();
        s.smart.write().sample(base, &book);
    }

    let j = get(&t.router, "/api/smart_money/rankings.json")
        .await
        .json();
    assert_eq!(j["smart"][0]["address"], addr(10).to_string());
    assert_eq!(j["smart"][0]["label"], "Fund A");
    assert!(
        j["smart"][0]["tags"]
            .as_array()
            .unwrap()
            .contains(&Value::from("smart"))
    );
    assert_eq!(j["dumb"][0]["tags"][0], "dumb");
    assert!(j["smart"][1]["label"].is_null());

    let j = get(&t.router, "/api/smart_money/leaderboard.json?limit=1")
        .await
        .json();
    assert_eq!(j["count"], 1);
    let row = &j["data"][0];
    assert_eq!(row["rank"], 1);
    assert_eq!(row["label"], "Fund A");
    assert_eq!(row["positions"]["tracked"], true);
    assert_eq!(row["positions"]["count"], 2);
    assert!(approx(f(&row["positions"]["net_usd"]), 400_000.0));
    assert_eq!(row["positions"]["top"][0]["coin"], "BTC");
    let j = get(&t.router, "/api/smart_money/leaderboard.json")
        .await
        .json();
    assert_eq!(
        j["data"][1]["positions"]["tracked"], false,
        "wallet 12 untracked"
    );

    let j = get(&t.router, "/api/smart_money/signals_10m.json")
        .await
        .json();
    assert_eq!(j["window"], "10m");
    let btc = j["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["coin"] == "BTC")
        .unwrap();
    assert!(approx(f(&btc["smart_net_change_usd"]), 300_000.0));
    assert_eq!(btc["signal"], "accumulating");
    let j = get(&t.router, "/api/smart_money/signals_24h.json")
        .await
        .json();
    assert_eq!(j["window"], "24h");
    assert_eq!(j["count"], 0, "no sample 24 h back");
    assert_eq!(
        get(&t.router, "/api/smart_money/signals_1h.json")
            .await
            .status,
        StatusCode::OK
    );
    let r = get(&t.router, "/api/smart_money/signals_4h.json").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn bars_universe_and_ticks() {
    let t = app();
    // The seed holds three BTC trades from the last few seconds.
    let r = get(&t.router, "/api/bars?symbols=btc,ETH,BTC&interval=1m").await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    let j = r.json();
    assert_eq!(j["interval"], "1m");
    let keys: Vec<&String> = j["data"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["BTC", "ETH"], "request order, de-duplicated");
    let btc = j["data"]["BTC"].as_array().unwrap();
    assert!(!btc.is_empty());
    let trades: u64 = btc.iter().map(|b| b["trades"].as_u64().unwrap()).sum();
    assert_eq!(trades, 3);
    assert!(j["data"]["ETH"].as_array().unwrap().is_empty());

    let j = get(&t.router, "/api/bars/BTC?interval=1d&limit=1")
        .await
        .json();
    assert_eq!(j["coin"], "BTC");
    assert_eq!(j["count"], 1);
    assert!(approx(f(&j["data"][0]["volume_usd"]), 180_500.0));

    let many = vec!["BTC"; 21].join(",");
    for (uri, status, code) in [
        ("/api/bars", StatusCode::BAD_REQUEST, "invalid_param"),
        (
            &format!("/api/bars?symbols={many}") as &str,
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/bars?symbols=DOGE",
            StatusCode::NOT_FOUND,
            "unknown_coin",
        ),
        (
            "/api/bars?symbols=BTC&interval=3m",
            StatusCode::BAD_REQUEST,
            "invalid_interval",
        ),
        (
            "/api/bars/BTC?start_time=10&end_time=5",
            StatusCode::BAD_REQUEST,
            "invalid_time_range",
        ),
    ] {
        expect_error(&t, uri, status, code).await;
    }

    let j = get(&t.router, "/api/universe").await.json();
    assert_eq!(j["count"], 3);
    let btc = &j["data"]["BTC"];
    assert_eq!(btc["has_bars"], true);
    assert_eq!(btc["has_oi_history"], true);
    assert_eq!(btc["max_leverage"], 20);
    assert!(approx(
        f(&btc["change_24h_pct"]),
        (1.0 / 0.95 - 1.0) * 100.0
    ));
    assert_eq!(j["data"]["ETH"]["has_bars"], false);
    assert_eq!(j["data"]["xyz:TSLA"]["dex"], "xyz");

    let j = get(&t.router, "/api/ticks/latest").await.json();
    assert_eq!(j["count"], 3);
    assert!(approx(f(&j["mids"]["BTC"]), 100_000.0));
    assert!(f(&j["time"]) > 0.0);
}

#[tokio::test]
async fn open_interest_funding_and_movers() {
    let t = app_with(test_config(), false);
    let s = &t.store;
    let now = now_ms();
    s.set_mids([(s.intern("BTC"), 100_000.0), (s.intern("ETH"), 4_000.0)]);
    let at = |coin: &str, mark: f64, oi: f64, funding: f64, updated: Millis| {
        let mut c = ctx(coin, "", mark);
        c.open_interest = oi;
        c.open_interest_usd = oi * mark;
        c.funding = funding;
        c.updated = updated;
        c.prev_day_px = Some(mark * 1.1);
        c
    };
    s.set_asset_ctxs([
        at("BTC", 90_000.0, 1_000.0, 0.0001, now - 2 * 60 * MIN),
        at("ETH", 4_000.0, 10_000.0, -0.0002, now - 2 * 60 * MIN),
    ]);
    s.set_asset_ctxs([
        at("BTC", 100_000.0, 1_200.0, 0.0001, now),
        at("ETH", 3_800.0, 9_000.0, -0.0003, now),
    ]);
    s.set_predicted_funding([PredictedFunding {
        coin: s.intern("BTC"),
        venues: vec![FundingVenue {
            venue: Arc::from("binance"),
            rate_hourly: 0.0000125,
            rate: 0.0001,
            interval_hours: 8.0,
            next_funding_time: Some(now + 60 * MIN),
        }],
        updated: now,
    }]);

    let j = get(&t.router, "/api/open_interest/BTC?hours=3")
        .await
        .json();
    assert_eq!(j["count"], 2);
    assert!(f(&j["points"][0]["time"]) < f(&j["points"][1]["time"]));
    assert_eq!(
        get(&t.router, "/api/open_interest/BTC?hours=1")
            .await
            .json()["count"],
        1
    );

    let j = get(&t.router, "/api/open_interest/changes.json?window=1h")
        .await
        .json();
    assert_eq!(j["window"], "1h");
    let rows = j["data"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    // BTC: 90M -> 120M (+30M); ETH: 40M -> 34.2M (-5.8M).
    assert_eq!(rows[0]["coin"], "BTC");
    assert!(approx(f(&rows[0]["change_usd"]), 30_000_000.0));
    assert_eq!(
        get(&t.router, "/api/open_interest/changes.json?limit=1")
            .await
            .json()["count"],
        1
    );

    let j = get(&t.router, "/api/funding.json").await.json();
    assert_eq!(j["sort"], "rate");
    assert_eq!(j["data"][0]["coin"], "BTC");
    assert!(approx(
        f(&j["data"][0]["funding_annualized_pct"]),
        0.0001 * 8760.0 * 100.0
    ));
    assert_eq!(j["data"][0]["predicted"][0]["venue"], "binance");
    let j = get(&t.router, "/api/funding.json?sort=abs").await.json();
    assert_eq!(j["data"][0]["coin"], "ETH");
    let j = get(&t.router, "/api/funding/eth").await.json();
    assert_eq!(j["coin"], "ETH");
    assert!(approx(f(&j["funding_hourly"]), -0.0003));
    assert_eq!(j["predicted"].as_array().unwrap().len(), 0);

    let j = get(&t.router, "/api/movers.json?by=change&window=24h")
        .await
        .json();
    assert_eq!(j["by"], "change");
    assert!(
        j["gainers"].as_array().unwrap().is_empty(),
        "both fell vs prev day"
    );
    assert_eq!(j["losers"].as_array().unwrap().len(), 2);
    let j = get(&t.router, "/api/movers.json?by=oi_change&window=1h&limit=1")
        .await
        .json();
    assert_eq!(j["gainers"][0]["coin"], "BTC");
    assert!(approx(f(&j["gainers"][0]["value"]), 33.333_333_333));
    assert_eq!(j["losers"][0]["coin"], "ETH");
    let j = get(&t.router, "/api/movers.json?by=change&window=1h")
        .await
        .json();
    assert_eq!(j["gainers"][0]["coin"], "BTC");
    let j = get(&t.router, "/api/movers.json?by=funding").await.json();
    assert_eq!(j["gainers"][0]["coin"], "BTC");
    assert_eq!(j["losers"][0]["coin"], "ETH");
    let j = get(&t.router, "/api/movers.json?by=volume&window=24h")
        .await
        .json();
    assert_eq!(j["gainers"].as_array().unwrap().len(), 2);

    for (uri, status, code) in [
        (
            "/api/open_interest/BTC?hours=49",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/open_interest/DOGE",
            StatusCode::NOT_FOUND,
            "unknown_coin",
        ),
        (
            "/api/open_interest/changes.json?window=10m",
            StatusCode::BAD_REQUEST,
            "window_not_allowed",
        ),
        (
            "/api/funding.json?sort=size",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/movers.json?by=hype",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/movers.json?window=7d",
            StatusCode::BAD_REQUEST,
            "window_not_allowed",
        ),
        (
            "/api/funding/history/BTC?start_time=0",
            StatusCode::BAD_REQUEST,
            "time_range_too_large",
        ),
        (
            "/api/funding/history/BTC?start_time=10&end_time=5",
            StatusCode::BAD_REQUEST,
            "invalid_time_range",
        ),
        (
            "/api/funding/history/DOGE",
            StatusCode::NOT_FOUND,
            "unknown_coin",
        ),
    ] {
        expect_error(&t, uri, status, code).await;
    }
    // A valid range reaches the (unreachable) upstream; no detail leaks.
    let r = get(&t.router, "/api/funding/history/BTC").await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert_eq!(r.code(), "upstream_error");
}

#[tokio::test]
async fn liquidation_levels_map() {
    let t = app();
    // Seed: BTC longs of 500k (liq 80k) and 250k (liq 98k), mark 100k.
    let j = get(
        &t.router,
        "/api/liquidation_levels/BTC?band_pct=0.52&range_pct=25",
    )
    .await
    .json();
    assert!(
        approx(f(&j["band_pct"]), 0.5),
        "band normalised to 0.05 steps"
    );
    assert!(approx(f(&j["range_pct"]), 25.0));
    assert!(approx(f(&j["mark_px"]), 100_000.0));
    assert!(approx(f(&j["total_long_usd"]), 750_000.0));
    assert_eq!(j["positions"], 2);
    let levels = j["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 2);
    assert!(f(&levels[0]["price_low"]) < f(&levels[1]["price_low"]));
    let j = get(&t.router, "/api/liquidation_levels/ETH").await.json();
    assert!(approx(f(&j["total_short_usd"]), 400_000.0));
    for uri in [
        "/api/liquidation_levels/BTC?band_pct=0.01",
        "/api/liquidation_levels/BTC?band_pct=6",
        "/api/liquidation_levels/BTC?range_pct=0.5",
        "/api/liquidation_levels/BTC?range_pct=51",
        "/api/liquidation_levels/BTC?range_pct=NaN",
    ] {
        expect_error(&t, uri, StatusCode::BAD_REQUEST, "invalid_param").await;
    }
}

fn hip3_account(store: &Store) {
    store.upsert_account(AccountSnapshot {
        address: addr(12),
        account_value: 100_000.0,
        total_notional: 50_000.0,
        positions: vec![position(
            addr(12),
            "xyz:TSLA",
            Side::Long,
            50_000.0,
            250.0,
            200.0,
        )],
        updated: now_ms(),
    });
}

#[tokio::test]
async fn positions_market_split_and_labels() {
    let t = app();
    hip3_account(&t.store);
    label(&t.store, &[(addr(10), "Fund A")]);

    let j = get(&t.router, "/api/positions.json?market=hip3")
        .await
        .json();
    assert_eq!(j["market"], "hip3");
    let longs = j["longs"].as_array().unwrap();
    assert_eq!(longs.len(), 1);
    assert_eq!(longs[0]["coin"], "xyz:TSLA");
    let j = get(&t.router, "/api/positions.json?market=crypto")
        .await
        .json();
    let longs = j["longs"].as_array().unwrap();
    assert_eq!(longs.len(), 2);
    assert!(longs.iter().all(|p| p["coin"] == "BTC"));
    assert_eq!(longs[0]["label"], "Fund A");
    assert!(longs[0]["tags"].is_array());
    assert!(longs[1]["label"].is_null());
    let j = get(&t.router, "/api/positions.json").await.json();
    assert_eq!(j["market"], "all");
    assert_eq!(j["longs"].as_array().unwrap().len(), 3);
    let j = get(&t.router, "/api/positions.json?coin=xyz:TSLA&market=crypto")
        .await
        .json();
    assert!(j["longs"].as_array().unwrap().is_empty());

    let j = get(&t.router, "/api/positions/all.json?market=hip3")
        .await
        .json();
    let coins: Vec<&String> = j["coins"].as_object().unwrap().keys().collect();
    assert_eq!(coins, ["xyz:TSLA"]);
    let j = get(&t.router, "/api/positions/all.json?market=crypto")
        .await
        .json();
    let coins: Vec<&String> = j["coins"].as_object().unwrap().keys().collect();
    assert_eq!(coins, ["BTC", "ETH"]);
    assert_eq!(j["coins"]["BTC"]["longs"][0]["label"], "Fund A");

    let j = get(&t.router, "/api/positions/near_liquidation.json")
        .await
        .json();
    assert!(j["data"][0]["tags"].is_array());
    assert!(j["data"][0].get("label").is_some());

    expect_error(
        &t,
        "/api/positions.json?market=spot",
        StatusCode::BAD_REQUEST,
        "invalid_param",
    )
    .await;
    expect_error(
        &t,
        "/api/positions/all.json?market=perps",
        StatusCode::BAD_REQUEST,
        "invalid_param",
    )
    .await;
}

#[tokio::test]
async fn position_changes() {
    let t = app();
    let s = &t.store;
    label(s, &[(addr(10), "Fund A")]);
    s.whales.write().pin(addr(10), now_ms());
    // Wallet 10: BTC long 500k -> 800k, ETH short closed.
    s.upsert_account(AccountSnapshot {
        address: addr(10),
        account_value: 1_000_000.0,
        total_notional: 800_000.0,
        positions: vec![position(
            addr(10),
            "BTC",
            Side::Long,
            800_000.0,
            100_000.0,
            80_000.0,
        )],
        updated: now_ms(),
    });

    let j = get(&t.router, "/api/positions/changes.json").await.json();
    assert_eq!(j["hours"], 24);
    assert_eq!(j["count"], 2);
    let data = j["data"].as_array().unwrap();
    assert!(data.iter().all(|c| c["label"] == "Fund A"));
    assert!(data.iter().all(|c| {
        c["tags"]
            .as_array()
            .unwrap()
            .contains(&Value::from("watchlist"))
    }));
    let kinds: Vec<&str> = data.iter().map(|c| c["kind"].as_str().unwrap()).collect();
    assert!(
        kinds.contains(&"increased") && kinds.contains(&"closed"),
        "{kinds:?}"
    );

    let j = get(&t.router, "/api/positions/changes.json?kind=closed")
        .await
        .json();
    assert_eq!(j["count"], 1);
    assert_eq!(j["data"][0]["coin"], "ETH");
    let j = get(&t.router, "/api/positions/changes.json?coin=btc")
        .await
        .json();
    assert_eq!(j["count"], 1);
    let j = get(
        &t.router,
        "/api/positions/changes.json?tag=watchlist&limit=1",
    )
    .await
    .json();
    assert_eq!(j["count"], 2);
    assert_eq!(j["data"].as_array().unwrap().len(), 1);
    assert_eq!(j["truncated"], true);
    let j = get(&t.router, "/api/positions/changes.json?tag=smart")
        .await
        .json();
    assert_eq!(j["count"], 0);
    let j = get(&t.router, "/api/positions/changes.json?min_usd=350000")
        .await
        .json();
    assert_eq!(j["count"], 1, "only the 400k close");

    for uri in [
        "/api/positions/changes.json?kind=moved",
        "/api/positions/changes.json?tag=rich",
        "/api/positions/changes.json?hours=25",
        "/api/positions/changes.json?min_usd=NaN",
    ] {
        expect_error(&t, uri, StatusCode::BAD_REQUEST, "invalid_param").await;
    }
}

#[tokio::test]
async fn position_snapshots() {
    let t = app();
    label(&t.store, &[(addr(11), "Degen")]);
    // Seed: ETH short of wallet 10 (2.5 % from liquidation), BTC long of wallet 11 (2 %).
    t.store.minute_tick(now_ms());

    let j = get(&t.router, "/api/position_snapshots").await.json();
    assert_eq!(j["hours"], 24);
    assert_eq!(j["count"], 2);
    let btc = j["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["coin"] == "BTC")
        .unwrap();
    assert_eq!(btc["label"], "Degen");
    assert!(btc["tags"].is_array());
    let j = get(&t.router, "/api/position_snapshots?symbol=ETH")
        .await
        .json();
    assert_eq!(j["symbol"], "ETH");
    assert_eq!(j["count"], 1);
    let j = get(&t.router, "/api/position_snapshots?side=long")
        .await
        .json();
    assert_eq!(j["count"], 1);
    let j = get(&t.router, "/api/position_snapshots?min_distance_pct=2.2")
        .await
        .json();
    assert_eq!(j["count"], 1);
    assert_eq!(j["data"][0]["coin"], "ETH");
    let j = get(
        &t.router,
        "/api/position_snapshots?max_distance_pct=2.2&limit=5",
    )
    .await
    .json();
    assert_eq!(j["count"], 1);
    assert_eq!(j["data"][0]["coin"], "BTC");

    for (uri, status, code) in [
        (
            "/api/position_snapshots?min_distance_pct=5&max_distance_pct=1",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/position_snapshots?hours=0",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/position_snapshots?side=up",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/position_snapshots?max_distance_pct=101",
            StatusCode::BAD_REQUEST,
            "invalid_param",
        ),
        (
            "/api/position_snapshots?symbol=DOGE",
            StatusCode::NOT_FOUND,
            "unknown_coin",
        ),
    ] {
        expect_error(&t, uri, status, code).await;
    }
}

#[tokio::test]
async fn buyers_and_trade_labels() {
    let t = app();
    label(&t.store, &[(addr(3), "Big Buyer")]);
    // Seed buys: 30k (buyer 1, whale), 150k (buyer 3, whale and large), 500 (buyer 5).
    let j = get(&t.router, "/api/buyers.json").await.json();
    assert!(approx(f(&j["min_usd"]), 5_000.0));
    assert_eq!(j["count"], 2, "the 150k trade is counted once");
    assert!(approx(f(&j["total_usd"]), 180_000.0));
    assert_eq!(j["by_buyer"][0]["address"], addr(3).to_string());
    assert_eq!(j["by_buyer"][0]["label"], "Big Buyer");
    assert_eq!(j["by_buyer"][0]["tags"][0], "whale");
    assert!(
        f(&j["data"][0]["time"]) >= f(&j["data"][1]["time"]),
        "newest first"
    );
    assert_eq!(j["data"][0]["buyer_label"], "Big Buyer");
    let j = get(&t.router, "/api/buyers.json?min_usd=100000")
        .await
        .json();
    assert_eq!(j["count"], 1);
    let j = get(&t.router, "/api/buyers.json?coins=ETH").await.json();
    assert_eq!(j["count"], 0);
    assert_eq!(j["coins"][0], "ETH");
    let j = get(&t.router, "/api/buyers.json?limit=1").await.json();
    assert_eq!(j["data"].as_array().unwrap().len(), 1);
    assert_eq!(j["truncated"], true);
    let many = vec!["BTC"; 21].join(",");
    expect_error(
        &t,
        &format!("/api/buyers.json?coins={many}"),
        StatusCode::BAD_REQUEST,
        "invalid_param",
    )
    .await;

    let j = get(&t.router, "/api/large_trades.json").await.json();
    let tr = &j["data"][0];
    assert_eq!(tr["buyer_label"], "Big Buyer");
    assert!(tr["seller_label"].is_null());
    assert_eq!(tr["seller_tags"][0], "whale");
    let j = get(&t.router, "/api/whales/wallets.json").await.json();
    let w = j["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["address"] == addr(3).to_string())
        .unwrap();
    assert_eq!(w["label"], "Big Buyer");
    assert_eq!(w["tags"][0], "whale");
}

#[tokio::test]
async fn liquidations_carry_labels_when_user_known() {
    let t = app();
    label(&t.store, &[(addr(20), "Rekt")]);
    let mut l = liq(Exchange::Hyperliquid, "SOL", Side::Long, 70_000.0, 0);
    l.coin = Coin::from("ETH");
    l.user = Some(addr(20));
    t.store.ingest_liquidation(l);
    let j = get(&t.router, "/api/liquidations/1h.json").await.json();
    let data = j["data"].as_array().unwrap();
    assert_eq!(data[0]["user"], addr(20).to_string());
    assert_eq!(data[0]["label"], "Rekt");
    assert!(data[0]["tags"].as_array().unwrap().is_empty());
    assert!(data[1].get("label").is_none(), "no user, no label");
}

async fn read_until(body: &mut Body, want: &[&str], secs: u64) -> String {
    let mut seen = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    while !want.iter().all(|w| seen.contains(w)) {
        let frame = tokio::time::timeout_at(deadline, body.frame())
            .await
            .unwrap_or_else(|_| panic!("missing {want:?} in time; got: {seen}"))
            .expect("stream ended")
            .unwrap();
        if let Ok(data) = frame.into_data() {
            seen.push_str(&String::from_utf8_lossy(&data));
        }
    }
    seen
}

#[tokio::test]
async fn stream_new_topics() {
    let t = app();
    t.store.set_mids([(t.store.intern("@107"), 1.5)]);
    let req = request("GET", "/api/stream?topics=large_trades,positions,hlp,mids")
        .header("x-api-key", KEY)
        .body(Body::empty())
        .unwrap();
    let resp = t.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let mut body = resp.into_body();

    // The first mids event carries every coin.
    let seen = read_until(&mut body, &["event: mids"], 5).await;
    assert!(seen.contains("\"xyz:TSLA\":250"), "{seen}");
    assert!(!seen.contains("@107"), "spot keys are skipped: {seen}");

    let s = &t.store;
    s.ingest_trade(hldl_core::Trade {
        coin: s.intern("ETH"),
        side: hldl_core::TradeSide::Sell,
        px: 4_000.0,
        sz: 50.0,
        notional: 200_000.0,
        time: now_ms(),
        tid: 99,
        hash: None,
        buyer: Some(addr(7)),
        seller: Some(addr(8)),
    });
    s.upsert_account(AccountSnapshot {
        address: addr(11),
        account_value: 300_000.0,
        total_notional: 0.0,
        positions: vec![],
        updated: now_ms(),
    });
    s.upsert_hlp_strategy(strategy(
        40,
        vec![position(
            addr(40),
            "BTC",
            Side::Long,
            1_000.0,
            100_000.0,
            50_000.0,
        )],
    ));
    let base = minute(now_ms());
    s.hlp.write().sample(base - 2 * MIN, None, None);
    s.upsert_hlp_strategy(strategy(
        40,
        vec![position(
            addr(40),
            "BTC",
            Side::Short,
            1_000.0,
            100_000.0,
            150_000.0,
        )],
    ));
    s.minute_tick(now_ms());
    s.set_mids([(s.intern("ETH"), 4_001.0)]);

    let seen = read_until(
        &mut body,
        &[
            "event: large_trade",
            "event: position_change",
            "event: hlp_flip",
            "\"ETH\":4001",
        ],
        5,
    )
    .await;
    assert!(seen.contains("\"tid\":99"), "{seen}");
    assert!(seen.contains("\"kind\":\"closed\""), "{seen}");
    // The later mids batch holds only the coin that changed.
    let last_mids = seen.rsplit("event: mids").next().unwrap();
    let line = last_mids.lines().find(|l| l.starts_with("data:")).unwrap();
    assert!(!line.contains("BTC") && !line.contains("TSLA"), "{line}");
    assert!(!seen.contains("event: whale_trade"), "topic not requested");
}

#[tokio::test]
async fn metrics_disabled_is_404() {
    let t = app();
    let r = get(&t.router, "/metrics").await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    assert_eq!(r.code(), "not_found");
}

#[tokio::test]
async fn metrics_enabled_serves_prometheus_text() {
    let cfg = ServerConfig {
        metrics: true,
        ..test_config()
    };
    let t = app_with(cfg, true);
    t.store.feeds.connected("hyperliquid_trades");
    t.store.feeds.message("hyperliquid_trades", now_ms());
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
    assert_eq!(
        get(&t.router, "/api/cvd/DOGE").await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get_anon(&t.router, "/metrics").await.status,
        StatusCode::UNAUTHORIZED,
        "authenticated like the API"
    );

    let r = get(&t.router, "/metrics").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(
        r.headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/plain; version=0.0.4")
    );
    let text = String::from_utf8(r.body.to_vec()).unwrap();
    for want in [
        "# TYPE hldl_http_requests_total counter",
        "hldl_http_requests_total{route=\"/api/trades.json\",status=\"2xx\"} 1",
        "hldl_http_requests_total{route=\"/api/cvd/{coin}\",status=\"4xx\"} 1",
        "hldl_http_requests_total{route=\"/metrics\",status=\"4xx\"} 1",
        "# TYPE hldl_http_request_duration_seconds summary",
        "hldl_http_request_duration_seconds_count{route=\"/api/trades.json\"} 1",
        "hldl_feed_messages_total{feed=\"hyperliquid_trades\"} 1",
        "hldl_feed_connected{feed=\"hyperliquid_trades\"} 1",
        "hldl_upstream_budget_remaining ",
        "hldl_open_streams 0",
        "hldl_store_items{store=\"liquidations\"} 6",
        "hldl_store_items{store=\"tracked_accounts\"} 2",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    assert!(!text.contains("DOGE"), "raw paths are never labels");
}

fn snap(coin: &str, side: Side, distance: f64, time: Millis) -> NearLiqSnapshot {
    NearLiqSnapshot {
        time,
        address: addr(30),
        coin: Coin::from(coin),
        side,
        size: 1.0,
        notional: 50_000.0,
        entry_px: 100.0,
        mark_px: 100.0,
        liquidation_px: 100.0 - distance,
        distance_pct: distance,
    }
}

#[tokio::test]
async fn position_snapshots_cache_one_list_per_symbol() {
    let t = app();
    let now = now_ms();
    {
        // Oldest first, as the minute tick pushes them.
        let mut ring = t.store.near_liq.write();
        ring.push(snap("BTC", Side::Long, 3.0, now - 5 * 60 * MIN));
        ring.push(snap("ETH", Side::Short, 4.0, now - 3 * 60 * MIN));
        ring.push(snap("BTC", Side::Long, 1.0, now - 10 * MIN));
    }
    let count = |j: Value| j["count"].as_u64().unwrap();
    assert_eq!(
        count(
            get(&t.router, "/api/position_snapshots?hours=1")
                .await
                .json()
        ),
        1
    );
    assert_eq!(
        count(
            get(&t.router, "/api/position_snapshots?hours=4")
                .await
                .json()
        ),
        2
    );
    assert_eq!(
        count(get(&t.router, "/api/position_snapshots").await.json()),
        3
    );
    assert_eq!(
        count(
            get(
                &t.router,
                "/api/position_snapshots?hours=6&symbol=BTC&side=long"
            )
            .await
            .json()
        ),
        2
    );
    for h in 1..=24 {
        let r = get(&t.router, &format!("/api/position_snapshots?hours={h}")).await;
        assert_eq!(r.status, StatusCode::OK);
        let r = get(
            &t.router,
            &format!("/api/position_snapshots?hours={h}&symbol=BTC"),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK);
    }
    t.state.caches.snapshots.run_pending_tasks().await;
    let mut keys: Vec<String> = t
        .state
        .caches
        .snapshots
        .iter()
        .map(|(k, _)| (*k).clone())
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        ["nearliq|", "nearliq|BTC"],
        "hours is not part of the key"
    );
}

#[tokio::test]
async fn hlp_deltas_snap_hours_to_few_cache_keys() {
    let t = app();
    let j = get(&t.router, "/api/hlp/deltas?hours=2").await.json();
    assert_eq!(j["hours"], 6);
    let j = get(&t.router, "/api/hlp/deltas?hours=100").await.json();
    assert_eq!(j["hours"], 168);
    // A spread of values within the per-key burst.
    for h in [
        1, 2, 5, 6, 7, 11, 12, 13, 23, 24, 25, 48, 71, 72, 73, 100, 150, 167, 168,
    ] {
        let r = get(&t.router, &format!("/api/hlp/deltas?hours={h}")).await;
        assert_eq!(r.status, StatusCode::OK);
    }
    t.state.caches.views.run_pending_tasks().await;
    let n = t
        .state
        .caches
        .views
        .iter()
        .filter(|(k, _)| k.starts_with("hlp_deltas|"))
        .count();
    assert!(n <= 6, "{n} cached delta views");
}

#[tokio::test]
async fn liquidator_status_uses_newest_hyperliquid_liquidation() {
    let t = app_with(test_config(), false);
    t.store.ingest_liquidation(liq(
        Exchange::Hyperliquid,
        "BTC",
        Side::Long,
        5_000.0,
        2 * 24 * 60 * MIN,
    ));
    for _ in 0..1_000 {
        t.store
            .ingest_liquidation(liq(Exchange::Binance, "BTC", Side::Short, 1_000.0, MIN));
    }
    let j = get(&t.router, "/api/hlp/liquidators/status").await.json();
    let want = t.store.last_hl_liquidation.read().as_ref().unwrap().time;
    assert_eq!(j["last_liquidation"].as_i64(), Some(want));
    assert_eq!(j["windows"]["24h"]["count"], 0);
}

#[tokio::test]
async fn mids_streams_share_one_ticker() {
    let t = app();
    assert!(!t.state.mids.started());
    let open = || {
        request("GET", "/api/stream?topics=mids")
            .header("x-api-key", KEY)
            .body(Body::empty())
            .unwrap()
    };
    let mut a = t.router.clone().oneshot(open()).await.unwrap().into_body();
    let mut b = t.router.clone().oneshot(open()).await.unwrap().into_body();
    assert!(t.state.mids.started());
    for body in [&mut a, &mut b] {
        let seen = read_until(body, &["event: mids"], 5).await;
        assert!(
            seen.contains("\"BTC\":100000"),
            "full snapshot first: {seen}"
        );
    }
    t.store.set_mids([(t.store.intern("ETH"), 4_002.0)]);
    let (sa, sb) = (
        read_until(&mut a, &["\"ETH\":4002"], 5).await,
        read_until(&mut b, &["\"ETH\":4002"], 5).await,
    );
    for seen in [sa, sb] {
        let line = seen
            .rsplit("event: mids")
            .next()
            .unwrap()
            .lines()
            .find(|l| l.starts_with("data:"))
            .unwrap()
            .to_owned();
        assert!(!line.contains("BTC"), "only the changed coin: {line}");
    }
}
