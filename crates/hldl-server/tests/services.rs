//! Optional services wired into the server: persistence, alerts and the
//! served OpenAPI document.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{sync::Arc, time::Duration};

use axum::http::StatusCode;
use common::*;
use hldl_alerts::AlertsConfig;
use hldl_core::{Exchange, Side, Store, StoreConfig};
use hldl_server::{
    AppState, ServerConfig, Services,
    persist::{self, PersistConfig, RestoreOutcome},
};
use hldl_sources::InfoClient;
use serde_json::Value;
use tokio::sync::watch;

const HOOK_URL: &str = "http://127.0.0.1:9/private-hook-path";
const HOOK_SECRET: &str = "hook-secret-0123456789abcdef";

const RULES: &str = r#"
[[channel]]
name = "test-hook"
kind = "webhook"
url_env = "T_HOOK_URL"
secret_env = "T_HOOK_SECRET"

[[rule]]
name = "all-liquidations"
kind = "liquidation"
channels = ["test-hook"]
cooldown_secs = 0

[[rule]]
name = "paused"
kind = "hlp_flip"
channels = ["test-hook"]
enabled = false
"#;

fn alerts_cfg() -> AlertsConfig {
    AlertsConfig::parse_with_env(RULES, |k| match k {
        "T_HOOK_URL" => Some(HOOK_URL.to_owned()),
        "T_HOOK_SECRET" => Some(HOOK_SECRET.to_owned()),
        _ => None,
    })
    .unwrap()
}

/// An app over `store` with the given services (no feeds, unreachable upstream).
fn app_over(store: Arc<Store>, services: Services, shutdown: watch::Receiver<bool>) -> TestApp {
    let cfg: ServerConfig = test_config();
    let info = Arc::new(InfoClient::new(&cfg.sources).unwrap());
    let state = AppState::with_services(cfg, Arc::clone(&store), info, shutdown, services);
    let (tx, _) = watch::channel(false);
    TestApp {
        router: hldl_server::router(state.clone()),
        store,
        state,
        shutdown: tx,
    }
}

