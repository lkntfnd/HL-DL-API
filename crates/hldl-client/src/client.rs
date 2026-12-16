//! The HTTP client: configuration, request execution and error mapping.

use std::{
    fmt,
    net::{IpAddr, Ipv6Addr},
    str::FromStr,
    sync::Arc,
    time::Duration,
};

use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, ACCEPT_ENCODING, HeaderMap, HeaderName, HeaderValue, RETRY_AFTER},
    redirect,
};
use serde::de::DeserializeOwned;

use crate::{
    error::{Error, Result, api_error},
    params::Query,
};

/// Header that carries the API key.
const KEY_HEADER: HeaderName = HeaderName::from_static("x-api-key");
/// Longest key the server accepts.
const MAX_KEY_BYTES: usize = 256;
/// Default total time of one request.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Default time a stream may stay silent. The server sends a comment line
/// every 15 s, so silence beyond this means the connection is dead.
pub const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(45);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Most bytes kept from an error body.
const MAX_ERROR_BODY: usize = 64 * 1024;
/// Default largest response body read (64 MiB). The largest API responses
/// are a few MiB.
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 64 << 20;

/// An API key. It is sent as `X-API-Key` and never printed: `Debug` shows
/// only its length.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Validates a key: surrounding whitespace is trimmed, the rest must be
    /// 1 to 256 visible ASCII characters.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for an empty, too long or non-ASCII key.
    pub fn new(key: impl AsRef<str>) -> Result<Self> {
        let key = key.as_ref().trim();
        if key.is_empty() {
            return Err(Error::invalid("the API key is empty"));
        }
        if key.len() > MAX_KEY_BYTES {
            return Err(Error::invalid(format!(
                "the API key is longer than {MAX_KEY_BYTES} bytes"
            )));
        }
        if !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::invalid(
                "the API key must be visible ASCII without spaces",
            ));
        }
        Ok(Self(key.to_owned()))
    }

    fn header_value(&self) -> Result<HeaderValue> {
        let mut v = HeaderValue::from_str(&self.0)
            .map_err(|_| Error::invalid("the API key is not a valid header value"))?;
        v.set_sensitive(true);
        Ok(v)
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ApiKey(<redacted, {} bytes>)", self.0.len())
    }
}

impl FromStr for ApiKey {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Self::new(s)
    }
}

/// A key as given, before validation. `Debug` shows only its length.
#[derive(Clone)]
struct RawKey(String);

impl fmt::Debug for RawKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<redacted, {} bytes>", self.0.len())
    }
}

/// Builds a [`Client`].
#[derive(Clone, Debug)]
pub struct ClientBuilder {
    base_url: String,
    api_key: Option<RawKey>,
    timeout: Duration,
    stream_idle_timeout: Duration,
    user_agent: String,
    max_response_bytes: usize,
    allow_insecure_http: bool,
}

