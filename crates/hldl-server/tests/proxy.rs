//! Cached proxy path against a mock Hyperliquid info server on 127.0.0.1.
//!
//! Ignored by default: it binds a local TCP port, which some sandboxes
//! forbid. Run with `cargo test -p hldl-server --test proxy -- --ignored`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{Router, http::StatusCode, routing::post};
use common::*;
use hldl_server::ServerConfig;

async fn mock_upstream(calls: Arc<AtomicUsize>) -> String {
    let app = Router::new().route(
        "/info",
        post(move |body: String| {
            let calls = Arc::clone(&calls);
            async move {
                assert!(body.contains("l2Book"), "{body}");
                calls.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(200)).await;
                (
                    [("content-type", "application/json")],
                    r#"{"coin":"BTC","time":1,"levels":[[{"px":"99999","sz":"1","n":1}],[{"px":"100001","sz":"2","n":1}]]}"#,
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/info")
}

#[tokio::test]
#[ignore = "binds 127.0.0.1:0; blocked in sandboxed runs"]
async fn orderbook_is_cached_and_coalesced() {
    let calls = Arc::new(AtomicUsize::new(0));
    let url = mock_upstream(Arc::clone(&calls)).await;
    let cfg = ServerConfig {
        sources: offline_sources(&url),
        ..test_config()
    };
    let t = app_with(cfg, true);

    let mut tasks = Vec::new();
    for _ in 0..8 {
        let router = t.router.clone();
        tasks.push(tokio::spawn(async move {
            get(&router, "/api/orderbook/BTC").await
        }));
    }
    for task in tasks {
        let r = task.await.unwrap();
        assert_eq!(
            r.status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&r.body)
        );
        assert_eq!(r.json()["coin"], "BTC");
    }
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "concurrent requests coalesce"
    );

    assert_eq!(
        get(&t.router, "/api/orderbook/BTC").await.status,
        StatusCode::OK
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "served from cache inside the TTL"
    );

    tokio::time::sleep(Duration::from_millis(1_200)).await;
    assert_eq!(
        get(&t.router, "/api/orderbook/BTC").await.status,
        StatusCode::OK
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2, "refetched after the TTL");
}
