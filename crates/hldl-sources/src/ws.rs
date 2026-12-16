//! Shared WebSocket feed runner: connect with size caps, send
//! subscriptions, keep the connection alive with application pings, detect
//! idle connections, reconnect with backoff, report feed health, and stop on
//! shutdown.

use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use hldl_core::Store;
use tokio::{net::TcpStream, sync::watch};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

use crate::{
    backoff::Backoff,
    shutdown::{shutdown_signal, sleep_or_shutdown},
};

pub(crate) type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

const MAX_MESSAGE: usize = 16 << 20;
const MAX_FRAME: usize = 4 << 20;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_secs(1);

pub(crate) fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MAX_MESSAGE))
        .max_frame_size(Some(MAX_FRAME))
}

pub(crate) async fn connect(url: &str) -> Result<WsStream, &'static str> {
    let fut = tokio_tungstenite::connect_async_tls_with_config(url, Some(ws_config()), true, None);
    match tokio::time::timeout(CONNECT_TIMEOUT, fut).await {
        Err(_) => Err("connect timed out"),
        Ok(Err(e)) => {
            tracing::debug!(error = %short_ws_error(&e), "websocket connect failed");
            Err(short_ws_error(&e))
        }
        Ok(Ok((ws, _))) => Ok(ws),
    }
}

fn short_ws_error(e: &tokio_tungstenite::tungstenite::Error) -> &'static str {
    use tokio_tungstenite::tungstenite::Error as E;
    match e {
        E::Io(_) => "connection failed",
        E::Tls(_) => "tls handshake failed",
        E::Http(_) => "upgrade rejected",
        E::Capacity(_) => "message too large",
        E::Protocol(_) => "protocol error",
        E::Url(_) => "invalid url",
        E::ConnectionClosed | E::AlreadyClosed => "connection closed",
        _ => "websocket error",
    }
}

/// Outcome of handling one text message.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Handled {
    /// The message carried data (counts as a feed message).
    pub(crate) data: bool,
    /// Records skipped as malformed.
    pub(crate) bad: u64,
    /// Upstream reported an error.
    pub(crate) upstream_error: bool,
}

/// One venue's protocol.
pub(crate) trait WsHandler: Send {
    fn feed(&self) -> &'static str;
    fn url(&self) -> &str;
    /// Prepare before connecting (fetch symbol lists, wait for a universe).
    /// Errors are short static strings.
    fn prepare(&mut self) -> impl Future<Output = Result<(), &'static str>> + Send;
    /// Messages to send right after connecting. Called once per connection.
    fn subscriptions(&mut self) -> Vec<String>;
    /// Called every second while connected; returns extra messages to send
    /// (new subscriptions).
    fn on_tick(&mut self) -> impl Future<Output = Vec<String>> + Send;
    /// Application ping message and interval, if the venue needs one.
    fn ping(&self) -> Option<(Message, Duration)>;
    /// Reconnect when nothing arrived for this long.
    fn idle_timeout(&self) -> Duration;
    fn on_text(&mut self, text: &str) -> Handled;
}

