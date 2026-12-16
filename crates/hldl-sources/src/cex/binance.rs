//! Binance USD-M futures all-market liquidation stream `!forceOrder@arr`.
//!
//! <https://developers.binance.com/docs/derivatives/usds-margined-futures/websocket-market-streams/All-Market-Liquidation-Order-Streams>
//! and the routing notice
//! <https://developers.binance.com/docs/derivatives/usds-margined-futures/websocket-market-streams/Important-WebSocket-Change-Notice>:
//! the stream lives under the `/market` path
//! (`wss://fstream.binance.com/market/ws/!forceOrder@arr`); the legacy `/ws`
//! path no longer pushes it. Only the latest liquidation per symbol within
//! 1000 ms is pushed, so this feed undercounts during cascades.
//!
//! Payload: `{"e":"forceOrder","E":..,"o":{"s":"BTCUSDT","S":"SELL","q":..,
//! "p":..,"ap":..,"X":"FILLED","l":..,"z":..,"T":..}}`. `S` is the side of
//! the liquidation order: SELL closes a long, BUY closes a short. Size is
//! the filled quantity `z` (falls back to `q`), price the average fill price
//! `ap` (falls back to `p`). The server pings; tungstenite answers.

use std::{sync::Arc, time::Duration};

use hldl_core::{Coin, Exchange, Liquidation, Millis, Side, Store};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio_tungstenite::tungstenite::Message;

use crate::{
    cex::base_from_concat_symbol,
    parse::{Num, finite, positive},
    ws::{Handled, WsHandler, snippet},
};

pub(crate) const FEED: &str = "binance_liquidations";
pub(crate) const URL: &str = "wss://fstream.binance.com/market/ws/!forceOrder@arr";

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    e: Option<String>,
    o: Order,
}

#[derive(Deserialize)]
struct Order {
    s: String,
    #[serde(rename = "S")]
    side: String,
    q: Num,
    p: Num,
    #[serde(default)]
    ap: Option<Num>,
    #[serde(default)]
    z: Option<Num>,
    #[serde(rename = "T")]
    time: Millis,
}

#[derive(Deserialize)]
struct Combined<'a> {
    #[serde(borrow)]
    data: &'a RawValue,
}

/// Parse one stream message (an event object, an array of them, or a
/// combined-stream wrapper). Returns liquidations and skipped records.
pub(crate) fn parse(text: &str, intern: &mut impl FnMut(&str) -> Coin) -> (Vec<Liquidation>, u64) {
    let trimmed = text.trim_start();
    if trimmed.starts_with('[') {
        let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(trimmed) else {
            return (Vec::new(), 1);
        };
        let mut out = Vec::new();
        let mut bad = 0;
        for i in items {
            match one(i.get(), intern) {
                Ok(Some(l)) => out.push(l),
                Ok(None) => {}
                Err(Malformed) => bad += 1,
            }
        }
        return (out, bad);
    }
    if let Ok(c) = serde_json::from_str::<Combined<'_>>(trimmed) {
        return parse(c.data.get(), intern);
    }
    match one(trimmed, intern) {
        Ok(l) => (l.into_iter().collect(), 0),
        Err(Malformed) => (Vec::new(), 1),
    }
}

/// A record that should have parsed but did not.
struct Malformed;

