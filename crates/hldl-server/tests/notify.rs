//! `/api/notify/*`: admin and persistence gates, validation, the notify.json store and live reconfiguration.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{
    io::{BufRead as _, BufReader, Read as _, Write as _},
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{body::Body, http::StatusCode};
use common::*;
use hldl_alerts::{Alerts, AlertsConfig, ui::Endpoints};
use hldl_core::{Exchange, Side, Store, StoreConfig};
use hldl_server::{
    AppState, Services, auth,
    notify::{self, Loaded, Notify},
};
use hldl_sources::InfoClient;
use serde_json::{Value, json};
use tokio::sync::watch;

const ADMIN: &str = "hldl_test_admin_key_0123456789ab";
const TOKEN: &str = "123456789:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsawQ";
const WEBHOOK: &str =
    "https://discord.com/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_-0123456789";
const MENTION: &str = "234567890123456789";

#[derive(Clone, Debug)]
struct Seen {
    path: String,
    body: String,
}

/// Loopback HTTP stub answering with `script` in order (the last reply repeats).
fn stub(script: Vec<(u16, String)>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback (needs no sandbox)");
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for (i, stream) in listener.incoming().enumerate() {
            let Ok(mut stream) = stream else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).is_err() || line.is_empty() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
            let mut len = 0usize;
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut body = vec![0u8; len];
            reader.read_exact(&mut body).unwrap();
            log.lock().unwrap().push(Seen {
                path,
                body: String::from_utf8_lossy(&body).into_owned(),
            });
            let (status, resp_body) = script[i.min(script.len() - 1)].clone();
            let resp = format!(
                "HTTP/1.1 {status} X\r\ncontent-length: {}\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
        }
    });
    (format!("http://{addr}"), seen)
}

fn get_me() -> (u16, String) {
    (
        200,
        r#"{"ok":true,"result":{"id":1,"is_bot":true,"first_name":"Desk","username":"hldl_desk_bot"}}"#
            .to_owned(),
    )
}

/// Discord's answer to a GET on a live webhook URL.
fn webhook_ok() -> (u16, String) {
    (
        200,
        r#"{"application_id":null,"avatar":null,"channel_id":"199737254929760256","guild_id":"199737254929760256","id":"123456789012345678","name":"Desk","type":1,"token":"abcdefghijklmnopqrstuvwxyz_-0123456789"}"#
            .to_owned(),
    )
}

const WEBHOOK_PATH: &str =
    "/api/webhooks/123456789012345678/abcdefghijklmnopqrstuvwxyz_-0123456789";

struct Setup {
    t: TestApp,
    alerts: Option<Alerts>,
    _stop: watch::Sender<bool>,
}

/// `dir: None` runs without `HLDL_DATA_DIR`.
fn setup(dir: Option<&Path>, base: AlertsConfig, endpoints: Endpoints) -> Setup {
    let store = Arc::new(Store::new(StoreConfig::default()));
    let (tx, rx) = watch::channel(false);
    let loaded = dir.map(notify::load);
    let ui = loaded.as_ref().map(Loaded::settings).unwrap_or_default();
    let alerts = dir.map(|_| {
        hldl_alerts::spawn(
            Arc::clone(&store),
            hldl_alerts::ui::merge(&base, &ui, &endpoints),
            rx.clone(),
        )
    });
    let notify = dir
        .zip(loaded)
        .map(|(d, l)| Notify::new(d.to_path_buf(), l, base, alerts.clone(), endpoints));
    let mut cfg = test_config();
    cfg.admin_key_hashes =
        vec![auth::parse_hash_hex(&auth::hash_key_hex(ADMIN.as_bytes())).unwrap()];
    let info = Arc::new(InfoClient::new(&cfg.sources).unwrap());
    let state = AppState::with_services(
        cfg,
        Arc::clone(&store),
        info,
        rx,
        Services {
            alerts: alerts.clone(),
            notify,
            ..Services::default()
        },
    );
    let (shutdown, _) = watch::channel(false);
    Setup {
        t: TestApp {
            router: hldl_server::router(state.clone()),
            store,
            state,
            shutdown,
        },
        alerts,
        _stop: tx,
    }
}

