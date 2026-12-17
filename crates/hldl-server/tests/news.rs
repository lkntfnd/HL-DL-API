//! News, X posts and price buckets: endpoint shapes, validation, SSE topics and configuration.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{sync::Arc, time::Duration};

use axum::body::Body;
use clap::Parser;
use common::*;
use hldl_core::{NewsCategory, NewsItem, XPost, XReason, now_ms};
use hldl_server::{Cli, Command as Cmd};
use http_body_util::BodyExt;
use tower::ServiceExt;

fn news_item(n: u32, category: NewsCategory, published: i64) -> NewsItem {
    NewsItem {
        id: Arc::from(format!("{n:016x}")),
        source: Arc::from(if category == NewsCategory::Crypto {
            "CoinDesk"
        } else {
            "WSJ Markets"
        }),
        category,
        title: Arc::from(format!("Headline {n}")),
        url: Arc::from(format!("https://example.com/{n}")),
        published,
        summary: n.is_multiple_of(2).then(|| Arc::from("Summary")),
    }
}

#[tokio::test]
async fn news_lists_newest_first_with_filters() {
    let t = app();
    let now = now_ms();
    {
        let mut news = t.store.news.write();
        news.register_source("CoinDesk", NewsCategory::Crypto);
        news.register_source("WSJ Markets", NewsCategory::Markets);
        news.record_fetch("CoinDesk", true, now);
    }
    t.store
        .ingest_news(news_item(1, NewsCategory::Crypto, now - 3 * MIN), now);
    t.store
        .ingest_news(news_item(2, NewsCategory::Markets, now - 2 * MIN), now);
    t.store
        .ingest_news(news_item(3, NewsCategory::Crypto, now - MIN), now);

    let j = get(&t.router, "/api/news").await.json();
    let titles: Vec<&str> = j["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Headline 3", "Headline 2", "Headline 1"]);
    let first = &j["items"][0];
    assert_eq!(first["source"], "CoinDesk");
    assert_eq!(first["category"], "crypto");
    assert_eq!(first["url"], "https://example.com/3");
    assert_eq!(first["published"], now - MIN);
    assert!(first["summary"].is_null());
    assert_eq!(j["items"][1]["summary"], "Summary");
    assert_eq!(first["id"], "0000000000000003");

    let j = get(&t.router, "/api/news?category=markets").await.json();
    assert_eq!(j["items"].as_array().unwrap().len(), 1);
    let since = now - 2 * MIN;
    let j = get(
        &t.router,
        &format!("/api/news?category=all&limit=1&since={since}"),
    )
    .await
    .json();
    assert_eq!(j["items"][0]["title"], "Headline 3");
    assert_eq!(j["items"].as_array().unwrap().len(), 1);

    for bad in [
        "/api/news?category=stocks",
        "/api/news?limit=0",
        "/api/news?limit=201",
        "/api/news?since=abc",
    ] {
        let r = get(&t.router, bad).await;
        assert_eq!(r.status, 400, "{bad}");
    }

    let j = get(&t.router, "/api/news/sources").await.json();
    assert_eq!(j["sources"][0]["name"], "CoinDesk");
    assert_eq!(j["sources"][0]["category"], "crypto");
    assert_eq!(j["sources"][0]["ok"], true);
    assert_eq!(j["sources"][0]["last_fetch"], now);
    assert_eq!(j["sources"][0]["items"], 2);
    assert_eq!(j["sources"][1]["ok"], false);
    assert!(j["sources"][1]["last_fetch"].is_null());
    assert_eq!(j["sources"][1]["items"], 1);
}

fn x_post(id: &str, likes: u64, created: i64) -> XPost {
    XPost {
        id: Arc::from(id),
        author: Arc::from("Alice"),
        handle: Arc::from("alice"),
        text: Arc::from("BTC"),
        url: Arc::from(format!("https://x.com/alice/status/{id}")),
        created,
        likes,
        reposts: 1,
        replies: 2,
        quotes: 3,
        views: (likes > 10).then_some(1_000),
        engagement: XPost::score(likes, 1, 2, 3, (likes > 10).then_some(1_000)),
    }
}