async fn wait_for(mut check: impl AsyncFnMut() -> bool, what: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !check().await {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn alerts_routes_when_off() {
    let t = app();
    let j = get(&t.router, "/api/alerts/rules.json").await.json();
    assert_eq!(j["enabled"], false);
    assert_eq!(j["rules"], Value::Array(vec![]));
    assert_eq!(j["channels"], Value::Array(vec![]));
    let j = get(&t.router, "/api/alerts/recent.json").await.json();
    assert_eq!(j["enabled"], false);
    assert_eq!(j["count"], 0);
    let j = get(&t.router, "/api/alerts/stats.json").await.json();
    assert_eq!(j["enabled"], false);
    assert_eq!(j["fired"], 0);
    assert_eq!(j["channels"], Value::Array(vec![]));
    let r = get(&t.router, "/api/alerts/recent.json?limit=abc").await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        get_anon(&t.router, "/api/alerts/rules.json").await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn alerts_routes_when_on() {
    let store = Arc::new(Store::new(StoreConfig::default()));
    seed_store(&store);
    let (tx, rx) = watch::channel(false);
    let alerts = hldl_alerts::spawn(Arc::clone(&store), alerts_cfg(), rx.clone());
    let t = app_over(
        Arc::clone(&store),
        Services {
            persist: None,
            alerts: Some(alerts.clone()),
        },
        rx,
    );

    let r = get(&t.router, "/api/alerts/rules.json").await;
    let body = String::from_utf8_lossy(&r.body).into_owned();
    assert!(!body.contains("private-hook-path") && !body.contains(HOOK_SECRET));
    let j = r.json();
    assert_eq!(j["enabled"], true);
    let names: Vec<&str> = j["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["all-liquidations", "paused"]);
    assert_eq!(j["rules"][1]["enabled"], false);
    assert_eq!(j["channels"][0]["name"], "test-hook");
    assert_eq!(j["channels"][0]["kind"], "webhook");

    store.ingest_liquidation(liq(Exchange::Binance, "ETH", Side::Long, 75_000.0, 0));
    wait_for(
        async || {
            get(&t.router, "/api/alerts/recent.json?limit=5")
                .await
                .json()["count"]
                .as_u64()
                .unwrap()
                >= 1
        },
        "a fired alert",
    )
    .await;
    let j = get(&t.router, "/api/alerts/recent.json?limit=1")
        .await
        .json();
    assert_eq!(j["enabled"], true);
    assert_eq!(j["count"], 1);
    assert_eq!(j["data"][0]["rule"], "all-liquidations");
    assert_eq!(j["data"][0]["channels"][0], "test-hook");

    let r = get(&t.router, "/api/alerts/stats.json").await;
    assert!(!String::from_utf8_lossy(&r.body).contains("private-hook-path"));
    let j = r.json();
    assert_eq!(j["enabled"], true);
    assert!(j["fired"].as_u64().unwrap() >= 1);
    assert!(j["events"].as_u64().unwrap() >= 1);
    assert_eq!(j["channels"][0]["name"], "test-hook");

    tx.send(true).unwrap();
    for h in alerts.handles() {
        tokio::time::timeout(Duration::from_secs(5), h)
            .await
            .expect("alerts task ends on shutdown")
            .unwrap();
    }
}

#[tokio::test]
async fn persistence_restores_a_previous_run_and_reports_status() {
    let dir = tempfile::tempdir().unwrap();
    let pcfg = PersistConfig {
        interval: Duration::from_millis(100),
        ..PersistConfig::new(dir.path())
    };

    // Previous run: the seeded store, snapshotted.
    let before = Store::new(StoreConfig::default());
    seed_store(&before);
    persist::snapshot(&before, &pcfg, &mut persist::WriteGuard::empty_dir()).unwrap();

    // This run: restore into an empty store before anything else writes.
    let store = Arc::new(Store::new(StoreConfig::default()));
    let outcome = persist::restore(&store, &pcfg);
    assert!(
        matches!(outcome, RestoreOutcome::Restored { fallback: None, .. }),
        "{outcome:?}"
    );
    let (tx, rx) = watch::channel(false);
    let persister = persist::start(Arc::clone(&store), pcfg.clone(), Some(&outcome), rx.clone());
    let t = app_over(
        Arc::clone(&store),
        Services {
            persist: Some(persister.status.clone()),
            alerts: None,
        },
        rx,
    );

    let j = get(&t.router, "/api/all_liquidations/7d.json").await.json();
    assert_eq!(j["count"], 6, "liquidations survive the restart");
    let j = get(&t.router, "/api/whales/wallets.json").await.json();
    assert!(j["count"].as_u64().unwrap() >= 4, "whale registry survives");

    wait_for(
        async || {
            get(&t.router, "/api/status.json").await.json()["persistence"]["snapshots"]
                .as_u64()
                .unwrap()
                >= 1
        },
        "a periodic snapshot",
    )
    .await;
    let p = get(&t.router, "/api/status.json").await.json()["persistence"].clone();
    assert_eq!(p["enabled"], true);
    assert_eq!(p["failures"], 0);
    assert!(p["last_error"].is_null());
    assert!(p["last_snapshot"]["bytes"].as_u64().unwrap() > 0);
    assert!(p["last_snapshot"]["items"].as_u64().unwrap() > 0);

    // Shutdown writes a final snapshot that the next run restores.
    tx.send(true).unwrap();
    tokio::time::timeout(Duration::from_secs(25), persister.task)
        .await
        .expect("persistence ends after its final snapshot")
        .unwrap();
    let next = Store::new(StoreConfig::default());
    assert!(matches!(
        persist::restore(&next, &pcfg),
        RestoreOutcome::Restored { .. }
    ));
    assert_eq!(next.liquidations.read().len(), 6);
}

#[tokio::test]
async fn status_reports_persistence_off() {
    let t = app();
    let p = get(&t.router, "/api/status.json").await.json()["persistence"].clone();
    assert_eq!(p["enabled"], false);
    assert_eq!(p["snapshots"], 0);
    assert_eq!(p["failures"], 0);
    assert!(p["last_snapshot"].is_null());
    assert!(p["last_error"].is_null());
}

#[tokio::test]
async fn status_reports_snapshots_off_after_an_unreadable_state_file() {
    let (_tx, rx) = watch::channel(false);
    let t = app_over(
        Arc::new(Store::new(StoreConfig::default())),
        Services {
            persist: Some(persist::PersistStatus::disabled(persist::DISABLED_REASON)),
            alerts: None,
        },
        rx,
    );
    let p = get(&t.router, "/api/status.json").await.json()["persistence"].clone();
    assert_eq!(p["enabled"], false);
    assert_eq!(p["snapshots"], 0);
    let err = p["last_error"].as_str().unwrap();
    assert_eq!(err, persist::DISABLED_REASON);
    assert!(!err.contains('/'), "no path in last_error: {err}");
}

#[tokio::test]
async fn openapi_document_is_public_and_parses() {
    let t = app();
    let r = get_anon(&t.router, "/api/openapi.json").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["content-type"], "application/json");
    let doc = r.json();
    assert!(doc["openapi"].as_str().unwrap().starts_with("3.1"));
    assert_eq!(doc["info"]["version"], env!("CARGO_PKG_VERSION"));
    for p in [
        "/api/openapi.json",
        "/api/alerts/rules.json",
        "/api/alerts/recent.json",
        "/api/alerts/stats.json",
    ] {
        assert!(doc["paths"].get(p).is_some(), "{p} missing");
    }
    let status = &doc["paths"]["/api/status.json"]["get"]["responses"]["200"]["content"]["application/json"]
        ["schema"]["properties"];
    assert!(status.get("persistence").is_some());
}

async fn openapi_with(t: &common::TestApp, headers: &[(&str, &str)]) -> common::Resp {
    let mut req = request("GET", "/api/openapi.json");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    send(&t.router, req.body(axum::body::Body::empty()).unwrap()).await
}

#[tokio::test]
async fn openapi_is_cached_precompressed_and_revalidated() {
    use hldl_server::routes::health::{OPENAPI_CACHE_CONTROL, OPENAPI_JSON};
    use sha2::{Digest, Sha256};
    use std::io::Read as _;

    let t = app();
    let hash = hex::encode(&Sha256::digest(OPENAPI_JSON.as_bytes())[..16]);
    let etag = format!("\"{hash}\"");
    let etag_gz = format!("\"{hash}-gzip\"");

    // No Accept-Encoding: the raw document.
    let r = openapi_with(&t, &[]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["content-type"], "application/json");
    assert!(r.headers.get("content-encoding").is_none());
    assert_eq!(r.headers["etag"], etag.as_str());
    assert_eq!(r.headers["cache-control"], OPENAPI_CACHE_CONTROL);
    assert_eq!(r.headers["cache-control"], "public, max-age=3600");
    assert_eq!(r.headers["vary"], "accept-encoding");
    assert_eq!(&r.body[..], OPENAPI_JSON.as_bytes());

    // gzip accepted: the precompressed bytes, under their own ETag.
    let r = openapi_with(&t, &[("accept-encoding", "br;q=1.0, gzip;q=0.8")]).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers["content-encoding"], "gzip");
    assert_eq!(r.headers["etag"], etag_gz.as_str());
    assert_eq!(r.headers["content-type"], "application/json");
    assert_eq!(
        r.headers.get_all("content-encoding").iter().count(),
        1,
        "not compressed twice"
    );
    assert!(r.body.len() < OPENAPI_JSON.len() / 4, "{}", r.body.len());
    let mut json = String::new();
    flate2::read::GzDecoder::new(&r.body[..])
        .read_to_string(&mut json)
        .unwrap();
    assert_eq!(json, OPENAPI_JSON);
    let again = openapi_with(&t, &[("accept-encoding", "gzip")]).await;
    assert_eq!(again.body, r.body, "gzipped once, same bytes");

    // Only br, or gzip refused: raw bytes; the global layer does not compress them.
    for ae in ["br", "gzip;q=0, br", "identity"] {
        let r = openapi_with(&t, &[("accept-encoding", ae)]).await;
        assert!(r.headers.get("content-encoding").is_none(), "{ae}");
        assert_eq!(&r.body[..], OPENAPI_JSON.as_bytes(), "{ae}");
        assert_eq!(r.headers["etag"], etag.as_str());
    }

    // Revalidation.
    for (inm, ae) in [
        (etag.clone(), ""),
        (format!("W/{etag}"), ""),
        (format!("\"other\", {etag}"), ""),
        ("*".to_owned(), ""),
        (etag_gz.clone(), "gzip"),
    ] {
        let mut h = vec![("if-none-match", inm.as_str())];
        if !ae.is_empty() {
            h.push(("accept-encoding", ae));
        }
        let r = openapi_with(&t, &h).await;
        assert_eq!(r.status, StatusCode::NOT_MODIFIED, "{inm} / {ae}");
        assert!(r.body.is_empty());
        assert!(r.headers.get("content-encoding").is_none());
        assert_eq!(r.headers["cache-control"], OPENAPI_CACHE_CONTROL);
        assert!(r.headers.get("etag").is_some());
    }
    // The raw ETag does not validate the gzip representation, nor a stale tag either.
    let r = openapi_with(&t, &[("if-none-match", &etag), ("accept-encoding", "gzip")]).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = openapi_with(&t, &[("if-none-match", "\"stale\"")]).await;
    assert_eq!(r.status, StatusCode::OK);

    // Other routes keep `no-store`.
    let r = get_anon(&t.router, "/health").await;
    assert_eq!(r.headers["cache-control"], "no-store");
}