async fn call(s: &Setup, method: &str, uri: &str, key: &str, body: Option<Value>) -> Resp {
    let req = request(method, uri)
        .header("x-api-key", key)
        .header("content-type", "application/json");
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    send(&s.t.router, req.body(body).unwrap()).await
}

async fn wait_for(mut check: impl FnMut() -> bool, what: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !check() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn writes() -> Vec<(&'static str, &'static str, Option<Value>)> {
    vec![
        (
            "POST",
            "/api/notify/telegram/discover",
            Some(json!({"bot_token": TOKEN})),
        ),
        (
            "PUT",
            "/api/notify/telegram",
            Some(json!({"bot_token": TOKEN, "chat_id": "42"})),
        ),
        ("DELETE", "/api/notify/telegram", None),
        (
            "PUT",
            "/api/notify/discord",
            Some(json!({"webhook_url": WEBHOOK})),
        ),
        ("DELETE", "/api/notify/discord", None),
        ("PUT", "/api/notify/rules", Some(json!({"rules": []}))),
        (
            "POST",
            "/api/notify/test",
            Some(json!({"channel": "discord"})),
        ),
    ]
}

#[tokio::test]
async fn non_admin_keys_read_but_never_write() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base("http://127.0.0.1:9"),
    );
    let r = call(&s, "GET", "/api/notify/config", KEY, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        r.json(),
        json!({
            "editable": false,
            "reason": "admin_required",
            "telegram": {"configured": false, "bot_username": null, "chat_id": null, "token_hint": null},
            "discord": {"configured": false, "mention_user_id": null, "url_hint": null},
            "rules": []
        })
    );
    let r = call(&s, "GET", "/api/notify/config", ADMIN, None).await;
    assert_eq!(r.json()["editable"], true);
    assert_eq!(r.json()["reason"], Value::Null);
    for (method, uri, body) in writes() {
        let r = call(&s, method, uri, KEY, body).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert_eq!(r.code(), "admin_required");
    }
    let r = call(&s, "GET", "/api/notify/config", "hldl_wrong", None).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert!(!dir.path().join("notify.json").exists());
    let r = call(&s, "POST", "/api/alerts/rules.json", ADMIN, None).await;
    assert_eq!(
        r.status,
        StatusCode::METHOD_NOT_ALLOWED,
        "writes only under /api/notify/"
    );
}

#[tokio::test]
async fn writes_need_a_data_dir() {
    let s = setup(None, AlertsConfig::default(), Endpoints::default());
    let r = call(&s, "GET", "/api/notify/config", ADMIN, None).await;
    assert_eq!(r.json()["editable"], false);
    assert_eq!(r.json()["reason"], "persistence_required");
    for (method, uri, body) in writes() {
        let r = call(&s, method, uri, ADMIN, body).await;
        assert_eq!(r.status, StatusCode::CONFLICT, "{method} {uri}");
        assert_eq!(r.code(), "persistence_required");
    }
    let st = call(&s, "GET", "/api/status.json", KEY, None).await.json();
    assert_eq!(st["notify"]["enabled"], false);
}