#[tokio::test]
async fn x_posts_report_no_token_then_rank() {
    let t = app();
    let j = get(&t.router, "/api/x/posts").await.json();
    assert_eq!(
        j,
        serde_json::json!({"enabled": false, "reason": "no_token", "items": []})
    );

    let t = app();
    {
        let mut x = t.store.x.write();
        x.enabled = true;
        x.reason = None;
    }
    let now = now_ms();
    t.store.ingest_x_post(x_post("1", 5, now - MIN), now);
    t.store.ingest_x_post(x_post("2", 50, now - 2 * MIN), now);
    let j = get(&t.router, "/api/x/posts?sort=engagement&limit=10")
        .await
        .json();
    assert_eq!(
        (j["enabled"].clone(), j["reason"].clone()),
        (true.into(), serde_json::Value::Null)
    );
    let top = &j["items"][0];
    assert_eq!(top["id"], "2");
    assert_eq!(top["engagement"], 50 + 1 + 2 + 3 + 10);
    assert_eq!(top["views"], 1_000);
    assert_eq!(top["handle"], "alice");
    assert_eq!(top["url"], "https://x.com/alice/status/2");
    assert_eq!(top["created"], now - 2 * MIN);
    assert!(j["items"][1]["views"].is_null());
    let j = get(&t.router, "/api/x/posts?sort=recent").await.json();
    assert_eq!(j["items"][0]["id"], "1");
    for bad in ["/api/x/posts?sort=likes", "/api/x/posts?limit=101"] {
        assert_eq!(get(&t.router, bad).await.status, 400, "{bad}");
    }

    t.store.x.write().reason = Some(XReason::Error);
    let j = get(&t.router, "/api/x/posts?limit=1").await.json();
    assert_eq!(j["reason"], "error");
    assert_eq!(j["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn volume_profile_rebuckets_seeded_trades() {
    let start = now_ms();
    let t = app();
    let j = get(&t.router, "/api/volume_profile/BTC?window=15m&buckets=10")
        .await
        .json();
    let end = now_ms();
    let covered = j["covered_from"].as_i64().unwrap();
    assert!(
        (start - 3_000..=end - 3_000).contains(&covered),
        "the oldest seeded trade is 3 s before seeding: {covered}"
    );
    assert_eq!(j["coin"], "BTC");
    assert_eq!(j["window"], "15m");
    assert_eq!(j["mark"], 100_000.0);
    let rows = j["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 10);
    // The three seeded buys (180,500 USD at 100,000) share one 1 bp cell, spread over 10 rows.
    for r in rows {
        assert!(approx(r["buy_usd"].as_f64().unwrap(), 18_050.0), "{r}");
        assert_eq!(r["sell_usd"], 0.0);
    }
    let size = j["bucket_size"].as_f64().unwrap();
    assert!((size - 1.0).abs() < 0.01, "{size}");
    let prices: Vec<f64> = rows.iter().map(|r| r["price"].as_f64().unwrap()).collect();
    assert!(prices.windows(2).all(|w| w[0] < w[1]));
    assert!((prices[0] - 99_995.0).abs() < 10.0, "{}", prices[0]);

    let j = get(&t.router, "/api/volume_profile/eth").await.json();
    assert_eq!(
        (j["coin"].clone(), j["window"].clone()),
        ("ETH".into(), "1h".into())
    );
    assert_eq!(j["rows"], serde_json::json!([]));
    assert_eq!(j["bucket_size"], 0.0);
    assert!(j["covered_from"].is_null());

    for (uri, status, code) in [
        ("/api/volume_profile/BTC?buckets=9", 400, "invalid_param"),
        ("/api/volume_profile/BTC?buckets=201", 400, "invalid_param"),
        (
            "/api/volume_profile/BTC?window=2h",
            400,
            "window_not_allowed",
        ),
        (
            "/api/volume_profile/BTC?window=bogus",
            400,
            "invalid_window",
        ),
        ("/api/volume_profile/NOPE", 404, "unknown_coin"),
    ] {
        let r = get(&t.router, uri).await;
        assert_eq!(
            (r.status.as_u16(), r.code().as_str()),
            (status, code),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn stream_carries_news_and_x_topics() {
    let t = app();
    let req = request("GET", "/api/stream?topics=news,x")
        .header("x-api-key", KEY)
        .body(Body::empty())
        .unwrap();
    let resp = t.router.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), 200);
    let mut body = resp.into_body();
    let now = now_ms();
    t.store.ingest_liquidation(liq(
        hldl_core::Exchange::Okx,
        "BTC",
        hldl_core::Side::Short,
        1.0,
        0,
    ));
    t.store
        .ingest_news(news_item(7, NewsCategory::Crypto, now), now);
    t.store.ingest_x_post(x_post("77", 1, now), now);
    let mut seen = String::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !(seen.contains("event: news") && seen.contains("event: x_post")) {
        let frame = tokio::time::timeout_at(deadline, body.frame())
            .await
            .expect("no SSE frame in time")
            .expect("stream ended")
            .unwrap();
        if let Ok(data) = frame.into_data() {
            seen.push_str(&String::from_utf8_lossy(&data));
        }
    }
    assert!(seen.contains("\"title\":\"Headline 7\""), "{seen}");
    assert!(seen.contains("\"id\":\"77\""), "{seen}");
    assert!(!seen.contains("event: liquidation"), "{seen}");
}

fn serve_config(args: &[&str]) -> Result<hldl_server::ServerConfig, String> {
    let mut argv = vec!["hldl-server", "serve", "--allow-no-auth"];
    argv.extend_from_slice(args);
    let cli = Cli::try_parse_from(argv).map_err(|e| e.to_string())?;
    match cli.into_command() {
        Cmd::Serve(a) => a.into_config().map_err(|e| e.to_string()),
        other => panic!("unexpected command {other:?}"),
    }
}

// Assumes no HLDL_* variables are set in the test environment.
#[test]
fn news_and_x_configuration() {
    let c = serve_config(&[]).unwrap();
    assert!(c.sources.news);
    assert_eq!(
        c.sources.news_feeds.len(),
        hldl_sources::DEFAULT_FEEDS.len()
    );
    assert!(c.sources.x.is_none());

    let c = serve_config(&[
        "--news=false",
        "--news-feeds",
        "Local|markets|https://feeds.example/rss",
        "--x-bearer-token",
        "AAAAsecretTOKEN",
        "--x-query",
        "hyperliquid",
        "--x-poll-mins",
        "15",
    ])
    .unwrap();
    assert!(!c.sources.news);
    assert_eq!(c.sources.news_feeds[0].name, "Local");
    let x = c.sources.x.as_ref().unwrap();
    assert_eq!(
        (x.query.as_str(), x.poll_every.as_secs()),
        ("hyperliquid", 900)
    );
    assert!(!format!("{:?}", c.sources).contains("secret"));
    assert!(!format!("{c:?}").contains("secret"));

    let e = serve_config(&["--news-feeds", "Bad|crypto|http://evil.example/rss"]).unwrap_err();
    assert!(e.contains("HLDL_NEWS_FEEDS entry 1"), "{e}");
    let e = serve_config(&["--x-bearer-token", "has space", "--x-poll-mins", "30"]).unwrap_err();
    assert!(
        e.contains("HLDL_X_BEARER_TOKEN") && !e.contains("has space"),
        "{e}"
    );
    let e = serve_config(&["--x-bearer-token", "tok", "--x-poll-mins", "1"]).unwrap_err();
    assert!(e.contains("HLDL_X_POLL_MINS"), "{e}");
    assert!(
        serve_config(&["--x-bearer-token", ""])
            .unwrap()
            .sources
            .x
            .is_none()
    );
}