/// Run `h` until shutdown.
pub(crate) async fn run<H: WsHandler>(
    store: Arc<Store>,
    mut h: H,
    mut shutdown: watch::Receiver<bool>,
) {
    let feed = h.feed();
    let mut backoff = Backoff::new();
    let mut bad_total: u64 = 0;
    loop {
        if *shutdown.borrow() {
            return;
        }
        let prepared = tokio::select! {
            r = h.prepare() => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        if let Err(e) = prepared {
            store.feeds.error(feed, e);
            if sleep_or_shutdown(backoff.next_delay(Duration::ZERO), &mut shutdown).await {
                return;
            }
            continue;
        }
        let connected = tokio::select! {
            r = connect(h.url()) => r,
            () = shutdown_signal(&mut shutdown) => return,
        };
        let mut ws = match connected {
            Ok(ws) => ws,
            Err(e) => {
                store.feeds.error(feed, e);
                if sleep_or_shutdown(backoff.next_delay(Duration::ZERO), &mut shutdown).await {
                    return;
                }
                continue;
            }
        };
        store.feeds.connected(feed);
        tracing::info!(feed, "connected");
        let started = Instant::now();
        let reason = session(&store, &mut h, &mut ws, &mut shutdown, &mut bad_total).await;
        store.feeds.disconnected(feed);
        match reason {
            End::Shutdown => {
                let _ = tokio::time::timeout(Duration::from_secs(2), ws.close(None)).await;
                return;
            }
            End::Error(e) => {
                tracing::info!(feed, reason = e, "disconnected");
                store.feeds.error(feed, e);
            }
        }
        if sleep_or_shutdown(backoff.next_delay(started.elapsed()), &mut shutdown).await {
            return;
        }
    }
}

enum End {
    Shutdown,
    Error(&'static str),
}

async fn send_all(ws: &mut WsStream, msgs: Vec<String>) -> Result<(), &'static str> {
    for m in msgs {
        ws.feed(Message::text(m))
            .await
            .map_err(|e| short_ws_error(&e))?;
    }
    ws.flush().await.map_err(|e| short_ws_error(&e))
}

async fn session<H: WsHandler>(
    store: &Store,
    h: &mut H,
    ws: &mut WsStream,
    shutdown: &mut watch::Receiver<bool>,
    bad_total: &mut u64,
) -> End {
    let feed = h.feed();
    let subs = h.subscriptions();
    if let Err(e) = send_all(ws, subs).await {
        return End::Error(e);
    }
    let ping = h.ping();
    let idle = h.idle_timeout();
    let mut last_rx = Instant::now();
    let mut last_ping = Instant::now();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = shutdown_signal(shutdown) => return End::Shutdown,
            _ = tick.tick() => {
                if last_rx.elapsed() >= idle {
                    return End::Error("idle timeout");
                }
                if let Some((msg, every)) = &ping {
                    if last_ping.elapsed() >= *every {
                        last_ping = Instant::now();
                        if let Err(e) = ws.send(msg.clone()).await {
                            return End::Error(short_ws_error(&e));
                        }
                    }
                }
                // Refreshes may call REST; do not let them delay shutdown.
                let extra = tokio::select! {
                    e = h.on_tick() => e,
                    () = shutdown_signal(shutdown) => return End::Shutdown,
                };
                if !extra.is_empty() {
                    if let Err(e) = send_all(ws, extra).await {
                        return End::Error(e);
                    }
                }
            }
            msg = ws.next() => {
                let Some(msg) = msg else { return End::Error("connection closed") };
                let msg = match msg {
                    Ok(m) => m,
                    Err(e) => return End::Error(short_ws_error(&e)),
                };
                last_rx = Instant::now();
                let text = match &msg {
                    Message::Text(t) => Some(t.as_str()),
                    Message::Binary(b) => std::str::from_utf8(b).ok(),
                    Message::Close(_) => return End::Error("closed by upstream"),
                    _ => None,
                };
                if let Some(text) = text {
                    let r = h.on_text(text);
                    if r.data {
                        store.feeds.message(feed, hldl_core::now_ms());
                    }
                    if r.upstream_error {
                        store.feeds.error(feed, "upstream reported an error");
                    }
                    if r.bad > 0 {
                        let before = *bad_total;
                        *bad_total = bad_total.saturating_add(r.bad);
                        tracing::debug!(feed, skipped = r.bad, total = *bad_total, "malformed records skipped");
                        // Report the first one and then every 1000th.
                        if before == 0 || before / 1000 != *bad_total / 1000 {
                            store.feeds.error(feed, "malformed upstream records skipped");
                        }
                    }
                }
            }
        }
    }
}

/// Stable shard index for `key` among `n` shards (FNV-1a).
pub(crate) fn shard_of(key: &str, n: usize) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    let n64 = u64::try_from(n.max(1)).unwrap_or(1);
    usize::try_from(h % n64).unwrap_or(0)
}

/// Truncate text for debug logs.
pub(crate) fn snippet(s: &str) -> &str {
    let mut end = s.len().min(160);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shards_are_stable_and_in_range() {
        for k in ["BTC", "ETH", "xyz:TSLA", ""] {
            let a = shard_of(k, 3);
            assert!(a < 3);
            assert_eq!(a, shard_of(k, 3));
        }
        assert_eq!(shard_of("BTC", 0), 0);
        assert_eq!(shard_of("BTC", 1), 0);
        let mut counts = [0usize; 2];
        for i in 0..1000 {
            counts[shard_of(&format!("C{i}"), 2)] += 1;
        }
        assert!(counts[0] > 350 && counts[1] > 350, "{counts:?}");
    }

    #[test]
    fn snippet_respects_char_boundaries() {
        let s = "é".repeat(200);
        assert!(snippet(&s).len() <= 160);
        assert_eq!(snippet("abc"), "abc");
    }

    #[test]
    fn ws_config_caps_sizes() {
        let c = ws_config();
        assert_eq!(c.max_message_size, Some(16 << 20));
        assert_eq!(c.max_frame_size, Some(4 << 20));
    }
}