#[tokio::test]
async fn invalid_input_names_the_field_in_words_and_never_echoes_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base("http://127.0.0.1:9"),
    );
    let bad_token = "123456789:short-secret-value";
    let bad_url = "https://evil.example/api/webhooks/123456789012345678/secretsecretsecretsecret";
    let cases = [
        (
            "POST",
            "/api/notify/telegram/discover",
            json!({"bot_token": bad_token}),
            "The bot token does not look like",
            bad_token,
        ),
        (
            "PUT",
            "/api/notify/telegram",
            json!({"bot_token": bad_token, "chat_id": "42"}),
            "The bot token does not look like",
            bad_token,
        ),
        (
            "PUT",
            "/api/notify/telegram",
            json!({"bot_token": TOKEN, "chat_id": "@chan"}),
            "The chat id must be",
            TOKEN,
        ),
        (
            "PUT",
            "/api/notify/discord",
            json!({"webhook_url": bad_url}),
            "The webhook URL must be",
            "secretsecret",
        ),
        (
            "PUT",
            "/api/notify/discord",
            json!({"webhook_url": WEBHOOK, "mention_user_id": "12"}),
            "The user id to mention must be",
            "abcdefghij",
        ),
        (
            "PUT",
            "/api/notify/discord",
            json!({"webhook_url": [WEBHOOK]}),
            "The request body must be",
            "abcdefghij",
        ),
        (
            "PUT",
            "/api/notify/rules",
            json!({"rules": [{"kind": "hlp_flip", "enabled": true, "min_usd": 5}]}),
            "The HLP flips rule: Min USD does not apply",
            "\u{0}",
        ),
        (
            "PUT",
            "/api/notify/rules",
            json!({"rules": [
                {"kind": "liquidation", "enabled": true, "min_usd": 5},
                {"kind": "funding", "enabled": true, "coins": ["BTC", "no space"]}
            ]}),
            "The Funding rule: Coin 2 must be",
            "\u{0}",
        ),
        (
            "PUT",
            "/api/notify/rules",
            json!({"rules": [
                {"kind": "liquidation", "enabled": true},
                {"kind": "liquidation", "enabled": false}
            ]}),
            "The Liquidations rule appears twice",
            "\u{0}",
        ),
        (
            "PUT",
            "/api/notify/telegram",
            json!({"chat_id": "42"}),
            "The bot token is required",
            "\u{0}",
        ),
    ];
    for (method, uri, body, start, secret) in cases {
        let r = call(&s, method, uri, ADMIN, Some(body)).await;
        let text = String::from_utf8_lossy(&r.body).into_owned();
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{uri}: {text}");
        assert_eq!(r.code(), "invalid_param", "{text}");
        let message = r.json()["error"].as_str().unwrap().to_owned();
        assert!(message.starts_with(start), "{text}");
        let shape_error = start.starts_with("The request body");
        assert!(
            shape_error
                || ![
                    "bot_token",
                    "chat_id",
                    "webhook_url",
                    "mention_user_id",
                    "min_usd",
                    "rules["
                ]
                .iter()
                .any(|f| message.contains(f)),
            "internal field name in {message}"
        );
        assert!(!text.contains(secret), "secret echoed: {text}");
    }
    assert!(!dir.path().join("notify.json").exists(), "nothing saved");
}

