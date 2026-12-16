use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::header::HeaderValue;
use serde::Deserialize;
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::config::Secret;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Json,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub path: String,
    pub kind: Kind,
    pub auth: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    pub path: String,
    pub ok: bool,
    pub status: Option<u16>,
    pub latency_ms: u64,
    /// Failure reason when `ok` is false.
    pub detail: String,
    /// Set on a pass that deserves attention (degraded health).
    pub warning: Option<String>,
}

const MAX_DETAIL_CHARS: usize = 200;

const PUBLIC_JSON: &[&str] = &["/health", "/api/poly/health"];

const AUTH_JSON: &[&str] = &[
    "/api/liquidations/1h.json",
    "/api/liquidations/stats.json",
    "/api/all_liquidations/1h.json",
    "/api/all_liquidations/stats.json",
    "/api/all_liquidations/totals.json",
    "/api/binance_liquidations/1h.json",
    "/api/bybit_liquidations/1h.json",
    "/api/okx_liquidations/1h.json",
    "/api/trades.json",
    "/api/large_trades.json",
    "/api/whales.json",
    "/api/orderflow.json",
    "/api/imbalance/1h.json",
    "/api/positions.json",
    "/api/positions/near_liquidation.json",
    "/api/prices",
    "/api/price/BTC",
    "/api/orderbook/BTC",
    "/api/candles/BTC?interval=1h",
    "/api/hip3/prices",
    "/api/poly/whales",
];

/// A wallet is `0x` followed by 40 hex digits. This also keeps the value safe to put in a path.
pub fn validate_wallet(wallet: &str) -> Result<&str, String> {
    let ok = wallet
        .strip_prefix("0x")
        .is_some_and(|hex| hex.len() == 40 && hex.bytes().all(|b| b.is_ascii_hexdigit()));
    if ok {
        Ok(wallet)
    } else {
        Err("wallet must be 0x followed by 40 hex digits".to_owned())
    }
}

pub fn endpoints(wallet: Option<&str>) -> Result<Vec<Endpoint>, String> {
    let json = |path: &str, auth: bool| Endpoint {
        path: path.to_owned(),
        kind: Kind::Json,
        auth,
    };
    let mut list: Vec<Endpoint> = PUBLIC_JSON.iter().map(|p| json(p, false)).collect();
    list.extend(AUTH_JSON.iter().map(|p| json(p, true)));
    list.push(Endpoint {
        path: "/api/whale_addresses.txt".to_owned(),
        kind: Kind::Text,
        auth: true,
    });

    if let Some(w) = wallet {
        let w = validate_wallet(w)?;
        for path in [
            format!("/api/account/{w}"),
            format!("/api/hl/open_orders/{w}"),
            format!("/api/user/{w}/fills?minutes=60"),
            format!("/api/user/{w}/flow?minutes=60"),
        ] {
            list.push(Endpoint {
                path,
                kind: Kind::Json,
                auth: true,
            });
        }
    }
    Ok(list)
}

#[derive(Debug, Deserialize)]
struct Feed {
    #[serde(default)]
    connected: bool,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    feed: Option<String>,
    #[serde(default)]
    id: Option<String>,
}

/// `Ok(None)` is healthy, `Ok(Some(msg))` is degraded but passing, `Err` is a failure.
pub fn evaluate_health(body: &Value) -> Result<Option<String>, String> {
    match body.get("status").and_then(Value::as_str) {
        Some("ok") => Ok(None),
        Some("degraded") => {
            let feeds: Vec<Feed> = body
                .get("feeds")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|f| serde_json::from_value(f.clone()).ok())
                        .collect()
                })
                .unwrap_or_default();
            let down: Vec<String> = feeds
                .into_iter()
                .filter(|f| !f.connected)
                .map(|f| {
                    f.name
                        .or(f.feed)
                        .or(f.id)
                        .unwrap_or_else(|| "unnamed".to_owned())
                })
                .collect();
            if down.is_empty() {
                Ok(Some("degraded".to_owned()))
            } else {
                Ok(Some(format!(
                    "degraded, disconnected feeds: {}",
                    down.join(", ")
                )))
            }
        }
        Some(other) => Err(format!("health status '{}'", clip(other, 40))),
        None => Err("health body has no status field".to_owned()),
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(max).collect();
        format!("{cut}...")
    }
}

pub fn build_client(timeout: Duration) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(concat!("hldl-monitor/", env!("CARGO_PKG_VERSION")))
        .build()
}

pub async fn run_check(
    client: &reqwest::Client,
    base_url: &str,
    key: Option<&Secret>,
    ep: &Endpoint,
) -> CheckResult {
    let started = Instant::now();
    let outcome = fetch(client, base_url, key, ep).await;
    let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (ok, status, detail, warning) = match outcome {
        Ok((status, warning)) => (true, Some(status), String::new(), warning),
        Err((status, detail)) => (false, status, clip(&detail, MAX_DETAIL_CHARS), None),
    };
    CheckResult {
        path: ep.path.clone(),
        ok,
        status,
        latency_ms,
        detail,
        warning,
    }
}

