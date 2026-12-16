//! Authentication, rate limits, method and header policy.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{net::SocketAddr, num::NonZeroU32};

use axum::{body::Body, extract::ConnectInfo, http::StatusCode};
use common::*;
use hldl_server::{
    ServerConfig,
    config::{CorsOrigins, RateConfig},
};

#[tokio::test]
async fn health_is_public_and_well_formed() {
    let t = app();
    let r = get_anon(&t.router, "/health").await;
    assert_eq!(r.status, StatusCode::OK);
    let j = r.json();
    assert!(matches!(j["status"].as_str(), Some("ok" | "degraded")));
    assert!(j["uptime_secs"].is_i64() || j["uptime_secs"].is_u64());
    assert!(j["feeds"].is_array());
    let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 3, "only status, uptime_secs, feeds: {keys:?}");
    assert!(j.get("version").is_none() && j.get("hl_budget_remaining").is_none());
    let p = get_anon(&t.router, "/api/poly/health").await;
    assert_eq!(p.status, StatusCode::OK);
    assert!(p.json()["status"].is_string());
}

#[tokio::test]
async fn status_is_authenticated_and_has_build_details() {
    let t = app();
    assert_eq!(
        get_anon(&t.router, "/api/status.json").await.status,
        StatusCode::UNAUTHORIZED
    );
    let j = get(&t.router, "/api/status.json").await.json();
    assert_eq!(j["version"], env!("CARGO_PKG_VERSION"));
    assert!(j["hl_budget_remaining"].is_u64());
    assert!(j["hl_budget_per_min"].is_u64());
    assert!(j["feeds"].is_array());
    assert_eq!(j["open_streams"], 0);
}