#[tokio::test]
async fn store_round_trip_is_private_and_reloads() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = stub(vec![get_me(), webhook_ok()]);
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base(&base),
    );
    let r = call(
        &s,
        "PUT",
        "/api/notify/telegram",
        ADMIN,
        Some(json!({"bot_token": TOKEN, "chat_id": "-1001234567890"})),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(seen.lock().unwrap()[0].path, format!("/bot{TOKEN}/getMe"));
    let r = call(
        &s,
        "PUT",
        "/api/notify/discord",
        ADMIN,
        Some(json!({"webhook_url": WEBHOOK, "mention_user_id": MENTION})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(
        seen.lock().unwrap()[1].path,
        WEBHOOK_PATH,
        "a new webhook URL is checked"
    );
    let rules = json!([
        {"kind": "liquidation", "enabled": true, "min_usd": 1000000.0, "coins": ["BTC"], "max_distance_pct": null, "cooldown_secs": 60, "channels": ["telegram", "discord"]},
        {"kind": "near_liquidation", "enabled": false, "min_usd": null, "coins": [], "max_distance_pct": 2.5, "cooldown_secs": 1800, "channels": ["discord"]}
    ]);
    let r = call(
        &s,
        "PUT",
        "/api/notify/rules",
        ADMIN,
        Some(json!({"rules": rules})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    let j = r.json();
    let text = j.to_string();
    assert!(
        !text.contains(TOKEN) && !text.contains("abcdefghij"),
        "{text}"
    );
    assert_eq!(j["editable"], true);
    assert_eq!(
        j["telegram"],
        json!({"configured": true, "bot_username": "hldl_desk_bot", "chat_id": "-1001234567890", "token_hint": "sawQ"})
    );
    assert_eq!(
        j["discord"],
        json!({"configured": true, "mention_user_id": MENTION, "url_hint": "6789"})
    );
    assert_eq!(j["rules"], rules);

    let file = dir.path().join("notify.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(!dir.path().join("notify.json.tmp").exists());
    let Loaded::Ok(reloaded) = notify::load(dir.path()) else {
        panic!("notify.json did not load");
    };
    assert_eq!(reloaded, s.t.state.notify.as_ref().unwrap().settings());
    assert_eq!(reloaded.telegram.unwrap().bot_token.expose(), TOKEN);

    let r = call(
        &s,
        "PUT",
        "/api/notify/discord",
        ADMIN,
        Some(json!({"mention_user_id": null})),
    )
    .await;
    assert_eq!(r.json()["discord"]["mention_user_id"], Value::Null);
    assert_eq!(
        r.json()["discord"]["url_hint"],
        "6789",
        "omitted URL is kept"
    );
    let r = call(
        &s,
        "PUT",
        "/api/notify/telegram",
        ADMIN,
        Some(json!({"chat_id": "42"})),
    )
    .await;
    assert_eq!(r.json()["telegram"]["chat_id"], "42");
    assert_eq!(r.json()["telegram"]["bot_username"], "hldl_desk_bot");
    assert_eq!(
        seen.lock().unwrap().len(),
        2,
        "a kept token or webhook URL is not checked again"
    );
    let r = call(&s, "DELETE", "/api/notify/telegram", ADMIN, None).await;
    assert_eq!(r.json()["telegram"]["configured"], false);
    let st = call(&s, "GET", "/api/status.json", KEY, None).await.json();
    assert_eq!(
        st["notify"],
        json!({"enabled": true, "store": "ok", "error": null, "telegram": false, "discord": true, "rules": 2})
    );
}

#[tokio::test]
async fn unusable_store_is_reported_and_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notify.json");
    let original =
        format!(r#"{{"version": 1, "telegram": {{"bot_token": "{TOKEN}", "chat_id": "@x"}}}}"#);
    std::fs::write(&file, &original).unwrap();
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::default(),
    );
    let st = call(&s, "GET", "/api/status.json", KEY, None).await;
    let text = String::from_utf8_lossy(&st.body).into_owned();
    assert!(!text.contains(TOKEN), "{text}");
    let n = &st.json()["notify"];
    assert_eq!(n["store"], "error");
    assert_eq!(
        n["error"],
        "notify.json: telegram.chat_id: must be a numeric Telegram chat id"
    );
    let r = call(&s, "GET", "/api/notify/config", ADMIN, None).await;
    assert_eq!(r.json()["reason"], "persistence_required");
    assert_eq!(r.json()["telegram"]["configured"], false);
    let r = call(
        &s,
        "PUT",
        "/api/notify/rules",
        ADMIN,
        Some(json!({"rules": []})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.code(), "persistence_required");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), original);

    std::fs::write(&file, b"{not json").unwrap();
    assert!(matches!(notify::load(dir.path()), Loaded::Error(e) if e.contains("line 1")));
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert_eq!(
        notify::load(dir.path()),
        Loaded::Error("notify.json is not a regular file".to_owned())
    );
}

#[tokio::test]
async fn toml_and_terminal_rules_merge_and_apply_without_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = stub(vec![webhook_ok(), (204, String::new())]);
    let toml = AlertsConfig::parse_with_env(
        "[[channel]]\nname = \"ops\"\nkind = \"webhook\"\nurl_env = \"U\"\n\
         [[rule]]\nname = \"ops-hlp\"\nkind = \"hlp_flip\"\nchannels = [\"ops\"]\n",
        |k| (k == "U").then(|| "http://127.0.0.1:9/ops".to_owned()),
    )
    .unwrap();
    let s = setup(Some(dir.path()), toml, Endpoints::with_base(&base));
    let alerts = s.alerts.clone().unwrap();
    assert_eq!(alerts.channels().len(), 1);

    call(
        &s,
        "PUT",
        "/api/notify/discord",
        ADMIN,
        Some(json!({"webhook_url": WEBHOOK, "mention_user_id": MENTION})),
    )
    .await;
    let r = call(
        &s,
        "PUT",
        "/api/notify/rules",
        ADMIN,
        Some(json!({"rules": [{"kind": "liquidation", "enabled": true, "min_usd": 50000, "cooldown_secs": 0, "channels": ["discord", "telegram"]}]})),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);

    let j = call(&s, "GET", "/api/alerts/rules.json", KEY, None)
        .await
        .json();
    let names: Vec<&str> = j["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["ops-hlp", "ui-liquidation"]);
    assert_eq!(
        j["rules"][1]["channels"],
        json!(["ui-discord"]),
        "telegram is not configured"
    );
    let chans: Vec<&str> = j["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(chans, ["ops", "ui-discord"]);

    s.t.store
        .ingest_liquidation(liq(Exchange::Hyperliquid, "BTC", Side::Long, 10_000.0, 0));
    s.t.store
        .ingest_liquidation(liq(Exchange::Hyperliquid, "ETH", Side::Short, 80_000.0, 0));
    wait_for(|| seen.lock().unwrap().len() == 2, "a Discord delivery").await;
    wait_for(
        || alerts.stats().channels[1].delivered == 1,
        "delivered counter",
    )
    .await;
    let got = seen.lock().unwrap()[1].clone();
    assert_eq!(got.path, WEBHOOK_PATH);
    let body: Value = serde_json::from_str(&got.body).unwrap();
    assert_eq!(body["allowed_mentions"], json!({"users": [MENTION]}));
    let content = body["content"].as_str().unwrap();
    assert!(
        content.starts_with(&format!("<@{MENTION}> **Liquidation: ETH short $80,000")),
        "{content}"
    );
    assert_eq!(
        alerts.stats().fired,
        1,
        "the $10,000 liquidation is below min_usd"
    );

    call(&s, "DELETE", "/api/notify/discord", ADMIN, None).await;
    let j = call(&s, "GET", "/api/alerts/rules.json", KEY, None)
        .await
        .json();
    assert_eq!(
        j["rules"].as_array().unwrap().len(),
        1,
        "a rule without a channel stops"
    );
}

#[tokio::test]
async fn telegram_discover_through_the_api() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = stub(vec![
        get_me(),
        (
            200,
            r#"{"ok":true,"result":[{"update_id":7,"message":{"message_id":1,"date":0,"chat":{"id":-1009,"type":"supergroup","title":"Desk alerts"},"text":"hi"}}]}"#.to_owned(),
        ),
        (
            409,
            r#"{"ok":false,"error_code":409,"description":"Conflict: can't use getUpdates method while webhook is active; use deleteWebhook to delete the webhook first"}"#.to_owned(),
        ),
    ]);
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base(&base),
    );
    let r = call(
        &s,
        "POST",
        "/api/notify/telegram/discover",
        ADMIN,
        Some(json!({"bot_token": TOKEN})),
    )
    .await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&r.body)
    );
    assert_eq!(
        r.json(),
        json!({"bot_username": "hldl_desk_bot", "chats": [{"id": "-1009", "title": "Desk alerts", "type": "supergroup"}]})
    );
    assert_eq!(
        seen.lock().unwrap()[1].path,
        format!("/bot{TOKEN}/getUpdates?limit=100&timeout=0")
    );
    assert!(
        !dir.path().join("notify.json").exists(),
        "discovery stores nothing"
    );

    let r = call(
        &s,
        "POST",
        "/api/notify/telegram/discover",
        ADMIN,
        Some(json!({"bot_token": TOKEN})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.code(), "telegram_webhook_active");
    assert!(!String::from_utf8_lossy(&r.body).contains(TOKEN));
}

#[tokio::test]
async fn test_message_success_failure_and_not_configured() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = stub(vec![
        webhook_ok(),
        (204, String::new()),
        (
            404,
            r#"{"message":"Unknown Webhook","code":10015}"#.to_owned(),
        ),
    ]);
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base(&base),
    );
    let r = call(
        &s,
        "POST",
        "/api/notify/test",
        ADMIN,
        Some(json!({"channel": "discord"})),
    )
    .await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.code(), "not_configured");
    call(
        &s,
        "PUT",
        "/api/notify/discord",
        ADMIN,
        Some(json!({"webhook_url": WEBHOOK})),
    )
    .await;
    let r = call(
        &s,
        "POST",
        "/api/notify/test",
        ADMIN,
        Some(json!({"channel": "discord"})),
    )
    .await;
    assert_eq!(r.json(), json!({"delivered": true, "error": null}));
    let r = call(
        &s,
        "POST",
        "/api/notify/test",
        ADMIN,
        Some(json!({"channel": "discord"})),
    )
    .await;
    assert_eq!(
        r.json(),
        json!({"delivered": false, "error": "HTTP 404: Unknown Webhook"})
    );
    let body: Value = serde_json::from_str(&seen.lock().unwrap()[1].body).unwrap();
    assert!(
        body["content"]
            .as_str()
            .unwrap()
            .contains("HL-DL-API test message")
    );
    assert_eq!(
        body["allowed_mentions"],
        json!({"parse": []}),
        "no mention configured"
    );
}