impl ClientBuilder {
    fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: None,
            timeout: DEFAULT_TIMEOUT,
            stream_idle_timeout: DEFAULT_STREAM_IDLE_TIMEOUT,
            user_agent: format!("hldl-client/{}", env!("CARGO_PKG_VERSION")),
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            allow_insecure_http: false,
        }
    }

    /// Largest response body read (default 64 MiB, at least 1 KiB). A larger
    /// body fails with [`Error::TooLarge`] without being read in full.
    #[must_use]
    pub fn max_response_bytes(mut self, bytes: usize) -> Self {
        self.max_response_bytes = bytes.max(1024);
        self
    }

    /// Allow an API key over plain `http` to a host that is not loopback
    /// (default `false`). The key then travels in clear text, readable by
    /// anyone on the path; use `https` instead where you can. `http` to
    /// `localhost`, `127.0.0.0/8` or `::1` is always allowed.
    #[must_use]
    pub fn allow_insecure_http(mut self, allow: bool) -> Self {
        self.allow_insecure_http = allow;
        self
    }

    /// The API key sent as `X-API-Key`. Without one only `/health` and
    /// `/api/poly/health` work.
    #[must_use]
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(RawKey(key.into()));
        self
    }

    /// Total time of one request (default 30 s). The server answers within
    /// 30 s itself. Streams are not cut by it, see
    /// [`stream_idle_timeout`](Self::stream_idle_timeout).
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// How long a stream may stay silent before it counts as broken
    /// (default 45 s; the server sends a keep-alive every 15 s).
    #[must_use]
    pub fn stream_idle_timeout(mut self, timeout: Duration) -> Self {
        self.stream_idle_timeout = timeout;
        self
    }

    /// The `User-Agent` header.
    #[must_use]
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Builds the client.
    ///
    /// # Errors
    /// [`Error::InvalidInput`] for a base URL that is not `http` or `https`,
    /// carries credentials, a query or a fragment, for an invalid key, or
    /// for a key with a plain `http` URL to a host that is not loopback
    /// (unless [`allow_insecure_http`](Self::allow_insecure_http));
    /// [`Error::Http`] when the HTTP stack cannot start.
    pub fn build(self) -> Result<Client> {
        let base = parse_base_url(&self.base_url)?;
        let key = self
            .api_key
            .as_ref()
            .map(|k| ApiKey::new(&k.0))
            .transpose()?;
        if key.is_some()
            && base.scheme() == "http"
            && !is_loopback(&base)
            && !self.allow_insecure_http
        {
            return Err(Error::invalid(
                "the API key would be sent in clear text over plain http to a host that is \
                 not loopback; use https, or allow_insecure_http(true) to accept that",
            ));
        }
        let http = |read_timeout: Option<Duration>| -> Result<reqwest::Client> {
            let mut b = reqwest::Client::builder()
                .user_agent(&self.user_agent)
                .connect_timeout(CONNECT_TIMEOUT)
                // A redirect would resend the key header to another host.
                .redirect(redirect::Policy::none());
            b = match read_timeout {
                Some(t) => b.read_timeout(t),
                None => b.timeout(self.timeout),
            };
            Ok(b.build()?)
        };
        Ok(Client {
            inner: Arc::new(Inner {
                http: http(None)?,
                stream_http: http(Some(self.stream_idle_timeout))?,
                base,
                key,
                max_response_bytes: self.max_response_bytes,
            }),
        })
    }
}

/// `localhost` (and `*.localhost`), `127.0.0.0/8`, `::1`, or an
/// IPv4-mapped loopback address.
fn is_loopback(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    // IPv6 literals come bracketed.
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback(),
        Ok(IpAddr::V6(ip)) => {
            ip == Ipv6Addr::LOCALHOST || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
        Err(_) => {
            let d = bare.trim_end_matches('.').to_ascii_lowercase();
            d == "localhost" || d.ends_with(".localhost")
        }
    }
}

fn parse_base_url(raw: &str) -> Result<Url> {
    let mut url =
        Url::parse(raw.trim()).map_err(|e| Error::invalid(format!("invalid base URL: {e}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error::invalid("the base URL must use http or https"));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(Error::invalid("the base URL has no host"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::invalid(
            "the base URL must not carry credentials; pass the key with api_key",
        ));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(Error::invalid(
            "the base URL must not have a query or fragment",
        ));
    }
    // Paths are appended segment by segment: a prefix such as `/hldl` stays.
    if let Ok(mut segs) = url.path_segments_mut() {
        segs.pop_if_empty();
    }
    Ok(url)
}

#[derive(Debug)]
struct Inner {
    http: reqwest::Client,
    stream_http: reqwest::Client,
    base: Url,
    key: Option<ApiKey>,
    max_response_bytes: usize,
}

/// Typed client of the HL-DL-API HTTP API. Cheap to clone; clones share
/// the connection pool.
#[derive(Clone, Debug)]
pub struct Client {
    inner: Arc<Inner>,
}

impl Client {
    /// Starts a [`ClientBuilder`] for `base_url`, e.g. `http://127.0.0.1:8080`.
    #[must_use]
    pub fn builder(base_url: impl Into<String>) -> ClientBuilder {
        ClientBuilder::new(base_url)
    }

    /// A client with the default settings and an API key.
    ///
    /// # Errors
    /// As [`ClientBuilder::build`].
    pub fn new(base_url: impl Into<String>, api_key: impl Into<String>) -> Result<Self> {
        Self::builder(base_url).api_key(api_key).build()
    }

