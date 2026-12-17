//! Per-channel delivery: bounded queue, rate limit, retries, signing.

use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use hmac::{Hmac, KeyInit, Mac};
use serde::Serialize;
use sha2::Sha256;
use tokio::sync::{mpsc, watch};

use crate::{
    FiredAlert,
    config::{ChannelConfig, Target},
    format::{Message, clean, discord_text, telegram_html},
};

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// Only read to find a `retry_after`.
const MAX_ERROR_BODY: usize = 8 * 1024;

#[derive(Debug)]
pub(crate) struct Outgoing {
    pub alert: FiredAlert,
    pub message: Message,
    /// 32 hex characters, the same on every retry and channel: webhook `id` and `X-HLDL-Delivery`.
    pub delivery_id: String,
}

impl Outgoing {
    pub(crate) fn new(alert: FiredAlert, message: Message) -> Self {
        Self {
            alert,
            message,
            delivery_id: delivery_id(),
        }
    }
}

/// 128 bits as 32 lowercase hex characters, unique across alerts and restarts; not a secret.
fn delivery_id() -> String {
    use std::{
        collections::hash_map::RandomState,
        hash::{BuildHasher, Hasher},
        sync::OnceLock,
        time::{SystemTime, UNIX_EPOCH},
    };
    static SEED: OnceLock<RandomState> = OnceLock::new();
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seed = SEED.get_or_init(RandomState::new);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let half = |lane: u8| {
        let mut h = seed.build_hasher();
        h.write_u8(lane);
        h.write_u64(n);
        h.write_u128(nanos);
        h.write_u32(std::process::id());
        h.finish()
    };
    format!("{:016x}{:016x}", half(0), half(1))
}

#[derive(Debug, Default)]
pub(crate) struct Counters {
    pub enqueued: AtomicU64,
    pub delivered: AtomicU64,
    pub failed: AtomicU64,
    pub dropped: AtomicU64,
    pub retries: AtomicU64,
}

fn bump(c: &AtomicU64) {
    c.fetch_add(1, Ordering::Relaxed);
}

/// Production: 4 attempts, 1 s doubling, waits capped at 60 s.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RetryPolicy {
    pub attempts: u32,
    pub base: Duration,
    pub max_wait: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            base: Duration::from_secs(1),
            max_wait: Duration::from_secs(60),
        }
    }
}

impl RetryPolicy {
    /// `retry` is 0-based; `Retry-After` wins over backoff, both capped at `max_wait`.
    fn wait(&self, retry: u32, retry_after: Option<Duration>) -> Duration {
        let backoff = self.base.saturating_mul(2u32.saturating_pow(retry));
        retry_after.unwrap_or(backoff).min(self.max_wait)
    }
}

/// At most `per_min` sends in any 60 s.
#[derive(Debug)]
pub(crate) struct RateLimiter {
    per_min: usize,
    window: Duration,
    sent: VecDeque<Instant>,
}

impl RateLimiter {
    pub fn new(per_min: u32) -> Self {
        let per_min = usize::try_from(per_min.max(1)).unwrap_or(1);
        Self {
            per_min,
            window: Duration::from_secs(60),
            sent: VecDeque::with_capacity(per_min),
        }
    }
    /// `None` means send now.
    pub fn delay(&mut self, now: Instant) -> Option<Duration> {
        while self
            .sent
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.window)
        {
            self.sent.pop_front();
        }
        if self.sent.len() < self.per_min {
            return None;
        }
        self.sent
            .front()
            .map(|t| (*t + self.window).saturating_duration_since(now))
    }
    pub fn record(&mut self, now: Instant) {
        self.sent.push_back(now);
        while self.sent.len() > self.per_min {
            self.sent.pop_front();
        }
    }
}

/// `sha256=<hex>` of HMAC-SHA256(`key`, `<ts>.<body>`).
pub(crate) fn signature(key: &[u8], ts: &str, body: &[u8]) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(key) else {
        // HMAC accepts keys of any length; this branch is unreachable.
        return String::new();
    };
    mac.update(ts.as_bytes());
    mac.update(b".");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

pub(crate) async fn shutdown_signal(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            return;
        }
    }
}

async fn sleep_or_shutdown(d: Duration, rx: &mut watch::Receiver<bool>) -> bool {
    tokio::select! {
        () = tokio::time::sleep(d) => false,
        () = shutdown_signal(rx) => true,
    }
}