/// `Ok(None)` is a valid record we do not track (another event type, or a
/// dated or non-USDT/USDC contract such as `BTCUSDT_260327`).
fn one(
    text: &str,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Result<Option<Liquidation>, Malformed> {
    let ev: Event = serde_json::from_str(text).map_err(|_| Malformed)?;
    if ev.e.as_deref().is_some_and(|e| e != "forceOrder") {
        return Ok(None);
    }
    let o = ev.o;
    let Some(base) = base_from_concat_symbol(&o.s) else {
        return Ok(None);
    };
    record(&o, base, intern).map(Some).ok_or(Malformed)
}

fn record(o: &Order, base: &str, intern: &mut impl FnMut(&str) -> Coin) -> Option<Liquidation> {
    let side = match o.side.as_str() {
        "SELL" => Side::Long,
        "BUY" => Side::Short,
        _ => return None,
    };
    let sz =
        o.z.and_then(|z| positive(z.0))
            .or_else(|| positive(o.q.0))?;
    let px =
        o.ap.and_then(|a| positive(a.0))
            .or_else(|| positive(o.p.0))?;
    Some(Liquidation {
        exchange: Exchange::Binance,
        coin: intern(base),
        side,
        px,
        sz,
        notional: finite(px * sz)?,
        time: o.time,
        user: None,
    })
}

#[derive(Debug)]
pub(crate) struct BinanceFeed {
    store: Arc<Store>,
    url: String,
}

impl BinanceFeed {
    pub(crate) fn new(store: Arc<Store>, url: String) -> Self {
        Self { store, url }
    }
}

impl WsHandler for BinanceFeed {
    fn feed(&self) -> &'static str {
        FEED
    }
    fn url(&self) -> &str {
        &self.url
    }
    async fn prepare(&mut self) -> Result<(), &'static str> {
        Ok(())
    }
    fn subscriptions(&mut self) -> Vec<String> {
        Vec::new()
    }
    async fn on_tick(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn ping(&self) -> Option<(Message, Duration)> {
        None
    }
    fn idle_timeout(&self) -> Duration {
        // Quiet markets can go minutes without a liquidation; server pings
        // (every few minutes) also count as traffic.
        Duration::from_secs(15 * 60)
    }
    fn on_text(&mut self, text: &str) -> Handled {
        let store = &self.store;
        let (liqs, bad) = parse(text, &mut |s| store.intern(s));
        if bad > 0 {
            tracing::debug!(feed = FEED, msg = snippet(text), "skipped record");
        }
        let data = !liqs.is_empty();
        for l in liqs {
            store.ingest_liquidation(l);
        }
        Handled {
            data,
            bad,
            upstream_error: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::tests::plain_intern;

    const SAMPLE: &str = r#"{"e":"forceOrder","E":1568014460893,"o":{"s":"BTCUSDT","S":"SELL","o":"LIMIT","f":"IOC","q":"0.014","p":"9910","ap":"9910","X":"FILLED","l":"0.014","z":"0.014","T":1568014460893}}"#;

    #[test]
    fn sell_force_order_is_long_liquidation() {
        let (l, bad) = parse(SAMPLE, &mut plain_intern);
        assert_eq!(bad, 0);
        assert_eq!(l.len(), 1);
        let l = &l[0];
        assert_eq!(l.exchange, Exchange::Binance);
        assert_eq!(&*l.coin, "BTC");
        assert_eq!(l.side, Side::Long);
        assert!((l.notional - 0.014 * 9910.0).abs() < 1e-9);
        assert_eq!(l.time, 1_568_014_460_893);
        assert_eq!(l.user, None);
    }

    #[test]
    fn buy_force_order_and_fallbacks() {
        let msg = r#"{"e":"forceOrder","E":1,"o":{"s":"ETHUSDC","S":"BUY","q":"2","p":"100","ap":"0","z":"0","T":5}}"#;
        let (l, _) = parse(msg, &mut plain_intern);
        assert_eq!(l[0].side, Side::Short);
        assert_eq!(&*l[0].coin, "ETH");
        assert!((l[0].sz - 2.0).abs() < 1e-12);
        assert!((l[0].px - 100.0).abs() < 1e-12);
    }

    #[test]
    fn arrays_wrappers_and_garbage() {
        let arr = format!("[{SAMPLE},{SAMPLE}]");
        assert_eq!(parse(&arr, &mut plain_intern).0.len(), 2);
        let wrapped = format!(r#"{{"stream":"!forceOrder@arr","data":{SAMPLE}}}"#);
        assert_eq!(parse(&wrapped, &mut plain_intern).0.len(), 1);
        // Dated and non-USDT/USDC contracts are filtered, not malformed.
        let dated = SAMPLE.replace("BTCUSDT", "BTCUSDT_250328");
        assert_eq!(parse(&dated, &mut plain_intern), (Vec::new(), 0));
        let mixed = format!(
            "[{dated},{SAMPLE},{}]",
            SAMPLE.replace("BTCUSDT", "BTCBUSD")
        );
        let (l, bad) = parse(&mixed, &mut plain_intern);
        assert_eq!((l.len(), bad), (1, 0));
        let other_event = SAMPLE.replace("forceOrder", "markPriceUpdate");
        assert_eq!(parse(&other_event, &mut plain_intern), (Vec::new(), 0));
        assert_eq!(
            parse(r#"{"e":"forceOrder","o":{}}"#, &mut plain_intern).1,
            1
        );
        let nan = SAMPLE
            .replace(r#""ap":"9910""#, r#""ap":"NaN""#)
            .replace(r#""p":"9910""#, r#""p":"x""#);
        assert_eq!(parse(&nan, &mut plain_intern).1, 1);
        assert_eq!(parse("not json", &mut plain_intern), (Vec::new(), 1));
        assert_eq!(parse("[1,2]", &mut plain_intern).1, 2);
    }
}
