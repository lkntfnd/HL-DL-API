//! The static web terminal, served at `/` when `HLDL_TERMINAL_DIR` is set.

use std::path::Path;

use axum::{
    body::Body,
    extract::Request,
    http::{HeaderName, HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use percent_encoding::percent_decode_str;
use tower::ServiceExt;
use tower_http::services::ServeDir;

use crate::error::ApiError;

const INDEX_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
    style-src-attr 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; \
    object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=(), payment=(), usb=()";

/// First path segments that belong to the API, never to the terminal.
const RESERVED: [&str; 3] = ["api", "health", "metrics"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    /// `index.html`, for `/` and every client-side route.
    Index,
    /// A content-hashed file under `/assets/`.
    Asset,
    /// Any other file with an extension (fonts, favicon).
    File,
}

impl Target {
    /// `None` for reserved, hidden or traversing paths.
    fn of(raw: &str) -> Option<Self> {
        let path = percent_decode_str(raw).decode_utf8().ok()?;
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segments
            .iter()
            .any(|s| s.starts_with('.') || s.contains('\\'))
        {
            return None;
        }
        let (Some(first), Some(last)) = (segments.first(), segments.last()) else {
            return Some(Self::Index);
        };
        if RESERVED.contains(first) {
            None
        } else if *first == "assets" && segments.len() > 1 {
            Some(Self::Asset)
        } else if segments == ["index.html"] || !last.contains('.') {
            Some(Self::Index)
        } else {
            Some(Self::File)
        }
    }

    fn cache_control(self) -> &'static str {
        match self {
            Self::Index => "no-cache",
            Self::Asset => "public, max-age=31536000, immutable",
            Self::File => "public, max-age=3600",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Terminal {
    files: ServeDir,
}

impl Terminal {
    #[must_use]
    pub fn new(dir: &Path) -> Self {
        Self {
            files: ServeDir::new(dir)
                .append_index_html_on_directories(false)
                .precompressed_br()
                .precompressed_gzip(),
        }
    }

    pub async fn serve(self, mut req: Request) -> Response {
        let Some(target) = Target::of(req.uri().path()) else {
            return not_found();
        };
        if target == Target::Index {
            *req.uri_mut() = Uri::from_static("/index.html");
        }
        let Ok(mut res) = self.files.oneshot(req).await;
        let status = res.status();
        if status == StatusCode::NOT_FOUND {
            return not_found();
        }
        if status.is_success() || status == StatusCode::NOT_MODIFIED {
            let h = res.headers_mut();
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(target.cache_control()),
            );
            h.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
            if target == Target::Index {
                h.insert(
                    header::CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static(INDEX_CSP),
                );
                h.insert(
                    HeaderName::from_static("permissions-policy"),
                    HeaderValue::from_static(PERMISSIONS_POLICY),
                );
            }
        }
        res.map(Body::new)
    }
}

fn not_found() -> Response {
    ApiError::not_found("not_found", "no such endpoint").into_response()
}

#[cfg(test)]
mod tests {
    use super::Target::{self, Asset, File, Index};

    #[test]
    fn classifies_paths() {
        for (path, want) in [
            ("/", Some(Index)),
            ("/index.html", Some(Index)),
            ("/workspace/foo", Some(Index)),
            ("/assets", Some(Index)),
            ("/assets/x-abc123.js", Some(Asset)),
            ("/assets/missing", Some(Asset)),
            ("/fonts/a.woff2", Some(File)),
            ("/nope.css", Some(File)),
            ("/api", None),
            ("/api/unknown", None),
            ("/health/", None),
            ("/metrics", None),
            ("/.env", None),
            ("/assets/.git/config", None),
            ("/%2e%2e/secret", None),
            ("/assets%2F.env", None),
            ("/a/../index.html", None),
            ("/a%5c..%5csecret", None),
            ("/%ff", None),
        ] {
            assert_eq!(Target::of(path), want, "{path}");
        }
    }
}