/// 10 s timeout, no redirects.
pub(crate) fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .connect_timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("hldl-alerts/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.without_url().to_string())
}

#[derive(Serialize)]
struct WebhookBody<'a> {
    id: &'a str,
    rule: &'a str,
    kind: &'a str,
    time: i64,
    subject: &'a str,
    text: &'a str,
    data: &'a serde_json::Value,
}

enum Attempt {
    Done,
    Retry {
        after: Option<Duration>,
        reason: String,
    },
    Fatal(String),
}

fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn parse_retry_after(v: &str) -> Option<Duration> {
    let secs: f64 = v.trim().parse().ok()?;
    (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs.min(86_400.0)))
}

/// Telegram puts it in `parameters.retry_after`, Discord in `retry_after`.
fn body_retry_after(body: &[u8]) -> Option<Duration> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let n = v
        .get("parameters")
        .and_then(|p| p.get("retry_after"))
        .or_else(|| v.get("retry_after"))?;
    parse_retry_after(&n.to_string())
}

async fn read_capped(mut resp: reqwest::Response) -> Vec<u8> {
    let mut out = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        let room = MAX_ERROR_BODY.saturating_sub(out.len());
        out.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if out.len() >= MAX_ERROR_BODY {
            break;
        }
    }
    out
}

async fn attempt(client: &reqwest::Client, target: &Target, out: &Outgoing) -> Attempt {
    let a = &out.alert;
    let request = match target {
        Target::Telegram {
            token,
            chat_id,
            api_base,
        } => {
            let body = serde_json::json!({
                "chat_id": chat_id,
                "text": telegram_html(&a.rule, &out.message),
                "parse_mode": "HTML",
                "link_preview_options": { "is_disabled": true },
            });
            // The URL holds the token: built here, dropped with the request.
            client
                .post(format!("{api_base}/bot{}/sendMessage", token.expose()))
                .json(&body)
        }
        Target::Discord { url, mention } => {
            let text = discord_text(&a.rule, &out.message);
            // `parse` and `users` are mutually exclusive; `users` alone pings exactly that user.
            let body = match mention {
                Some(id) => serde_json::json!({
                    "content": format!("<@{id}> {text}"),
                    "allowed_mentions": { "users": [id] },
                }),
                None => serde_json::json!({
                    "content": text,
                    "allowed_mentions": { "parse": [] },
                }),
            };
            client.post(url.expose()).json(&body)
        }
        Target::Webhook { url, secret } => {
            let body = WebhookBody {
                id: &out.delivery_id,
                rule: &a.rule,
                kind: a.kind.as_str(),
                time: a.time,
                subject: &a.subject,
                text: &a.text,
                data: &a.data,
            };
            let bytes = match serde_json::to_vec(&body) {
                Ok(b) => b,
                Err(e) => return Attempt::Fatal(format!("encode body: {e}")),
            };
            let mut req = client
                .post(url.expose())
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header("X-HLDL-Delivery", out.delivery_id.as_str());
            if let Some(key) = secret {
                let ts = unix_secs().to_string();
                let sig = signature(key.expose().as_bytes(), &ts, &bytes);
                req = req
                    .header("X-HLDL-Timestamp", ts)
                    .header("X-HLDL-Signature", sig);
            }
            req.body(bytes)
        }
    };
    let resp = match request.send().await {
        Ok(r) => r,
        Err(e) => {
            let e = e.without_url();
            let reason = e.to_string();
            return if e.is_builder() {
                Attempt::Fatal(reason)
            } else {
                Attempt::Retry {
                    after: None,
                    reason,
                }
            };
        }
    };
    let status = resp.status();
    if status.is_success() {
        return Attempt::Done;
    }
    let reason = format!("HTTP {}", status.as_u16());
    let header_wait = resp
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after);
    if status.as_u16() == 429 {
        let after = match header_wait {
            Some(d) => Some(d),
            None => body_retry_after(&read_capped(resp).await),
        };
        Attempt::Retry { after, reason }
    } else if status.is_server_error() {
        Attempt::Retry {
            after: header_wait,
            reason,
        }
    } else {
        match error_text(&read_capped(resp).await) {
            Some(text) => Attempt::Fatal(format!("{reason}: {text}")),
            None => Attempt::Fatal(reason),
        }
    }
}