#[tokio::test]
async fn an_unknown_discord_webhook_is_refused_before_saving() {
    let dir = tempfile::tempdir().unwrap();
    let (base, seen) = stub(vec![
        (
            404,
            r#"{"message":"Unknown Webhook","code":10015}"#.to_owned(),
        ),
        (
            401,
            r#"{"message":"Invalid Webhook Token","code":50027}"#.to_owned(),
        ),
        (200, r#"{"message":"not a webhook"}"#.to_owned()),
        (500, String::new()),
    ]);
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::with_base(&base),
    );
    let put = || {
        call(
            &s,
            "PUT",
            "/api/notify/discord",
            ADMIN,
            Some(json!({"webhook_url": WEBHOOK})),
        )
    };
    for _ in 0..2 {
        let r = put().await;
        let text = String::from_utf8_lossy(&r.body).into_owned();
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "{text}");
        assert_eq!(r.code(), "invalid_param");
        assert!(
            r.json()["error"]
                .as_str()
                .unwrap()
                .starts_with("Discord does not recognise this webhook URL"),
            "{text}"
        );
        assert!(
            !text.contains("abcdefghij") && !text.contains("123456789012345678"),
            "{text}"
        );
    }
    for _ in 0..2 {
        let r = put().await;
        assert_eq!(r.status, StatusCode::BAD_GATEWAY);
        assert_eq!(r.code(), "upstream_error");
        assert!(!String::from_utf8_lossy(&r.body).contains("abcdefghij"));
    }
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 4);
    assert!(
        seen.iter()
            .all(|r| r.path == WEBHOOK_PATH && r.body.is_empty()),
        "a GET on the webhook URL; nothing is posted"
    );
    assert!(!dir.path().join("notify.json").exists(), "nothing saved");
    let r = call(&s, "GET", "/api/notify/config", ADMIN, None).await;
    assert_eq!(r.json()["discord"]["configured"], false);
}

#[tokio::test]
async fn writes_are_rate_limited_per_key() {
    let dir = tempfile::tempdir().unwrap();
    let s = setup(
        Some(dir.path()),
        AlertsConfig::default(),
        Endpoints::default(),
    );
    for i in 0..notify::WRITES_PER_MIN {
        let r = call(
            &s,
            "PUT",
            "/api/notify/rules",
            ADMIN,
            Some(json!({"rules": []})),
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "write {i}");
    }
    let r = call(
        &s,
        "PUT",
        "/api/notify/rules",
        ADMIN,
        Some(json!({"rules": []})),
    )
    .await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(r.headers.get("retry-after").is_some());
    let r = call(&s, "GET", "/api/notify/config", ADMIN, None).await;
    assert_eq!(
        r.status,
        StatusCode::OK,
        "reads are not limited by the write budget"
    );
}