type Fetched = Result<(u16, Option<String>), (Option<u16>, String)>;

async fn fetch(
    client: &reqwest::Client,
    base_url: &str,
    key: Option<&Secret>,
    ep: &Endpoint,
) -> Fetched {
    let url = format!("{base_url}{}", ep.path);
    let mut req = client.get(url);
    if ep.auth {
        if let Some(key) = key {
            let mut value = HeaderValue::from_str(key.expose())
                .map_err(|_| (None, "api key is not a valid header value".to_owned()))?;
            value.set_sensitive(true);
            req = req.header("X-API-Key", value);
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|e| (None, e.without_url().to_string()))?;
    let status = resp.status();
    let code = status.as_u16();
    if status.as_u16() != 200 {
        return Err((Some(code), format!("HTTP {code}")));
    }
    let body = resp
        .bytes()
        .await
        .map_err(|e| (Some(code), e.without_url().to_string()))?;
    match ep.kind {
        Kind::Text => {
            std::str::from_utf8(&body)
                .map_err(|_| (Some(code), "body is not valid UTF-8".to_owned()))?;
            Ok((code, None))
        }
        Kind::Json => {
            let value: Value = serde_json::from_slice(&body)
                .map_err(|e| (Some(code), format!("invalid JSON: {e}")))?;
            if ep.path == "/health" {
                let warning = evaluate_health(&value).map_err(|e| (Some(code), e))?;
                Ok((code, warning))
            } else {
                Ok((code, None))
            }
        }
    }
}

/// Runs every endpoint with at most `concurrency` requests in flight; results keep list order.
pub async fn run_all(
    client: &reqwest::Client,
    base_url: &str,
    key: Option<&Secret>,
    list: &[Endpoint],
    concurrency: usize,
) -> Vec<CheckResult> {
    let sem = Arc::new(Semaphore::new(concurrency.max(1)));
    let base: Arc<str> = Arc::from(base_url);
    let key = key.cloned().map(Arc::new);
    let mut set = JoinSet::new();
    for (idx, ep) in list.iter().cloned().enumerate() {
        let (client, sem, base, key) = (
            client.clone(),
            Arc::clone(&sem),
            Arc::clone(&base),
            key.clone(),
        );
        set.spawn(async move {
            let _permit = sem.acquire_owned().await.ok();
            (idx, run_check(&client, &base, key.as_deref(), &ep).await)
        });
    }
    let mut out: Vec<(usize, CheckResult)> = Vec::with_capacity(list.len());
    while let Some(joined) = set.join_next().await {
        match joined {
            Ok(item) => out.push(item),
            Err(e) => tracing::error!(error = %e, "check task failed"),
        }
    }
    out.sort_by_key(|(idx, _)| *idx);
    out.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WALLET: &str = "0xAbCdef0123456789abcdef0123456789ABCDEF01";

    #[test]
    fn wallet_endpoints_only_with_wallet() {
        let without = endpoints(None).unwrap();
        let with = endpoints(Some(WALLET)).unwrap();
        assert_eq!(with.len(), without.len() + 4);
        assert!(!without.iter().any(|e| e.path.contains("/api/account/")));
        assert!(
            with.iter()
                .any(|e| e.path == format!("/api/account/{WALLET}"))
        );
        assert!(
            with.iter()
                .any(|e| e.path == format!("/api/user/{WALLET}/flow?minutes=60"))
        );
    }

    #[test]
    fn invalid_wallet_is_rejected() {
        assert!(endpoints(Some("0x123")).is_err());
        assert!(endpoints(Some("abcdef0123456789abcdef0123456789ABCDEF0123")).is_err());
        assert!(endpoints(Some("0xZZcdef0123456789abcdef0123456789ABCDEF01")).is_err());
        assert!(endpoints(Some("0x../../etc/passwd/0000000000000000000")).is_err());
    }

    #[test]
    fn only_health_endpoints_skip_the_key() {
        let list = endpoints(None).unwrap();
        let public: Vec<_> = list
            .iter()
            .filter(|e| !e.auth)
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(public, ["/health", "/api/poly/health"]);
        let txt = list
            .iter()
            .find(|e| e.path == "/api/whale_addresses.txt")
            .unwrap();
        assert_eq!(txt.kind, Kind::Text);
    }

    #[test]
    fn health_ok_degraded_and_unknown() {
        assert_eq!(evaluate_health(&json!({"status": "ok"})), Ok(None));
        let degraded = json!({"status": "degraded", "feeds": [
            {"name": "hl", "connected": true},
            {"name": "bybit", "connected": false},
            {"name": "okx", "connected": false},
        ]});
        let msg = evaluate_health(&degraded).unwrap().unwrap();
        assert!(msg.contains("bybit") && msg.contains("okx") && !msg.contains("hl,"));
        assert!(evaluate_health(&json!({"status": "down"})).is_err());
        assert!(evaluate_health(&json!({})).is_err());
    }
}