/// Telegram's `description` or Discord's `message`, cleaned and capped; neither carries the token or URL.
fn error_text(body: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(body).ok()?;
    let s = v
        .get("description")
        .or_else(|| v.get("message"))?
        .as_str()?;
    let s = clean(s);
    let capped: String = s.chars().take(200).collect();
    (!capped.is_empty()).then_some(capped)
}

/// One attempt, no retry: the result of a test message.
pub(crate) async fn send_once(target: &Target, out: &Outgoing) -> Result<(), String> {
    let client = http_client()?;
    match attempt(&client, target, out).await {
        Attempt::Done => Ok(()),
        Attempt::Retry { reason, .. } | Attempt::Fatal(reason) => Err(reason),
    }
}

enum Outcome {
    Delivered,
    Failed(String),
    Shutdown,
}

async fn deliver(
    client: &reqwest::Client,
    target: &Target,
    out: &Outgoing,
    policy: RetryPolicy,
    counters: &Counters,
    shutdown: &mut watch::Receiver<bool>,
) -> Outcome {
    let mut retry = 0;
    loop {
        let result = tokio::select! {
            r = attempt(client, target, out) => r,
            () = shutdown_signal(shutdown) => return Outcome::Shutdown,
        };
        match result {
            Attempt::Done => return Outcome::Delivered,
            Attempt::Fatal(reason) => return Outcome::Failed(reason),
            Attempt::Retry { after, reason } => {
                if retry + 1 >= policy.attempts {
                    return Outcome::Failed(format!("{reason} after {} attempts", retry + 1));
                }
                let wait = policy.wait(retry, after);
                tracing::debug!(error = %reason, wait_ms = wait.as_millis(), "alert delivery retry");
                bump(&counters.retries);
                if sleep_or_shutdown(wait, shutdown).await {
                    return Outcome::Shutdown;
                }
                retry += 1;
            }
        }
    }
}