    /// The base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        self.inner.base.as_str()
    }

    /// True when the client has an API key.
    #[must_use]
    pub fn has_api_key(&self) -> bool {
        self.inner.key.is_some()
    }

    /// URL of `segments` below the base URL, each percent-encoded.
    pub(crate) fn url(&self, segments: &[&str], query: &Query) -> Result<Url> {
        let mut url = self.inner.base.clone();
        url.path_segments_mut()
            .map_err(|()| Error::invalid("the base URL cannot be a base"))?
            .extend(segments);
        if !query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(query.iter().map(|(k, v)| (*k, v.as_str())));
        }
        Ok(url)
    }

    fn headers(&self) -> Result<HeaderMap> {
        let mut h = HeaderMap::new();
        if let Some(k) = &self.inner.key {
            h.insert(KEY_HEADER, k.header_value()?);
        }
        Ok(h)
    }

    async fn send(&self, url: Url, stream: bool) -> Result<reqwest::Response> {
        let mut headers = self.headers()?;
        if stream {
            headers.insert(ACCEPT, HeaderValue::from_static("text/event-stream"));
            // Compression would hold events back in a buffer.
            headers.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        }
        let http = if stream {
            &self.inner.stream_http
        } else {
            &self.inner.http
        };
        let resp = http.get(url).headers(headers).send().await?;
        if resp.status().is_success() {
            return Ok(resp);
        }
        Err(error_from_response(resp).await)
    }

    /// GET, decoded as JSON.
    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        segments: &[&str],
        query: &Query,
    ) -> Result<T> {
        let url = self.url(segments, query)?;
        let endpoint = url.path().to_owned();
        let resp = self.send(url, false).await?;
        let body = read_body(resp, self.inner.max_response_bytes, &endpoint).await?;
        serde_json::from_slice(&body).map_err(|source| Error::Decode { endpoint, source })
    }

    /// GET, returned as text.
    pub(crate) async fn get_text(&self, segments: &[&str]) -> Result<String> {
        let url = self.url(segments, &Query::new())?;
        let endpoint = url.path().to_owned();
        let resp = self.send(url, false).await?;
        let body = read_body(resp, self.inner.max_response_bytes, &endpoint).await?;
        String::from_utf8(body).map_err(|e| Error::Decode {
            endpoint,
            source: <serde_json::Error as serde::de::Error>::custom(e),
        })
    }

    /// Opens the event stream and returns the response, checked for status.
    pub(crate) async fn open_sse(&self, query: &Query) -> Result<reqwest::Response> {
        let url = self.url(&["api", "stream"], query)?;
        self.send(url, true).await
    }
}

