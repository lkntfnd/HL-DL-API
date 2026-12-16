//! High-engagement X posts from the API v2 recent search, ranked locally.
//! <https://docs.x.com/x-api/posts/search-recent-posts>, <https://docs.x.com/x-api/fundamentals/rate-limits>

use std::{collections::HashMap, fmt, sync::Arc, time::Duration};

use bytes::{Bytes, BytesMut};
use hldl_core::{Millis, Store, XPost, XReason, now_ms};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, RETRY_AFTER};
use serde::Deserialize;
use tokio::sync::watch;

use crate::{
    ConfigError, SourceError,
    backoff::Backoff,
    hl_poll::PollHealth,
    info::map_reqwest_err,
    news::{decode_entities, parse_date},
    parse::clean_text,
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub const FEED: &str = "x_search";
pub(crate) const BASE: &str = "https://api.x.com";
pub const DEFAULT_QUERY: &str = "(bitcoin OR ethereum OR crypto OR hyperliquid OR \"stock market\" OR stocks) lang:en -is:retweet -is:reply";
/// Billing is per post returned, so each request asks for few.
pub const MAX_RESULTS: u32 = 25;
pub const MIN_POLL_MINS: u64 = 5;
pub const MAX_POLL_MINS: u64 = 60;
const MAX_QUERY_CHARS: usize = 512;
const LOOKBACK_MS: Millis = 24 * 60 * 60_000;
const TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BODY: usize = 2 << 20;
const MAX_TEXT: usize = 600;
const MAX_AUTHOR: usize = 64;
const AUTH_RETRY: Duration = Duration::from_secs(60 * 60);
const MAX_RATE_WAIT: Duration = Duration::from_secs(60 * 60);

/// The bearer token; `Debug` never prints it.
#[derive(Clone, PartialEq, Eq)]
pub struct XToken(String);

impl XToken {
    pub fn new(raw: &str) -> Result<Self, ConfigError> {
        let t = raw.trim();
        let ok = !t.is_empty() && t.len() <= 1_024 && t.bytes().all(|b| b.is_ascii_graphic());
        if ok {
            Ok(Self(t.to_owned()))
        } else {
            Err(ConfigError::XToken)
        }
    }

    fn header(&self) -> Option<HeaderValue> {
        let mut v = HeaderValue::from_str(&format!("Bearer {}", self.0)).ok()?;
        v.set_sensitive(true);
        Some(v)
    }
}

impl fmt::Debug for XToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("XToken([redacted])")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XConfig {
    pub token: XToken,
    pub query: String,
    pub poll_every: Duration,
}

impl XConfig {
    pub fn new(token: &str, query: Option<&str>, poll_mins: u64) -> Result<Self, ConfigError> {
        let query = query
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .unwrap_or(DEFAULT_QUERY);
        if query.chars().count() > MAX_QUERY_CHARS || query.chars().any(char::is_control) {
            return Err(ConfigError::XQuery);
        }
        if !(MIN_POLL_MINS..=MAX_POLL_MINS).contains(&poll_mins) {
            return Err(ConfigError::XPollMins);
        }
        Ok(Self {
            token: XToken::new(token)?,
            query: query.to_owned(),
            poll_every: Duration::from_secs(poll_mins * 60),
        })
    }
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    data: Vec<RawPost>,
    #[serde(default)]
    includes: Includes,
}

#[derive(Default, Deserialize)]
struct Includes {
    #[serde(default)]
    users: Vec<RawUser>,
}

#[derive(Deserialize)]
struct RawUser {
    id: String,
    #[serde(default)]
    name: String,
    username: String,
}

#[derive(Deserialize)]
struct RawPost {
    id: String,
    text: String,
    author_id: Option<String>,
    created_at: Option<String>,
    public_metrics: Option<Metrics>,
}

#[derive(Deserialize)]
struct Metrics {
    #[serde(default, alias = "retweet_count")]
    repost_count: u64,
    #[serde(default)]
    reply_count: u64,
    #[serde(default)]
    like_count: u64,
    #[serde(default)]
    quote_count: u64,
    #[serde(default)]
    impression_count: Option<u64>,
}

fn is_id(s: &str) -> bool {
    (1..=19).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_handle(s: &str) -> bool {
    (1..=15).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn one_line(s: &str, max: usize) -> Option<String> {
    let text = decode_entities(s);
    let words: Vec<&str> = text.split_whitespace().collect();
    clean_text(&words.join(" "), max)
}

fn post_of(p: &RawPost, users: &HashMap<&str, &RawUser>) -> Option<XPost> {
    if !is_id(&p.id) {
        return None;
    }
    let user = users.get(p.author_id.as_deref()?)?;
    let m = p.public_metrics.as_ref()?;
    let created = parse_date(p.created_at.as_deref()?)?;
    let views = m.impression_count;
    Some(XPost {
        id: Arc::from(p.id.as_str()),
        author: Arc::from(
            one_line(&user.name, MAX_AUTHOR).unwrap_or_else(|| user.username.clone()),
        ),
        handle: Arc::from(user.username.as_str()),
        text: Arc::from(one_line(&p.text, MAX_TEXT)?),
        url: Arc::from(format!("https://x.com/{}/status/{}", user.username, p.id)),
        created,
        likes: m.like_count,
        reposts: m.repost_count,
        replies: m.reply_count,
        quotes: m.quote_count,
        views,
        engagement: XPost::score(
            m.like_count,
            m.repost_count,
            m.reply_count,
            m.quote_count,
            views,
        ),
    })
}

/// Posts without a known author, a creation time or metrics count as malformed.
pub(crate) fn parse_posts(body: &[u8]) -> Option<(Vec<XPost>, u64)> {
    let page: Page = serde_json::from_slice(body).ok()?;
    let users: HashMap<&str, &RawUser> = page
        .includes
        .users
        .iter()
        .filter(|u| is_handle(&u.username))
        .map(|u| (u.id.as_str(), u))
        .collect();
    let mut bad = 0;
    let mut out = Vec::new();
    for p in &page.data {
        match post_of(p, &users) {
            Some(p) => out.push(p),
            None => bad += 1,
        }
    }
    Some((out, bad))
}

fn rfc3339(ms: Millis) -> String {
    let secs = ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // Inverse of days_from_civil (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        rem % 3_600 / 60,
        rem % 60
    )
}

pub(crate) fn search_url(base: &str, query: &str, now: Millis) -> Option<reqwest::Url> {
    let mut u = reqwest::Url::parse(&format!("{base}/2/tweets/search/recent")).ok()?;
    u.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("max_results", &MAX_RESULTS.to_string())
        .append_pair("sort_order", "relevancy")
        .append_pair("start_time", &rfc3339(now - LOOKBACK_MS))
        .append_pair("post.fields", "created_at,public_metrics,author_id")
        .append_pair("expansions", "author_id")
        .append_pair("user.fields", "name,username");
    Some(u)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Posts(Bytes, Option<Duration>),
    RateLimited(Duration),
    Unauthorized(u16),
}

/// From `retry-after` (seconds) or `x-rate-limit-reset` (epoch seconds).
fn rate_wait(h: &HeaderMap, now: Millis) -> Option<Duration> {
    let int = |name: &str| {
        h.get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<i64>().ok())
    };
    let secs = int(RETRY_AFTER.as_str())
        .or_else(|| int("x-rate-limit-reset").map(|reset| reset - now.div_euclid(1_000)))?;
    Some(Duration::from_secs(u64::try_from(secs.max(1)).ok()?).min(MAX_RATE_WAIT))
}

pub(crate) async fn fetch(
    http: &reqwest::Client,
    url: reqwest::Url,
    token: &XToken,
) -> Result<Outcome, SourceError> {
    let auth = token.header().ok_or(SourceError::Transport)?;
    let mut resp = http
        .get(url)
        .timeout(TIMEOUT)
        .header(AUTHORIZATION, auth)
        .send()
        .await
        .map_err(|e| map_reqwest_err(&e))?;
    let status = resp.status();
    let now = now_ms();
    match status.as_u16() {
        200 => {}
        429 => {
            return Ok(Outcome::RateLimited(
                rate_wait(resp.headers(), now).unwrap_or(Duration::from_secs(15 * 60)),
            ));
        }
        401 | 403 => return Ok(Outcome::Unauthorized(status.as_u16())),
        s => return Err(SourceError::Status(s)),
    }
    let exhausted = resp
        .headers()
        .get("x-rate-limit-remaining")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.trim() == "0");
    let wait = if exhausted {
        rate_wait(resp.headers(), now)
    } else {
        None
    };
    let mut buf = BytesMut::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| map_reqwest_err(&e))? {
        if buf.len() + chunk.len() > MAX_BODY {
            return Err(SourceError::Decode);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(Outcome::Posts(buf.freeze(), wait))
}

fn set_reason(store: &Store, reason: Option<XReason>) {
    store.x.write().reason = reason;
}

pub(crate) async fn run(
    store: Arc<Store>,
    http: reqwest::Client,
    cfg: XConfig,
    base: String,
    mut shutdown: watch::Receiver<bool>,
) {
    {
        let mut x = store.x.write();
        x.enabled = true;
        x.reason = None;
    }
    let mut health = PollHealth::new(FEED);
    let mut backoff = Backoff::new();
    loop {
        let now = now_ms();
        let Some(url) = search_url(&base, &cfg.query, now) else {
            store.feeds.error(FEED, "invalid search URL");
            set_reason(&store, Some(XReason::Error));
            return;
        };
        let result = tokio::select! {
            r = fetch(&http, url, &cfg.token) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let delay = match result {
            Ok(Outcome::Posts(body, wait)) => match parse_posts(&body) {
                Some((posts, bad)) => {
                    if bad > 0 {
                        tracing::debug!(feed = FEED, skipped = bad, "malformed posts skipped");
                    }
                    let now = now_ms();
                    for p in posts {
                        store.ingest_x_post(p, now);
                    }
                    set_reason(&store, None);
                    health.ok(&store);
                    backoff.reset();
                    wait.unwrap_or(cfg.poll_every).max(cfg.poll_every)
                }
                None => {
                    health.fail(&store, &SourceError::Decode);
                    set_reason(&store, Some(XReason::Error));
                    cfg.poll_every
                }
            },
            Ok(Outcome::RateLimited(wait)) => {
                tracing::info!(feed = FEED, wait_secs = wait.as_secs(), "rate limited");
                store.feeds.error(FEED, "rate limited (HTTP 429)");
                wait.max(cfg.poll_every)
            }
            Ok(Outcome::Unauthorized(code)) => {
                tracing::warn!(
                    feed = FEED,
                    status = code,
                    "X API rejected the bearer token"
                );
                health.fail(&store, &SourceError::Status(code));
                set_reason(&store, Some(XReason::Error));
                AUTH_RETRY
            }
            Err(e) => {
                tracing::debug!(feed = FEED, error = %e, "search failed");
                health.fail(&store, &e);
                set_reason(&store, Some(XReason::Error));
                backoff
                    .next_delay(Duration::ZERO)
                    .saturating_mul(30)
                    .clamp(Duration::from_secs(60), cfg.poll_every)
            }
        };
        if sleep_or_shutdown(delay, &mut shutdown).await {
            return;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::test_http::{Canned, serve};

    // Shaped like SearchPostsRecentResponse in the X API v2 OpenAPI document (version 2.175).
    const PAGE: &str = r#"{
      "data": [
        {"id": "1868000000000000001", "text": "BTC breaks out &amp; funding flips\n\nthread \u202e", "author_id": "11",
         "created_at": "2026-12-16T20:00:00.000Z", "edit_history_post_ids": ["1868000000000000001"],
         "public_metrics": {"repost_count": 120, "reply_count": 30, "like_count": 900, "quote_count": 10, "bookmark_count": 44, "impression_count": 250000}},
        {"id": "1868000000000000002", "text": "ETH ETF flows", "author_id": "12",
         "created_at": "2026-12-16T21:00:00.000Z",
         "public_metrics": {"retweet_count": 5, "reply_count": 1, "like_count": 50, "quote_count": 0}},
        {"id": "1868000000000000003", "text": "no author", "author_id": "99",
         "created_at": "2026-12-16T21:00:00.000Z", "public_metrics": {"repost_count": 0, "reply_count": 0, "like_count": 0, "quote_count": 0}},
        {"id": "not-a-number", "text": "bad id", "author_id": "11",
         "created_at": "2026-12-16T21:00:00.000Z", "public_metrics": {"repost_count": 0, "reply_count": 0, "like_count": 0, "quote_count": 0}},
        {"id": "1868000000000000005", "text": "no metrics", "author_id": "11", "created_at": "2026-12-16T21:00:00.000Z"}
      ],
      "includes": {"users": [
        {"id": "11", "name": "Alice \u200bTrader", "username": "alice_t"},
        {"id": "12", "name": "", "username": "bob"},
        {"id": "13", "name": "Bad", "username": "has space"}
      ]},
      "meta": {"newest_id": "1868000000000000002", "oldest_id": "1868000000000000001", "result_count": 5}
    }"#;

    #[test]
    fn posts_parse_and_rank_by_engagement() {
        let (posts, bad) = parse_posts(PAGE.as_bytes()).unwrap();
        assert_eq!(bad, 3);
        let a = &posts[0];
        assert_eq!(&*a.id, "1868000000000000001");
        assert_eq!(&*a.author, "Alice Trader");
        assert_eq!(&*a.handle, "alice_t");
        assert_eq!(&*a.text, "BTC breaks out & funding flips thread");
        assert_eq!(&*a.url, "https://x.com/alice_t/status/1868000000000000001");
        assert_eq!(a.created, 1_797_451_200_000);
        assert_eq!(
            (a.likes, a.reposts, a.replies, a.quotes, a.views),
            (900, 120, 30, 10, Some(250_000))
        );
        assert_eq!(a.engagement, 900 + 120 + 30 + 10 + 2_500);
        let b = &posts[1];
        assert_eq!(
            (&*b.author, b.reposts, b.views, b.engagement),
            ("bob", 5, None, 56)
        );
        assert!(parse_posts(b"{}").unwrap().0.is_empty());
        assert!(parse_posts(b"not json").is_none());

        let store = Store::new(hldl_core::StoreConfig::default());
        for p in posts {
            store.ingest_x_post(p, 1_797_460_000_000);
        }
        let ranked = store.x.read().list(hldl_core::XSort::Engagement, 10);
        let ids: Vec<&str> = ranked.iter().map(|p| &*p.id).collect();
        assert_eq!(ids, ["1868000000000000001", "1868000000000000002"]);
    }

    #[test]
    fn config_checks_and_token_never_prints() {
        let c = XConfig::new(" AAAA%2Fsecret ", None, 30).unwrap();
        assert_eq!(c.query, DEFAULT_QUERY);
        assert!(DEFAULT_QUERY.chars().count() <= MAX_QUERY_CHARS);
        assert!(!format!("{c:?}").contains("secret"));
        assert_eq!(XConfig::new("", None, 30), Err(ConfigError::XToken));
        assert_eq!(XConfig::new("a b", None, 30), Err(ConfigError::XToken));
        assert_eq!(
            XConfig::new("t", Some(&"q".repeat(513)), 30),
            Err(ConfigError::XQuery)
        );
        assert_eq!(XConfig::new("t", None, 4), Err(ConfigError::XPollMins));
        assert_eq!(XConfig::new("t", Some(" btc "), 5).unwrap().query, "btc");
    }

    #[test]
    fn search_url_matches_the_documented_parameters() {
        let u = search_url(BASE, "btc OR \"stock market\"", 1_797_451_200_000).unwrap();
        assert_eq!(u.path(), "/2/tweets/search/recent");
        let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
        assert_eq!(q["query"], "btc OR \"stock market\"");
        assert_eq!(q["max_results"], "25");
        assert_eq!(q["sort_order"], "relevancy");
        assert_eq!(q["start_time"], "2026-12-15T20:00:00Z");
        assert_eq!(q["post.fields"], "created_at,public_metrics,author_id");
        assert_eq!(q["expansions"], "author_id");
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400_000), "2000-02-29T00:00:00Z");
    }

    fn canned(status: &'static str, headers: &[&str], body: &str) -> Canned {
        Canned {
            status,
            headers: headers.iter().map(|h| (*h).to_owned()).collect(),
            body: body.as_bytes().to_vec(),
            content_length: None,
        }
    }

    #[tokio::test]
    async fn stub_server_auth_rate_limits_and_errors() {
        let http = crate::info::build_http(false).unwrap();
        let token = XToken::new("stub-token-123").unwrap();
        let (addr, seen) = serve(vec![
            canned(
                "200 OK",
                &[
                    "Content-Type: application/json",
                    "x-rate-limit-remaining: 449",
                ],
                PAGE,
            ),
            canned(
                "200 OK",
                &[
                    "Content-Type: application/json",
                    "x-rate-limit-remaining: 0",
                    "retry-after: 120",
                ],
                "{}",
            ),
            canned(
                "429 Too Many Requests",
                &["Content-Type: application/json", "retry-after: 900"],
                r#"{"title":"Too Many Requests"}"#,
            ),
            canned("401 Unauthorized", &[], r#"{"title":"Unauthorized"}"#),
            canned("503 Service Unavailable", &[], ""),
        ]);
        let base = format!("http://{addr}");
        let url = || search_url(&base, DEFAULT_QUERY, now_ms()).unwrap();
        let Outcome::Posts(body, wait) = fetch(&http, url(), &token).await.unwrap() else {
            panic!("expected posts");
        };
        assert_eq!(wait, None);
        assert_eq!(parse_posts(&body).unwrap().0.len(), 2);
        assert_eq!(
            fetch(&http, url(), &token).await.unwrap(),
            Outcome::Posts(Bytes::from_static(b"{}"), Some(Duration::from_secs(120)))
        );
        assert_eq!(
            fetch(&http, url(), &token).await.unwrap(),
            Outcome::RateLimited(Duration::from_secs(900))
        );
        assert_eq!(
            fetch(&http, url(), &token).await.unwrap(),
            Outcome::Unauthorized(401)
        );
        assert!(matches!(
            fetch(&http, url(), &token).await,
            Err(SourceError::Status(503))
        ));
        let req = seen.join().unwrap();
        assert!(
            req[0].contains("authorization: Bearer stub-token-123")
                || req[0].contains("Authorization: Bearer stub-token-123")
        );
        assert!(req[0].starts_with("GET /2/tweets/search/recent?query="));
    }

    #[tokio::test]
    async fn poller_marks_the_feed_enabled_and_ingests() {
        let store = Arc::new(Store::new(hldl_core::StoreConfig::default()));
        let http = crate::info::build_http(false).unwrap();
        let recent = rfc3339(now_ms() - 60 * 60_000);
        let page = PAGE
            .replace("2026-12-16T20:00:00.000Z", &recent)
            .replace("2026-12-16T21:00:00.000Z", &recent);
        let (addr, _seen) = serve(vec![canned(
            "200 OK",
            &["Content-Type: application/json"],
            &page,
        )]);
        let cfg = XConfig::new("stub", None, 5).unwrap();
        let (tx, shutdown) = watch::channel(false);
        let task = tokio::spawn(run(
            Arc::clone(&store),
            http,
            cfg,
            format!("http://{addr}"),
            shutdown,
        ));
        for _ in 0..100 {
            if store.x.read().len() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        tx.send(true).unwrap();
        task.await.unwrap();
        let x = store.x.read();
        assert_eq!((x.enabled, x.reason, x.len()), (true, None, 2));
    }
}
