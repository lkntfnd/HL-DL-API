//! Error type of the client.

use std::time::Duration;

use serde::Deserialize;

/// Result alias used by every client method.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Longest error text kept from a response body that is not the server's
/// error JSON.
const MAX_FALLBACK_MESSAGE: usize = 200;

/// Everything that can go wrong when calling the API.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The server answered with a non-success status.
    #[error("{message} (HTTP {status}, code {code})")]
    Api {
        /// HTTP status code.
        status: u16,
        /// Machine-readable code such as `unknown_coin` or `rate_limited`.
        code: String,
        /// Human-readable message from the server.
        message: String,
        /// Value of the `Retry-After` header, when present.
        retry_after: Option<Duration>,
    },
    /// The request could not be sent or the response could not be read.
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    /// The response body did not match the expected shape.
    #[error("cannot decode response of {endpoint}: {source}")]
    Decode {
        /// Path of the endpoint (no query string).
        endpoint: String,
        /// The JSON error.
        #[source]
        source: serde_json::Error,
    },
    /// A parameter was rejected before any request was sent.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// The live stream broke the SSE protocol or was cut.
    #[error("stream error: {0}")]
    Stream(String),
    /// The response body is larger than the client's limit
    /// ([`ClientBuilder::max_response_bytes`](crate::ClientBuilder::max_response_bytes)).
    #[error("response of {endpoint} is larger than {limit} bytes")]
    TooLarge {
        /// Path of the endpoint (no query string).
        endpoint: String,
        /// The limit in bytes.
        limit: usize,
    },
}

impl Error {
    pub(crate) fn invalid(msg: impl Into<String>) -> Self {
        Self::InvalidInput(msg.into())
    }

    /// The API error code, when this is an [`Error::Api`].
    #[must_use]
    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Api { code, .. } => Some(code),
            _ => None,
        }
    }

    /// The HTTP status, when this is an [`Error::Api`].
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Api { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// The server's `Retry-After`, when it sent one.
    #[must_use]
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Api { retry_after, .. } => *retry_after,
            _ => None,
        }
    }

    /// True for an item of a stream that does not end the stream (one event
    /// could not be decoded).
    #[must_use]
    pub fn is_decode(&self) -> bool {
        matches!(self, Self::Decode { .. })
    }

    /// True when repeating the same request later may succeed: rate limits,
    /// overload, upstream trouble and network failures.
    #[must_use]
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Api { status, .. } => matches!(status, 408 | 425 | 429 | 500 | 502 | 503 | 504),
            Self::Http(e) => !e.is_builder(),
            Self::Stream(_) => true,
            Self::Decode { .. } | Self::InvalidInput(_) | Self::TooLarge { .. } => false,
        }
    }
}

/// The server's error body: `{"error": "...", "code": "..."}`.
#[derive(Debug, Deserialize)]
struct ErrorBody {
    error: String,
    code: String,
}

/// Builds the error for a non-success response. The body is the server's
/// error JSON; anything else (a proxy's HTML page, an empty body) becomes a
/// generic code derived from the status.
pub(crate) fn api_error(status: u16, retry_after: Option<&str>, body: &[u8]) -> Error {
    let retry_after = retry_after
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    match serde_json::from_slice::<ErrorBody>(body) {
        Ok(b) => Error::Api {
            status,
            code: b.code,
            message: b.error,
            retry_after,
        },
        Err(_) => {
            let text = String::from_utf8_lossy(body);
            let text: String = text
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_FALLBACK_MESSAGE)
                .collect();
            Error::Api {
                status,
                code: format!("http_{status}"),
                message: if text.is_empty() {
                    format!("unexpected HTTP status {status}")
                } else {
                    text
                },
                retry_after,
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn parses_server_error_body() {
        let e = api_error(
            404,
            None,
            br#"{"error":"unknown coin","code":"unknown_coin"}"#,
        );
        assert_eq!(e.code(), Some("unknown_coin"));
        assert_eq!(e.status(), Some(404));
        assert_eq!(e.retry_after(), None);
        assert!(e.to_string().contains("unknown coin"));
        assert!(!e.is_retryable());
    }

    #[test]
    fn parses_retry_after_seconds() {
        let e = api_error(
            429,
            Some(" 7 "),
            br#"{"error":"slow down","code":"rate_limited"}"#,
        );
        assert_eq!(e.retry_after(), Some(Duration::from_secs(7)));
        assert!(e.is_retryable());
    }

    #[test]
    fn ignores_http_date_retry_after() {
        let e = api_error(
            503,
            Some("Wed, 21 Oct 2026 07:28:00 GMT"),
            br#"{"error":"busy","code":"overloaded"}"#,
        );
        assert_eq!(e.retry_after(), None);
    }

    #[test]
    fn falls_back_for_foreign_bodies() {
        let e = api_error(502, None, b"<html>\nBad Gateway\n</html>");
        assert_eq!(e.code(), Some("http_502"));
        assert!(e.to_string().contains("Bad Gateway"));
        let e = api_error(500, None, b"");
        assert_eq!(e.code(), Some("http_500"));
        assert!(e.to_string().contains("unexpected HTTP status 500"));
    }

    #[test]
    fn fallback_message_is_bounded() {
        let body = vec![b'x'; 10_000];
        let Error::Api { message, .. } = api_error(500, None, &body) else {
            panic!("not an api error");
        };
        assert_eq!(message.len(), MAX_FALLBACK_MESSAGE);
    }

    #[test]
    fn classification() {
        assert!(Error::Stream("cut".into()).is_retryable());
        assert!(!Error::invalid("x").is_retryable());
        assert_eq!(Error::invalid("x").code(), None);
        let decode = Error::Decode {
            endpoint: "/x".into(),
            source: serde_json::from_str::<u8>("x").unwrap_err(),
        };
        assert!(decode.is_decode());
        assert!(!decode.is_retryable());
    }
}