/// The body, read chunk by chunk; [`Error::TooLarge`] as soon as it passes
/// `limit` (or when `Content-Length` already says it will).
async fn read_body(mut resp: reqwest::Response, limit: usize, endpoint: &str) -> Result<Vec<u8>> {
    let too_large = || Error::TooLarge {
        endpoint: endpoint.to_owned(),
        limit,
    };
    let declared = resp.content_length();
    if declared.is_some_and(|n| n > limit as u64) {
        return Err(too_large());
    }
    let capacity = declared.map_or(0, |n| usize::try_from(n).unwrap_or(0).min(limit));
    let mut body = Vec::with_capacity(capacity);
    while let Some(chunk) = resp.chunk().await? {
        if chunk.len() > limit - body.len() {
            return Err(too_large());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

async fn error_from_response(resp: reqwest::Response) -> Error {
    let status: StatusCode = resp.status();
    let retry_after = resp
        .headers()
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut body = Vec::new();
    let mut stream = resp.bytes_stream();
    {
        use futures_util::StreamExt as _;
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else { break };
            body.extend_from_slice(&chunk);
            if body.len() >= MAX_ERROR_BODY {
                body.truncate(MAX_ERROR_BODY);
                break;
            }
        }
    }
    api_error(status.as_u16(), retry_after.as_deref(), &body)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn key_is_validated_and_redacted() {
        let k = ApiKey::new("  hldl_secret_value\n").unwrap();
        let shown = format!("{k:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("17 bytes"), "{shown}");
        assert!(ApiKey::new("").is_err());
        assert!(ApiKey::new("   ").is_err());
        assert!(ApiKey::new("a b").is_err());
        assert!(ApiKey::new("caf\u{e9}").is_err());
        assert!(ApiKey::new("x".repeat(257)).is_err());
        assert!(ApiKey::new("x".repeat(256)).is_ok());
        assert!("hldl_abc".parse::<ApiKey>().is_ok());
    }

    #[test]
    fn client_debug_hides_the_key() {
        let c = Client::new("http://127.0.0.1:8080", "hldl_super_secret").unwrap();
        let shown = format!("{c:?}");
        assert!(!shown.contains("super_secret"), "{shown}");
        assert!(c.has_api_key());
        let builder = Client::builder("http://x").api_key("hldl_super_secret");
        assert!(!format!("{builder:?}").contains("super_secret"));
    }

    #[test]
    fn base_url_rules() {
        for bad in [
            "ftp://example.com",
            "example.com",
            "http://",
            "http://user:pw@example.com",
            "http://example.com/?a=1",
            "http://example.com/#frag",
            "file:///etc/passwd",
            "",
        ] {
            assert!(Client::builder(bad).build().is_err(), "{bad}");
        }
        for ok in [
            "http://127.0.0.1:8080",
            "https://hldl.example/",
            "https://hldl.example/prefix/",
            " http://localhost:8080 ",
        ] {
            assert!(Client::builder(ok).build().is_ok(), "{ok}");
        }
    }

    #[test]
    fn urls_join_segments_and_encode() {
        let c = Client::builder("https://h.example/prefix/")
            .build()
            .unwrap();
        let u = c
            .url(
                &["api", "price", "xyz:TSLA"],
                &vec![("a", "b c".to_owned())],
            )
            .unwrap();
        assert_eq!(u.path(), "/prefix/api/price/xyz:TSLA");
        assert_eq!(u.query(), Some("a=b+c"));
        let c = Client::builder("http://127.0.0.1:8080").build().unwrap();
        let u = c.url(&["api", "a/b", "..", "x?y"], &Query::new()).unwrap();
        assert!(!u.path().contains("a/b"), "{u}");
        assert!(u.query().is_none(), "{u}");
        assert_eq!(c.base_url(), "http://127.0.0.1:8080/");
    }

    #[test]
    fn key_never_reaches_the_url() {
        let c = Client::new("http://127.0.0.1:8080", "hldl_key_value").unwrap();
        let u = c.url(&["api", "trades.json"], &Query::new()).unwrap();
        assert!(!u.as_str().contains("hldl_key_value"));
        let h = c.headers().unwrap();
        assert!(h.get(KEY_HEADER).unwrap().is_sensitive());
    }

    #[test]
    fn plain_http_with_a_key_needs_loopback_or_an_opt_in() {
        for local in [
            "http://127.0.0.1:8080",
            "http://127.8.9.10",
            "http://localhost:8080",
            "http://LOCALHOST.",
            "http://api.localhost",
            "http://[::1]:8080",
            "http://[::ffff:127.0.0.1]",
            "https://hldl.example",
            "https://10.0.0.5",
        ] {
            assert!(Client::new(local, "hldl_k").is_ok(), "{local}");
        }
        for remote in [
            "http://hldl.example",
            "http://10.0.0.5:8080",
            "http://[2001:db8::1]",
            "http://localhost.example.com",
            "http://127.0.0.1.nip.io",
        ] {
            match Client::new(remote, "hldl_k") {
                Err(Error::InvalidInput(m)) => assert!(m.contains("clear text"), "{m}"),
                other => panic!("{remote}: expected InvalidInput, got {other:?}"),
            }
            assert!(
                Client::builder(remote)
                    .api_key("hldl_k")
                    .allow_insecure_http(true)
                    .build()
                    .is_ok(),
                "{remote}"
            );
            // No key, nothing secret to send.
            assert!(Client::builder(remote).build().is_ok(), "{remote}");
        }
    }

    #[test]
    fn response_limit_has_a_floor_and_a_default() {
        let b = Client::builder("http://127.0.0.1:1");
        assert_eq!(b.max_response_bytes, DEFAULT_MAX_RESPONSE_BYTES);
        assert_eq!(b.clone().max_response_bytes(0).max_response_bytes, 1024);
        let c = b.max_response_bytes(4096).build().unwrap();
        assert_eq!(c.inner.max_response_bytes, 4096);
    }

    #[test]
    fn invalid_key_fails_the_build() {
        assert!(Client::new("http://127.0.0.1:8080", "").is_err());
        assert!(
            Client::builder("http://127.0.0.1:8080")
                .api_key("a b")
                .build()
                .is_err()
        );
    }
}
