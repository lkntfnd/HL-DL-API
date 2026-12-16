//! API error type and JSON helpers.
//!
//! Every error body is `{"error":"<human message>","code":"<snake_case>"}`.
//! Upstream bodies, URLs and internal error text never reach the client.

use std::{borrow::Cow, time::Duration};

use axum::{
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use bytes::Bytes;
use hldl_sources::SourceError;
use serde::Serialize;

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: Cow<'static, str>,
    /// Seconds for the `Retry-After` header.
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(
        status: StatusCode,
        code: &'static str,
        message: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            retry_after: None,
        }
    }

    pub fn bad_request(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, code, message)
    }

    pub fn not_found(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::NOT_FOUND, code, message)
    }

    pub fn unauthorized(code: &'static str, message: impl Into<Cow<'static, str>>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, code, message)
    }

    pub fn too_many(
        code: &'static str,
        message: impl Into<Cow<'static, str>>,
        wait: Duration,
    ) -> Self {
        Self::new(StatusCode::TOO_MANY_REQUESTS, code, message).with_retry_after(wait)
    }

    #[must_use]
    pub fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "internal server error",
        )
    }

    /// Sets `Retry-After`, rounded up to whole seconds (at least 1).
    #[must_use]
    pub fn with_retry_after(mut self, wait: Duration) -> Self {
        self.retry_after = Some(retry_after_secs(wait));
        self
    }
}

/// Whole seconds for a `Retry-After` header, rounded up, at least 1.
#[must_use]
pub fn retry_after_secs(wait: Duration) -> u64 {
    let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
    secs.max(1)
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
    code: &'a str,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = serde_json::to_vec(&ErrorBody {
            error: &self.message,
            code: self.code,
        })
        .unwrap_or_else(|_| {
            br#"{"error":"internal server error","code":"internal_error"}"#.to_vec()
        });
        let mut resp = (
            self.status,
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            )],
            body,
        )
            .into_response();
        if let Some(secs) = self.retry_after {
            resp.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from(secs));
        }
        resp
    }
}

impl From<SourceError> for ApiError {
    fn from(e: SourceError) -> Self {
        // SourceError's Display is sanitized (no URLs, no bodies); keep it server-side.
        tracing::warn!(error = %e, "upstream request failed");
        match e {
            SourceError::BudgetExhausted => Self::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "upstream_busy",
                "upstream request budget is exhausted; retry shortly",
            )
            .with_retry_after(Duration::from_secs(5)),
            SourceError::Timeout => Self::new(
                StatusCode::GATEWAY_TIMEOUT,
                "upstream_timeout",
                "upstream did not respond in time",
            ),
            SourceError::Status(_) | SourceError::Decode | SourceError::Transport => Self::new(
                StatusCode::BAD_GATEWAY,
                "upstream_error",
                "upstream request failed",
            ),
        }
    }
}

/// Serializes `v` to JSON bytes.
pub fn to_json<T: Serialize + ?Sized>(v: &T) -> ApiResult<Bytes> {
    serde_json::to_vec(v).map(Bytes::from).map_err(|e| {
        tracing::error!(error = %e, "response serialization failed");
        ApiError::internal()
    })
}

/// A `200 OK` response with an `application/json` body.
#[must_use]
pub fn json_response(body: Bytes) -> Response {
    (
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_rounds_up() {
        assert_eq!(retry_after_secs(Duration::ZERO), 1);
        assert_eq!(retry_after_secs(Duration::from_millis(10)), 1);
        assert_eq!(retry_after_secs(Duration::from_millis(1_001)), 2);
        assert_eq!(retry_after_secs(Duration::from_secs(6)), 6);
    }

    #[test]
    fn source_errors_map_without_leaking() {
        let busy = ApiError::from(SourceError::BudgetExhausted);
        assert_eq!(busy.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(busy.code, "upstream_busy");
        assert!(busy.retry_after.is_some());
        assert_eq!(
            ApiError::from(SourceError::Timeout).status,
            StatusCode::GATEWAY_TIMEOUT
        );
        for e in [
            SourceError::Status(500),
            SourceError::Decode,
            SourceError::Transport,
        ] {
            let a = ApiError::from(e);
            assert_eq!(a.status, StatusCode::BAD_GATEWAY);
            assert_eq!(a.code, "upstream_error");
            assert!(!a.message.contains("500"));
        }
    }
}