pub(crate) async fn run_channel(
    cfg: ChannelConfig,
    mut rx: mpsc::Receiver<Arc<Outgoing>>,
    counters: Arc<Counters>,
    client: Option<reqwest::Client>,
    policy: RetryPolicy,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut limiter = RateLimiter::new(cfg.rate_per_min);
    loop {
        let item = tokio::select! {
            biased;
            () = shutdown_signal(&mut shutdown) => break,
            m = rx.recv() => match m {
                Some(m) => m,
                None => break,
            },
        };
        let Some(client) = &client else {
            bump(&counters.failed);
            continue;
        };
        if let Some(wait) = limiter.delay(Instant::now()) {
            tracing::debug!(channel = %cfg.name, wait_ms = wait.as_millis(), "alert rate limit");
            if sleep_or_shutdown(wait, &mut shutdown).await {
                bump(&counters.dropped);
                break;
            }
        }
        limiter.record(Instant::now());
        match deliver(client, &cfg.target, &item, policy, &counters, &mut shutdown).await {
            Outcome::Delivered => bump(&counters.delivered),
            Outcome::Failed(reason) => {
                bump(&counters.failed);
                tracing::warn!(
                    channel = %cfg.name,
                    kind = cfg.kind.as_str(),
                    rule = %item.alert.rule,
                    error = %reason,
                    "alert delivery failed"
                );
            }
            Outcome::Shutdown => {
                bump(&counters.dropped);
                break;
            }
        }
    }
    rx.close();
    while rx.try_recv().is_ok() {
        bump(&counters.dropped);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use std::{
        io::{BufRead as _, BufReader, Read as _, Write as _},
        net::TcpListener,
        sync::Mutex,
    };

    use super::*;
    use crate::{config::RuleKind, secret::Secret};

    #[test]
    fn hmac_signature_known_vectors() {
        // Published vector: HMAC-SHA256("key", "The quick brown fox jumps over the lazy dog").
        let mut mac = Hmac::<Sha256>::new_from_slice(b"key").unwrap();
        mac.update(b"The quick brown fox jumps over the lazy dog");
        assert_eq!(
            hex::encode(mac.finalize().into_bytes()),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        // Reference: `printf '%s' '1700000000.{"rule":"x"}' | openssl dgst -sha256 -hmac key`.
        assert_eq!(
            signature(b"key", "1700000000", br#"{"rule":"x"}"#),
            "sha256=a2f8b08193bd626a5b822d24688b5d75c3ab6249a0bee25d67570636d03df1eb"
        );
    }

    #[test]
    fn rate_limiter_sliding_window() {
        let mut rl = RateLimiter::new(2);
        let t0 = Instant::now();
        assert_eq!(rl.delay(t0), None);
        rl.record(t0);
        assert_eq!(rl.delay(t0 + Duration::from_secs(1)), None);
        rl.record(t0 + Duration::from_secs(1));
        assert_eq!(
            rl.delay(t0 + Duration::from_secs(10)),
            Some(Duration::from_secs(50))
        );
        assert_eq!(rl.delay(t0 + Duration::from_secs(60)), None);
        rl.record(t0 + Duration::from_secs(60));
        assert_eq!(
            rl.delay(t0 + Duration::from_secs(60)),
            Some(Duration::from_secs(1))
        );
        assert!(rl.sent.len() <= 2);
    }

    #[test]
    fn retry_wait_honours_retry_after_and_caps() {
        let p = RetryPolicy::default();
        assert_eq!(p.wait(0, None), Duration::from_secs(1));
        assert_eq!(p.wait(2, None), Duration::from_secs(4));
        assert_eq!(p.wait(30, None), Duration::from_secs(60));
        assert_eq!(
            p.wait(0, Some(Duration::from_secs(7))),
            Duration::from_secs(7)
        );
        assert_eq!(
            p.wait(0, Some(Duration::from_secs(3_600))),
            Duration::from_secs(60)
        );
        assert_eq!(parse_retry_after("12"), Some(Duration::from_secs(12)));
        assert_eq!(parse_retry_after("0.5"), Some(Duration::from_millis(500)));
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), None);
        assert_eq!(parse_retry_after("-1"), None);
        assert_eq!(
            body_retry_after(br#"{"ok":false,"error_code":429,"parameters":{"retry_after":3}}"#),
            Some(Duration::from_secs(3))
        );
        assert_eq!(
            body_retry_after(br#"{"message":"rate limited","retry_after":0.25,"global":false}"#),
            Some(Duration::from_millis(250))
        );
    }

    #[derive(Clone, Debug)]
    pub(crate) struct Seen {
        pub path: String,
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    impl Seen {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    pub(crate) type Reply = (u16, Vec<(&'static str, String)>, String);

    pub(crate) fn stub(script: Vec<Reply>) -> (String, Arc<Mutex<Vec<Seen>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback (needs no sandbox)");
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut i = 0usize;
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line.is_empty() {
                    continue;
                }
                let path = line.split_whitespace().nth(1).unwrap_or("").to_owned();
                let mut headers = Vec::new();
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    reader.read_line(&mut h).unwrap();
                    let h = h.trim_end().to_owned();
                    if h.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            len = v.trim().parse().unwrap_or(0);
                        }
                        headers.push((k.trim().to_owned(), v.trim().to_owned()));
                    }
                }
                let mut body = vec![0u8; len];
                reader.read_exact(&mut body).unwrap();
                log.lock().unwrap().push(Seen {
                    path,
                    headers,
                    body: String::from_utf8_lossy(&body).into_owned(),
                });
                let (status, extra, resp_body) = script[i.min(script.len() - 1)].clone();
                i += 1;
                let mut resp = format!(
                    "HTTP/1.1 {status} X\r\ncontent-length: {}\r\ncontent-type: application/json\r\nconnection: close\r\n",
                    resp_body.len()
                );
                for (k, v) in extra {
                    resp.push_str(&format!("{k}: {v}\r\n"));
                }
                resp.push_str("\r\n");
                resp.push_str(&resp_body);
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), seen)
    }

    pub(crate) fn outgoing() -> Outgoing {
        Outgoing::new(
            FiredAlert {
                id: 1,
                rule: "big-liqs".to_owned(),
                kind: RuleKind::Liquidation,
                time: 1_700_000_000_000,
                subject: "hyperliquid:BTC:long".to_owned(),
                text: "Liquidation: BTC long $2,000,000".to_owned(),
                data: serde_json::json!({"coin": "BTC"}),
                channels: vec!["c".to_owned()],
            },
            Message {
                title: "Liquidation: BTC long $2,000,000 @here".to_owned(),
                lines: vec!["<b>x</b>".to_owned()],
            },
        )
    }

    fn fast() -> RetryPolicy {
        RetryPolicy {
            attempts: 4,
            base: Duration::from_millis(10),
            max_wait: Duration::from_millis(1_500),
        }
    }

    async fn run_once(target: Target, policy: RetryPolicy) -> (Outcome, Counters) {
        let client = http_client().unwrap();
        let counters = Counters::default();
        let (_tx, mut rx) = watch::channel(false);
        let out = outgoing();
        let r = deliver(&client, &target, &out, policy, &counters, &mut rx).await;
        (r, counters)
    }

    #[tokio::test]
    async fn retries_429_honouring_retry_after_then_succeeds() {
        let (base, seen) = stub(vec![
            (429, vec![("retry-after", "1".to_owned())], "{}".to_owned()),
            (200, vec![], "{}".to_owned()),
        ]);
        let target = Target::Webhook {
            url: Secret::new(format!("{base}/hook")),
            secret: None,
        };
        let t0 = Instant::now();
        let (outcome, counters) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        assert!(
            t0.elapsed() >= Duration::from_millis(950),
            "{:?}",
            t0.elapsed()
        );
        assert_eq!(counters.retries.load(Ordering::Relaxed), 1);
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn retry_after_is_capped_and_attempts_are_bounded() {
        let (base, seen) = stub(vec![(
            503,
            vec![("retry-after", "3600".to_owned())],
            "{}".to_owned(),
        )]);
        let target = Target::Webhook {
            url: Secret::new(format!("{base}/hook")),
            secret: None,
        };
        let policy = RetryPolicy {
            attempts: 3,
            base: Duration::from_millis(5),
            max_wait: Duration::from_millis(20),
        };
        let t0 = Instant::now();
        let (outcome, counters) = run_once(target, policy).await;
        assert!(t0.elapsed() < Duration::from_secs(5));
        match outcome {
            Outcome::Failed(r) => assert_eq!(r, "HTTP 503 after 3 attempts"),
            _ => panic!("expected failure"),
        }
        assert_eq!(counters.retries.load(Ordering::Relaxed), 2);
        assert_eq!(seen.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn client_errors_are_not_retried() {
        let (base, seen) = stub(vec![(400, vec![], "{}".to_owned())]);
        let target = Target::Discord {
            url: Secret::new(format!("{base}/api/webhooks/1/tok")),
            mention: None,
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Failed(ref r) if r == "HTTP 400"));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn redirects_are_not_followed() {
        let (base, seen) = stub(vec![(
            302,
            vec![("location", "http://127.0.0.1:9/elsewhere".to_owned())],
            String::new(),
        )]);
        let target = Target::Webhook {
            url: Secret::new(format!("{base}/hook")),
            secret: None,
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Failed(ref r) if r == "HTTP 302"));
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn telegram_429_uses_body_retry_after_and_sends_html() {
        let (base, seen) = stub(vec![
            (
                429,
                vec![],
                r#"{"ok":false,"error_code":429,"parameters":{"retry_after":1}}"#.to_owned(),
            ),
            (200, vec![], r#"{"ok":true}"#.to_owned()),
        ]);
        let target = Target::Telegram {
            token: Secret::new("123456789:AAH-token"),
            chat_id: "-100".to_owned(),
            api_base: base,
        };
        let t0 = Instant::now();
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        assert!(t0.elapsed() >= Duration::from_millis(950));
        let seen = seen.lock().unwrap();
        assert_eq!(seen[1].path, "/bot123456789:AAH-token/sendMessage");
        let body: serde_json::Value = serde_json::from_str(&seen[1].body).unwrap();
        assert_eq!(body["parse_mode"], "HTML");
        assert_eq!(body["chat_id"], "-100");
        let text = body["text"].as_str().unwrap();
        assert!(text.starts_with("<b>Liquidation: BTC long $2,000,000 @here</b>"));
        assert!(text.contains("&lt;b&gt;x&lt;/b&gt;"));
    }

    #[tokio::test]
    async fn discord_payload_disables_mentions() {
        let (base, seen) = stub(vec![(204, vec![], String::new())]);
        let target = Target::Discord {
            url: Secret::new(format!("{base}/api/webhooks/1/tok")),
            mention: None,
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        let seen = seen.lock().unwrap();
        let body: serde_json::Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(body["allowed_mentions"], serde_json::json!({"parse": []}));
        let content = body["content"].as_str().unwrap();
        assert!(content.contains("@\u{200B}here") && !content.contains("@here"));
    }

    #[tokio::test]
    async fn discord_mention_pings_only_the_configured_user() {
        let (base, seen) = stub(vec![(204, vec![], String::new())]);
        let target = Target::Discord {
            url: Secret::new(format!("{base}/api/webhooks/1/tok")),
            mention: Some("123456789012345678".to_owned()),
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        let seen = seen.lock().unwrap();
        let body: serde_json::Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(
            body["allowed_mentions"],
            serde_json::json!({"users": ["123456789012345678"]})
        );
        let content = body["content"].as_str().unwrap();
        assert!(
            content.starts_with(
                "<@123456789012345678> **Liquidation: BTC long $2,000,000 @\u{200B}here**"
            ),
            "{content}"
        );
    }

    #[tokio::test]
    async fn client_error_carries_the_provider_description() {
        let (base, _) = stub(vec![(
            400,
            vec![],
            r#"{"ok":false,"error_code":400,"description":"Bad Request: chat not found\n"}"#
                .to_owned(),
        )]);
        let target = Target::Telegram {
            token: Secret::new("123456789:AAH-token"),
            chat_id: "-100".to_owned(),
            api_base: base,
        };
        let r = send_once(&target, &outgoing()).await;
        assert_eq!(r, Err("HTTP 400: Bad Request: chat not found".to_owned()));
    }

    #[tokio::test]
    async fn webhook_is_signed_over_timestamp_and_body() {
        let (base, seen) = stub(vec![(200, vec![], "{}".to_owned())]);
        let key = "0123456789abcdef-signing";
        let target = Target::Webhook {
            url: Secret::new(format!("{base}/hook")),
            secret: Some(Secret::new(key)),
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        let seen = seen.lock().unwrap();
        let req = &seen[0];
        let ts = req.header("x-hldl-timestamp").unwrap();
        let sig = req.header("x-hldl-signature").unwrap();
        assert_eq!(sig, signature(key.as_bytes(), ts, req.body.as_bytes()));
        let now = unix_secs();
        let ts: u64 = ts.parse().unwrap();
        assert!(now.abs_diff(ts) < 60);
        let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
        assert_eq!(body["rule"], "big-liqs");
        assert_eq!(body["kind"], "liquidation");
        assert_eq!(body["time"], 1_700_000_000_000_i64);
        assert_eq!(body["subject"], "hyperliquid:BTC:long");
        assert_eq!(body["data"]["coin"], "BTC");
        assert!(body["text"].is_string());
        let id = body["id"].as_str().unwrap();
        assert_eq!(id.len(), 32);
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(req.header("x-hldl-delivery"), Some(id));
        assert_eq!(
            body.as_object().unwrap().len(),
            7,
            "exactly id, rule, kind, time, subject, text, data"
        );
    }

    #[tokio::test]
    async fn delivery_id_is_stable_across_retries_and_unique_per_alert() {
        let (base, seen) = stub(vec![
            (503, vec![], "{}".to_owned()),
            (200, vec![], "{}".to_owned()),
        ]);
        let target = Target::Webhook {
            url: Secret::new(format!("{base}/hook")),
            secret: Some(Secret::new("k")),
        };
        let (outcome, _) = run_once(target, fast()).await;
        assert!(matches!(outcome, Outcome::Delivered));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        let ids: Vec<String> = seen
            .iter()
            .map(|r| {
                let body: serde_json::Value = serde_json::from_str(&r.body).unwrap();
                assert_eq!(r.header("x-hldl-delivery"), body["id"].as_str());
                body["id"].as_str().unwrap().to_owned()
            })
            .collect();
        assert_eq!(ids[0], ids[1], "a retry carries the same id");

        let many: std::collections::HashSet<String> =
            (0..10_000).map(|_| outgoing().delivery_id).collect();
        assert_eq!(many.len(), 10_000);
        assert!(!many.contains(&ids[0]));
    }

    #[tokio::test]
    async fn transport_errors_never_contain_the_url() {
        let target = Target::Telegram {
            token: Secret::new("123456789:AAH-super-secret"),
            chat_id: "1".to_owned(),
            api_base: "http://127.0.0.1:9".to_owned(),
        };
        let policy = RetryPolicy {
            attempts: 2,
            base: Duration::from_millis(1),
            max_wait: Duration::from_millis(1),
        };
        let (outcome, _) = run_once(target, policy).await;
        match outcome {
            Outcome::Failed(r) => {
                assert!(
                    !r.contains("super-secret") && !r.contains("127.0.0.1"),
                    "{r}"
                );
            }
            _ => panic!("expected failure"),
        }
    }
}