#[tokio::test]
async fn missing_and_wrong_keys_are_401() {
    let t = app();
    let r = get_anon(&t.router, "/api/trades.json").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.code(), "missing_api_key");
    assert!(r.json()["error"].is_string());

    let req = request("GET", "/api/trades.json")
        .header("x-api-key", "hldl_wrong")
        .body(Body::empty())
        .unwrap();
    let r = send(&t.router, req).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.code(), "invalid_api_key");

    let long = "k".repeat(300);
    let req = request("GET", "/api/trades.json")
        .header("x-api-key", long)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&t.router, req).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn header_and_bearer_keys_are_accepted() {
    let t = app();
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
    let req = request("GET", "/api/trades.json")
        .header("authorization", format!("Bearer {KEY}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&t.router, req).await.status, StatusCode::OK);
}

#[tokio::test]
async fn query_key_rejected_by_default_and_accepted_when_enabled() {
    let uri = format!("/api/trades.json?api_key={KEY}");
    let t = app();
    let r = get_anon(&t.router, &uri).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.code(), "query_key_disabled");

    let cfg = ServerConfig {
        allow_query_key: true,
        ..test_config()
    };
    let t = app_with(cfg, true);
    assert_eq!(get_anon(&t.router, &uri).await.status, StatusCode::OK);
}

#[tokio::test]
async fn failed_auth_lockout_spares_valid_keys() {
    let t = app();
    let from = |ip: [u8; 4]| ConnectInfo(SocketAddr::from((ip, 1234)));
    let attempt = |ip: [u8; 4], key: &str| {
        request("GET", "/api/trades.json")
            .extension(from(ip))
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap()
    };
    let mut statuses = Vec::new();
    for _ in 0..11 {
        statuses.push(send(&t.router, attempt([198, 51, 100, 7], "hldl_guess")).await);
    }
    assert!(
        statuses[..10]
            .iter()
            .all(|r| r.status == StatusCode::UNAUTHORIZED)
    );
    let limited = &statuses[10];
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(limited.code(), "auth_rate_limited");
    assert!(limited.headers.contains_key("retry-after"));

    // A valid key from the locked IP still passes.
    assert_eq!(
        send(&t.router, attempt([198, 51, 100, 7], KEY))
            .await
            .status,
        StatusCode::OK
    );
    // A wrong key from the locked IP stays 429.
    assert_eq!(
        send(&t.router, attempt([198, 51, 100, 7], "hldl_guess2"))
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
    // Other clients are unaffected.
    assert_eq!(
        send(&t.router, attempt([198, 51, 100, 8], "hldl_guess"))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn global_failed_auth_ceiling() {
    let cfg = ServerConfig {
        auth_fail_global_per_min: NonZeroU32::new(3).unwrap(),
        ..test_config()
    };
    let t = app_with(cfg, false);
    let mut last = None;
    for i in 1..=4u8 {
        let req = request("GET", "/api/trades.json")
            .extension(ConnectInfo(SocketAddr::from(([203, 0, 113, i], 1))))
            .header("x-api-key", "hldl_guess")
            .body(Body::empty())
            .unwrap();
        last = Some(send(&t.router, req).await);
    }
    let last = last.unwrap();
    assert_eq!(last.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(last.code(), "auth_rate_limited");
    // Valid keys are unaffected by the ceiling.
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn keyless_api_requests_are_rate_limited() {
    let t = app_with(test_config(), false);
    let mut codes = Vec::new();
    for _ in 0..500 {
        codes.push(get_anon(&t.router, "/api/trades.json").await.status);
    }
    assert_eq!(codes[0], StatusCode::UNAUTHORIZED);
    assert!(codes.contains(&StatusCode::TOO_MANY_REQUESTS));
    let first_429 = codes
        .iter()
        .position(|c| *c == StatusCode::TOO_MANY_REQUESTS)
        .unwrap();
    assert!(first_429 <= 31, "public burst is 30, got {first_429}");
    // Keyed requests from the same IP are not affected.
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn api_routes_have_a_per_ip_limit() {
    let cfg = ServerConfig {
        api_ip_rate: RateConfig {
            per_min: NonZeroU32::new(1).unwrap(),
            burst: NonZeroU32::new(2).unwrap(),
        },
        ..test_config()
    };
    let t = app_with(cfg, true);
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
    assert_eq!(
        get_with(&t.router, "/api/prices", KEY2).await.status,
        StatusCode::OK
    );
    let r = get(&t.router, "/api/trades.json").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(r.headers.contains_key("retry-after"));
}

#[tokio::test]
async fn per_key_rate_limit_returns_429_with_retry_after() {
    let cfg = ServerConfig {
        rate: RateConfig {
            per_min: NonZeroU32::new(2).unwrap(),
            burst: NonZeroU32::new(2).unwrap(),
        },
        ..test_config()
    };
    let t = app_with(cfg, true);
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
    assert_eq!(get(&t.router, "/api/prices").await.status, StatusCode::OK);
    let r = get(&t.router, "/api/trades.json").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.code(), "rate_limited");
    let secs: u64 = r.headers["retry-after"].to_str().unwrap().parse().unwrap();
    assert!((1..=60).contains(&secs));
}

#[tokio::test]
async fn public_routes_are_rate_limited_per_ip() {
    let cfg = ServerConfig {
        public_rate: RateConfig {
            per_min: NonZeroU32::new(1).unwrap(),
            burst: NonZeroU32::new(1).unwrap(),
        },
        ..test_config()
    };
    let t = app_with(cfg, false);
    assert_eq!(get_anon(&t.router, "/health").await.status, StatusCode::OK);
    let r = get_anon(&t.router, "/health").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(r.headers.contains_key("retry-after"));
}

#[tokio::test]
async fn only_get_and_head_are_allowed() {
    let t = app();
    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        let req = request(method, "/api/trades.json")
            .header("x-api-key", KEY)
            .body(Body::from("{}"))
            .unwrap();
        let r = send(&t.router, req).await;
        assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        assert_eq!(r.code(), "method_not_allowed");
        assert_eq!(r.headers["allow"], "GET, HEAD");
    }
    let req = request("HEAD", "/api/trades.json")
        .header("x-api-key", KEY)
        .body(Body::empty())
        .unwrap();
    let r = send(&t.router, req).await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.body.is_empty());
}

#[tokio::test]
async fn unknown_paths_are_json_404() {
    let t = app();
    for uri in ["/nope", "/api/nope", "/api/liquidations/1h"] {
        let r = get(&t.router, uri).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(r.code(), "not_found");
        assert_eq!(r.headers["content-type"], "application/json");
    }
}

#[tokio::test]
async fn security_headers_on_every_response() {
    let t = app();
    let ok = get(&t.router, "/api/trades.json").await;
    let unauthorized = get_anon(&t.router, "/api/trades.json").await;
    let missing = get_anon(&t.router, "/missing").await;
    let health = get_anon(&t.router, "/health").await;
    for r in [&ok, &unauthorized, &missing, &health] {
        assert_eq!(r.headers["x-content-type-options"], "nosniff");
        assert_eq!(r.headers["x-frame-options"], "DENY");
        assert_eq!(r.headers["referrer-policy"], "no-referrer");
        assert_eq!(
            r.headers["content-security-policy"],
            "default-src 'none'; frame-ancestors 'none'"
        );
        assert_eq!(r.headers["cache-control"], "no-store");
        assert!(!r.headers.contains_key("access-control-allow-origin"));
    }
}

#[tokio::test]
async fn cors_only_when_configured() {
    let cfg = ServerConfig {
        cors: CorsOrigins::List(vec!["https://app.example".parse().unwrap()]),
        ..test_config()
    };
    let t = app_with(cfg, true);
    let req = request("GET", "/api/trades.json")
        .header("x-api-key", KEY)
        .header("origin", "https://app.example")
        .body(Body::empty())
        .unwrap();
    let r = send(&t.router, req).await;
    assert_eq!(
        r.headers["access-control-allow-origin"],
        "https://app.example"
    );
    let req = request("GET", "/api/trades.json")
        .header("x-api-key", KEY)
        .header("origin", "https://evil.example")
        .body(Body::empty())
        .unwrap();
    assert!(
        !send(&t.router, req)
            .await
            .headers
            .contains_key("access-control-allow-origin")
    );
}

#[tokio::test]
async fn no_auth_mode_serves_without_keys() {
    let cfg = ServerConfig {
        key_hashes: Vec::new(),
        allow_no_auth: true,
        ..test_config()
    };
    let t = app_with(cfg, true);
    assert_eq!(
        get_anon(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn no_keys_without_allow_no_auth_refuses_everything() {
    let cfg = ServerConfig {
        key_hashes: Vec::new(),
        ..test_config()
    };
    let t = app_with(cfg, true);
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn forwarded_for_only_from_trusted_proxies() {
    let cfg = ServerConfig {
        trust_proxy: true,
        trusted_proxies: vec![
            "192.0.2.0/24".parse().unwrap(),
            "10.0.0.0/8".parse().unwrap(),
        ],
        auth_fail_per_min: NonZeroU32::new(1).unwrap(),
        ..test_config()
    };
    let t = app_with(cfg, false);
    let bad = |peer: [u8; 4], xff: &'static str| {
        request("GET", "/api/trades.json")
            .extension(ConnectInfo(SocketAddr::from((peer, 1))))
            .header("x-forwarded-for", xff)
            .header("x-api-key", "hldl_guess")
            .body(Body::empty())
            .unwrap()
    };
    // Trusted peer: the rightmost untrusted hop is the client; the
    // spoofable left entries and trusted hops do not matter.
    assert_eq!(
        send(
            &t.router,
            bad([192, 0, 2, 1], "1.1.1.1, 203.0.113.9, 10.0.0.5")
        )
        .await
        .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&t.router, bad([192, 0, 2, 1], "2.2.2.2, 203.0.113.9"))
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        send(&t.router, bad([192, 0, 2, 1], "203.0.113.10"))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    // Untrusted peer: the header is ignored and the peer is the client.
    assert_eq!(
        send(&t.router, bad([198, 51, 100, 1], "203.0.113.11"))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&t.router, bad([198, 51, 100, 1], "203.0.113.12"))
            .await
            .status,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn ipv6_clients_share_a_slash_56_limit() {
    let cfg = ServerConfig {
        auth_fail_per_min: NonZeroU32::new(1).unwrap(),
        ..test_config()
    };
    let t = app_with(cfg, false);
    let bad = |ip: &str| {
        let ip: std::net::IpAddr = ip.parse().unwrap();
        request("GET", "/api/trades.json")
            .extension(ConnectInfo(SocketAddr::new(ip, 1)))
            .header("x-api-key", "hldl_guess")
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(
        send(&t.router, bad("2001:db8:0:100::1")).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        send(&t.router, bad("2001:db8:0:1ff:ffff::2")).await.status,
        StatusCode::TOO_MANY_REQUESTS,
        "same /56"
    );
    assert_eq!(
        send(&t.router, bad("2001:db8:0:200::1")).await.status,
        StatusCode::UNAUTHORIZED,
        "next /56"
    );
}
