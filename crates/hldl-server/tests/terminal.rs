//! The optional static web terminal at `/` (`HLDL_TERMINAL_DIR`).
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::{fs, num::NonZeroU32, path::Path, process::Command};

use axum::{
    body::Body,
    http::{StatusCode, header},
};
use common::*;
use hldl_server::config::RateConfig;
use tempfile::TempDir;

const INDEX: &str = "<!doctype html><title>terminal</title>";
const JS: &str = "console.log(1)";
const BR: &[u8] = b"\x0b\x07\x80console.log(1)\x03";
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
    style-src-attr 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; \
    object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// A build directory inside a parent that also holds a file the server must never serve.
fn fixture() -> (TempDir, std::path::PathBuf) {
    let parent = tempfile::tempdir().unwrap();
    fs::write(parent.path().join("secret.txt"), "outside").unwrap();
    let dir = parent.path().join("dist");
    for sub in ["assets", "fonts"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let files: [(&str, &[u8]); 10] = [
        ("index.html", INDEX.as_bytes()),
        ("assets/x-abc123.js", JS.as_bytes()),
        ("assets/x-abc123.js.br", BR),
        ("assets/app-abc123.css", b"body{}"),
        ("fonts/mono.woff2", b"wOF2"),
        (
            "favicon.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        ),
        ("favicon.ico", b"\0\0\x01\0"),
        ("manifest.json", b"{}"),
        ("robots.txt", b"User-agent: *"),
        (".env", b"HLDL_SECRET=1"),
    ];
    for (name, body) in files {
        fs::write(dir.join(name), body).unwrap();
    }
    let dir = fs::canonicalize(dir).unwrap();
    (parent, dir)
}

fn terminal_app(dir: &Path) -> TestApp {
    app_with(
        hldl_server::ServerConfig {
            terminal_dir: Some(dir.to_path_buf()),
            ..test_config()
        },
        false,
    )
}

fn header(r: &Resp, name: impl header::AsHeaderName) -> &str {
    r.headers.get(name).map_or("", |v| v.to_str().unwrap_or(""))
}

#[tokio::test]
async fn unset_keeps_root_a_json_404() {
    let t = app_with(test_config(), false);
    for path in ["/", "/index.html", "/workspace/foo", "/assets/x.js"] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(r.code(), "not_found", "{path}");
        assert_eq!(header(&r, header::CACHE_CONTROL), "no-store");
        assert_eq!(
            header(&r, header::CONTENT_SECURITY_POLICY),
            "default-src 'none'; frame-ancestors 'none'"
        );
    }
}

#[tokio::test]
async fn index_and_spa_routes_get_index_with_policy() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for path in ["/", "/index.html", "/workspace/foo", "/workspace/foo?tab=1"] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::OK, "{path}");
        assert_eq!(r.body, INDEX.as_bytes(), "{path}");
        assert_eq!(header(&r, header::CONTENT_TYPE), "text/html", "{path}");
        assert_eq!(header(&r, header::CACHE_CONTROL), "no-cache");
        assert_eq!(header(&r, header::CONTENT_SECURITY_POLICY), CSP);
        assert_eq!(header(&r, header::X_FRAME_OPTIONS), "DENY");
        assert_eq!(header(&r, header::REFERRER_POLICY), "no-referrer");
        assert_eq!(header(&r, header::X_CONTENT_TYPE_OPTIONS), "nosniff");
        assert_eq!(
            header(&r, "permissions-policy"),
            "camera=(), microphone=(), geolocation=(), payment=(), usb=()"
        );
    }
    let head = send(&t.router, request("HEAD", "/").body(Body::empty()).unwrap()).await;
    assert_eq!(head.status, StatusCode::OK);
    assert!(head.body.is_empty());
    assert_eq!(header(&head, header::CACHE_CONTROL), "no-cache");
}

#[tokio::test]
async fn files_have_types_and_cache_lifetimes() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for (path, content_type, cache) in [
        (
            "/assets/x-abc123.js",
            "text/javascript",
            "public, max-age=31536000, immutable",
        ),
        (
            "/assets/app-abc123.css",
            "text/css",
            "public, max-age=31536000, immutable",
        ),
        ("/fonts/mono.woff2", "font/woff2", "public, max-age=3600"),
        ("/favicon.svg", "image/svg+xml", "public, max-age=3600"),
        ("/favicon.ico", "image/x-icon", "public, max-age=3600"),
        ("/manifest.json", "application/json", "public, max-age=3600"),
        ("/robots.txt", "text/plain", "public, max-age=3600"),
    ] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::OK, "{path}");
        assert_eq!(header(&r, header::CONTENT_TYPE), content_type, "{path}");
        assert_eq!(header(&r, header::CACHE_CONTROL), cache, "{path}");
        assert_eq!(header(&r, header::X_CONTENT_TYPE_OPTIONS), "nosniff");
        assert_eq!(
            header(&r, header::CONTENT_SECURITY_POLICY),
            "default-src 'none'; frame-ancestors 'none'",
            "only index.html relaxes the API policy: {path}"
        );
    }
    assert_eq!(get_anon(&t.router, "/assets/x-abc123.js").await.body, JS);
}

#[tokio::test]
async fn missing_files_are_404_not_index() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for path in ["/assets/missing.js", "/nope.css", "/assets/missing"] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(r.code(), "not_found", "{path}");
        assert_eq!(header(&r, header::CACHE_CONTROL), "no-store", "{path}");
    }
}

