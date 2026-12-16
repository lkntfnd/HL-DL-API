//! The TCP serve loop: client address, connection cap, header timeout,
//! graceful shutdown.
//!
//! Ignored by default: it binds a local TCP port, which some sandboxes
//! forbid. Run with `cargo test -p hldl-server --test serve -- --ignored`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::{Duration, Instant};

use common::*;
use hldl_server::server::{HEADER_READ_TIMEOUT, serve};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
};

async fn start(
    max_connections: usize,
) -> (
    std::net::SocketAddr,
    oneshot::Sender<()>,
    tokio::task::JoinHandle<()>,
) {
    let t = app();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        let _keep = t.shutdown;
        serve(listener, t.router, max_connections, async {
            let _ = rx.await;
        })
        .await;
    });
    (addr, tx, handle)
}

async fn read_all(s: &mut TcpStream, within: Duration) -> Option<String> {
    let mut buf = Vec::new();
    match tokio::time::timeout(within, s.read_to_end(&mut buf)).await {
        Ok(_) => Some(String::from_utf8_lossy(&buf).into_owned()),
        Err(_) => None,
    }
}

#[tokio::test]
#[ignore = "binds 127.0.0.1:0; blocked in sandboxed runs"]
async fn serves_with_client_address_and_caps_connections() {
    let (addr, stop, handle) = start(1).await;

    // A held connection takes the only slot.
    let mut held = TcpStream::connect(addr).await.unwrap();
    held.write_all(b"GET /health HTTP/1.1\r\nhost: x\r\n\r\n")
        .await
        .unwrap();
    let mut buf = [0u8; 512];
    let n = held.read(&mut buf).await.unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).starts_with("HTTP/1.1 200"));

    // A second connection is closed without a response.
    let mut extra = TcpStream::connect(addr).await.unwrap();
    let _ = extra
        .write_all(b"GET /health HTTP/1.1\r\nhost: x\r\n\r\n")
        .await;
    let got = read_all(&mut extra, Duration::from_secs(2)).await;
    assert_eq!(got.as_deref(), Some(""), "excess connection must be closed");

    drop(held);
    tokio::time::sleep(Duration::from_millis(100)).await;
    let mut again = TcpStream::connect(addr).await.unwrap();
    again
        .write_all(b"GET /health HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n")
        .await
        .unwrap();
    let body = read_all(&mut again, Duration::from_secs(5)).await.unwrap();
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");

    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(12), handle)
        .await
        .expect("drains within the grace period")
        .unwrap();
}

#[tokio::test]
#[ignore = "binds 127.0.0.1:0; blocked in sandboxed runs"]
async fn slow_headers_are_cut_off() {
    let (addr, stop, _handle) = start(16).await;
    let mut slow = TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /health HTTP/1.1\r\nhost")
        .await
        .unwrap();
    let started = Instant::now();
    let got = read_all(&mut slow, HEADER_READ_TIMEOUT + Duration::from_secs(5)).await;
    assert!(got.is_some(), "connection was not closed");
    let waited = started.elapsed();
    assert!(
        waited >= HEADER_READ_TIMEOUT - Duration::from_secs(1),
        "{waited:?}"
    );
    let _ = stop.send(());
}