#[tokio::test]
async fn api_routes_keep_their_behaviour() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for path in ["/api/unknown", "/api", "/api/", "/metrics", "/health/"] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(r.code(), "not_found", "{path}");
    }
    let r = get_anon(&t.router, "/health").await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(r.json()["feeds"].is_array());
    assert_eq!(header(&r, header::CACHE_CONTROL), "no-store");
    let r = get_anon(&t.router, "/api/openapi.json").await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["openapi"], "3.1.0");
    assert_eq!(header(&r, header::CACHE_CONTROL), "public, max-age=3600");
    let r = get_anon(&t.router, "/api/trades.json").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        get(&t.router, "/api/trades.json").await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn dotfiles_and_traversal_are_rejected() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for path in [
        "/.env",
        "/%2eenv",
        "/assets/../.env",
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/assets/%2e%2e/%2e%2e/secret.txt",
        "/assets%2f..%2f..%2fsecret.txt",
    ] {
        let r = get_anon(&t.router, path).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{path}");
        assert_eq!(r.code(), "not_found", "{path}");
        let body = String::from_utf8_lossy(&r.body);
        assert!(
            !body.contains("outside") && !body.contains("HLDL_SECRET"),
            "{path}"
        );
    }
}

#[tokio::test]
async fn only_get_and_head_reach_files() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    for method in ["POST", "PUT", "DELETE", "OPTIONS"] {
        let r = send(&t.router, request(method, "/").body(Body::empty()).unwrap()).await;
        assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        assert_eq!(header(&r, header::ALLOW), "GET, HEAD");
    }
}

#[tokio::test]
async fn precompressed_br_is_served_when_accepted() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    let req = request("GET", "/assets/x-abc123.js")
        .header(header::ACCEPT_ENCODING, "br, gzip")
        .body(Body::empty())
        .unwrap();
    let r = send(&t.router, req).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(header(&r, header::CONTENT_ENCODING), "br");
    assert_eq!(header(&r, header::CONTENT_TYPE), "text/javascript");
    assert_eq!(header(&r, header::VARY), "accept-encoding");
    assert_eq!(r.body, BR);

    let plain = get_anon(&t.router, "/assets/x-abc123.js").await;
    assert_eq!(header(&plain, header::CONTENT_ENCODING), "");
    assert_eq!(plain.body, JS);
}

#[tokio::test]
async fn page_loads_fit_the_default_public_limit() {
    let (_tmp, dir) = fixture();
    let t = terminal_app(&dir);
    let page = [
        "/",
        "/assets/x-abc123.js",
        "/assets/app-abc123.css",
        "/fonts/mono.woff2",
        "/favicon.svg",
        "/favicon.ico",
        "/manifest.json",
        "/robots.txt",
        "/workspace/foo",
        "/health",
    ];
    for load in 0..5 {
        for path in page {
            let r = get_anon(&t.router, path).await;
            assert_eq!(r.status, StatusCode::OK, "load {load} {path}");
        }
    }
}

#[tokio::test]
async fn static_files_share_the_public_limiter() {
    let (_tmp, dir) = fixture();
    let one = NonZeroU32::new(1).unwrap();
    let t = app_with(
        hldl_server::ServerConfig {
            terminal_dir: Some(dir.clone()),
            public_rate: RateConfig {
                per_min: one,
                burst: NonZeroU32::new(2).unwrap(),
            },
            ..test_config()
        },
        false,
    );
    assert_eq!(get_anon(&t.router, "/").await.status, StatusCode::OK);
    assert_eq!(get_anon(&t.router, "/health").await.status, StatusCode::OK);
    let r = get_anon(&t.router, "/assets/x-abc123.js").await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(r.code(), "rate_limited");
}

fn serve_exit(terminal_dir: &Path) -> (Option<i32>, String) {
    let cwd = tempfile::tempdir().unwrap();
    let mut c = Command::new(env!("CARGO_BIN_EXE_hldl-server"));
    for (k, _) in std::env::vars() {
        if k.starts_with("HLDL_") {
            c.env_remove(k);
        }
    }
    let out = c
        .current_dir(cwd.path())
        .args(["serve", "--allow-no-auth", "--bind", "127.0.0.1:0"])
        .env("HLDL_TERMINAL_DIR", terminal_dir)
        .output()
        .unwrap();
    let mut log = String::from_utf8_lossy(&out.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.code(), log)
}

#[test]
fn startup_rejects_a_bad_terminal_dir() {
    let (_tmp, dir) = fixture();
    let (code, log) = serve_exit(&dir.join("missing"));
    assert_eq!(code, Some(2), "{log}");
    assert!(
        log.contains("HLDL_TERMINAL_DIR could not be opened"),
        "{log}"
    );

    let empty = tempfile::tempdir().unwrap();
    let (code, log) = serve_exit(empty.path());
    assert_eq!(code, Some(2), "{log}");
    assert!(log.contains("HLDL_TERMINAL_DIR has no index.html"), "{log}");

    let (code, log) = serve_exit(&dir.join("index.html"));
    assert_eq!(code, Some(2), "{log}");
    assert!(
        log.contains("HLDL_TERMINAL_DIR is not a directory"),
        "{log}"
    );
    assert!(
        !log.contains("terminal</title>"),
        "never echoes file contents"
    );
}
