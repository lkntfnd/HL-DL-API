//! Bybit v5 public linear liquidations, topic `allLiquidation.{symbol}`.
//!
//! - Topic and payload: <https://bybit-exchange.github.io/docs/v5/websocket/public/all-liquidation>.
//!   Pushed every 500 ms; `data[]` items are `{T, s, S, v, p}` where `S` is
//!   the *position* side: "When you receive a `Buy` update, this means that a
//!   long position has been liquidated." `p` is the bankruptcy price.
//! - Connection rules: <https://bybit-exchange.github.io/docs/v5/ws/connect>.
//!   URL `wss://stream.bybit.com/v5/public/linear`; send `{"op":"ping"}`
//!   every 20 s; the `args` of one public connection may not exceed 21,000
//!   characters in total.
//! - Symbols: <https://bybit-exchange.github.io/docs/v5/market/instrument>,
//!   `GET /v5/market/instruments-info?category=linear`, `limit` up to 1000,
//!   paginated with `cursor` / `nextPageCursor`. We keep
//!   `contractType == LinearPerpetual`, `status == Trading` and quote
//!   USDT/USDC, and use `baseCoin` as the coin.
//!
//! Symbols are split over [`SHARDS`] connections by a stable hash, each kept
//! under [`MAX_ARGS_CHARS`] characters of topics.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use hldl_core::{Coin, Exchange, Liquidation, Millis, Side, Store};
use serde::Deserialize;
use serde_json::{json, value::RawValue};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    SourceError,
    cex::base_from_concat_symbol,
    info::get_json,
    parse::{Num, finite, positive},
    ws::{Handled, WsHandler, shard_of, snippet},
};

pub(crate) const FEED: &str = "bybit_liquidations";
pub(crate) const WS_URL: &str = "wss://stream.bybit.com/v5/public/linear";
pub(crate) const REST_BASE: &str = "https://api.bybit.com";
pub(crate) const SHARDS: usize = 2;
const MAX_ARGS_CHARS: usize = 20_000;
const ARGS_PER_MESSAGE: usize = 10;
const MAX_PAGES: usize = 20;
const REFRESH_EVERY: Duration = Duration::from_secs(3600);
const TOPIC_PREFIX: &str = "allLiquidation.";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstrumentsResp<'a> {
    ret_code: i64,
    #[serde(borrow)]
    result: Option<InstrumentsResult<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstrumentsResult<'a> {
    #[serde(borrow)]
    list: Vec<&'a RawValue>,
    #[serde(default)]
    next_page_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instrument {
    symbol: String,
    #[serde(default)]
    contract_type: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    base_coin: String,
    #[serde(default)]
    quote_coin: String,
}

/// Kept `(symbol, base coin)` pairs of one page and the next cursor.
pub(crate) type InstrumentsPage = (Vec<(String, String)>, Option<String>);

pub(crate) fn parse_instruments(body: &[u8]) -> Option<InstrumentsPage> {
    let r: InstrumentsResp<'_> = serde_json::from_slice(body).ok()?;
    if r.ret_code != 0 {
        return None;
    }
    let res = r.result?;
    let kept = res
        .list
        .iter()
        .filter_map(|raw| serde_json::from_str::<Instrument>(raw.get()).ok())
        .filter(|i| {
            i.contract_type == "LinearPerpetual"
                && i.status == "Trading"
                && matches!(i.quote_coin.as_str(), "USDT" | "USDC")
                && !i.base_coin.is_empty()
        })
        .map(|i| (i.symbol, i.base_coin))
        .collect();
    Some((kept, res.next_page_cursor.filter(|c| !c.is_empty())))
}

async fn fetch_symbols(
    http: &reqwest::Client,
    base: &str,
) -> Result<HashMap<String, String>, SourceError> {
    let mut out = HashMap::new();
    let mut cursor: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let mut url = format!("{base}/v5/market/instruments-info?category=linear&limit=1000");
        if let Some(c) = &cursor {
            url.push_str("&cursor=");
            url.push_str(&encode_query(c));
        }
        let body = get_json(http, &url).await?;
        let (page, next) = parse_instruments(&body).ok_or(SourceError::Decode)?;
        out.extend(page);
        match next {
            Some(n) if cursor.as_deref() != Some(n.as_str()) => cursor = Some(n),
            _ => break,
        }
    }
    Ok(out)
}

/// Percent-encode a query value (cursors may contain `=`, `%`, `&`).
pub(crate) fn encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[derive(Deserialize)]
struct WsMsg<'a> {
    #[serde(default)]
    topic: Option<String>,
    #[serde(borrow, default)]
    data: Option<&'a RawValue>,
    #[serde(default)]
    success: Option<bool>,
    #[serde(default)]
    op: Option<String>,
}

#[derive(Deserialize)]
struct RawLiq {
    #[serde(rename = "T")]
    time: Millis,
    s: String,
    #[serde(rename = "S")]
    side: String,
    v: Num,
    p: Num,
}

/// Parse one message. `bases` maps symbols to base coins (falls back to
/// stripping the quote).
pub(crate) fn parse(
    text: &str,
    bases: &HashMap<String, String>,
    intern: &mut impl FnMut(&str) -> Coin,
) -> (Vec<Liquidation>, Handled) {
    let Ok(m) = serde_json::from_str::<WsMsg<'_>>(text) else {
        return (
            Vec::new(),
            Handled {
                bad: 1,
                ..Handled::default()
            },
        );
    };
    if m.success == Some(false) {
        tracing::debug!(feed = FEED, op = ?m.op, msg = snippet(text), "request rejected");
        return (
            Vec::new(),
            Handled {
                upstream_error: true,
                ..Handled::default()
            },
        );
    }
    let is_liq = m
        .topic
        .as_deref()
        .is_some_and(|t| t.starts_with(TOPIC_PREFIX));
    let (true, Some(data)) = (is_liq, m.data) else {
        return (Vec::new(), Handled::default());
    };
    let items: Vec<&RawValue> = match data.get().trim_start().as_bytes().first() {
        Some(b'[') => serde_json::from_str(data.get()).unwrap_or_default(),
        _ => vec![data],
    };
    let mut out = Vec::new();
    let mut bad = 0;
    for raw in items {
        let Ok(r) = serde_json::from_str::<RawLiq>(raw.get()) else {
            bad += 1;
            continue;
        };
        // A symbol outside the USDT/USDC linear list is expected, not malformed.
        let Some(base) = bases
            .get(&r.s)
            .map(String::as_str)
            .or_else(|| base_from_concat_symbol(&r.s))
        else {
            continue;
        };
        match liquidation(&r, base, intern) {
            Some(l) => out.push(l),
            None => bad += 1,
        }
    }
    (
        out,
        Handled {
            data: true,
            bad,
            upstream_error: false,
        },
    )
}

fn liquidation(
    r: &RawLiq,
    base: &str,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Option<Liquidation> {
    // Position side, per the Bybit docs.
    let side = match r.side.as_str() {
        "Buy" => Side::Long,
        "Sell" => Side::Short,
        _ => return None,
    };
    let sz = positive(r.v.0)?;
    let px = positive(r.p.0)?;
    Some(Liquidation {
        exchange: Exchange::Bybit,
        coin: intern(base),
        side,
        px,
        sz,
        notional: finite(px * sz)?,
        time: r.time,
        user: None,
    })
}

#[derive(Debug)]
pub(crate) struct BybitShard {
    store: Arc<Store>,
    http: reqwest::Client,
    ws_url: String,
    rest_base: String,
    shard: usize,
    shards: usize,
    bases: HashMap<String, String>,
    subscribed: HashSet<String>,
    args_chars: usize,
    refreshed: Option<Instant>,
    cap_warned: bool,
}

impl BybitShard {
    pub(crate) fn new(store: Arc<Store>, http: reqwest::Client, shard: usize) -> Self {
        Self {
            store,
            http,
            ws_url: WS_URL.into(),
            rest_base: REST_BASE.into(),
            shard,
            shards: SHARDS,
            bases: HashMap::new(),
            subscribed: HashSet::new(),
            args_chars: 0,
            refreshed: None,
            cap_warned: false,
        }
    }

    fn mine(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .bases
            .keys()
            .filter(|s| shard_of(s, self.shards) == self.shard)
            .cloned()
            .collect();
        v.sort();
        v
    }

    fn new_subscriptions(&mut self) -> Vec<String> {
        let mut topics = Vec::new();
        for sym in self.mine() {
            if self.subscribed.contains(&sym) {
                continue;
            }
            let topic = format!("{TOPIC_PREFIX}{sym}");
            // Quotes and comma in the JSON array.
            let cost = topic.len() + 3;
            if self.args_chars + cost > MAX_ARGS_CHARS {
                if !self.cap_warned {
                    self.cap_warned = true;
                    self.store
                        .feeds
                        .error(FEED, "topic cap reached; some symbols not tracked");
                }
                continue;
            }
            self.args_chars += cost;
            self.subscribed.insert(sym);
            topics.push(topic);
        }
        topics
            .chunks(ARGS_PER_MESSAGE)
            .map(|c| json!({"op": "subscribe", "args": c}).to_string())
            .collect()
    }
}

impl WsHandler for BybitShard {
    fn feed(&self) -> &'static str {
        FEED
    }
    fn url(&self) -> &str {
        &self.ws_url
    }
    async fn prepare(&mut self) -> Result<(), &'static str> {
        let fresh = self.refreshed.is_some_and(|t| t.elapsed() < REFRESH_EVERY);
        if fresh && !self.bases.is_empty() {
            return Ok(());
        }
        match fetch_symbols(&self.http, &self.rest_base).await {
            Ok(b) if !b.is_empty() => {
                self.bases = b;
                self.refreshed = Some(Instant::now());
                Ok(())
            }
            Ok(_) => Err("no symbols listed"),
            Err(_) if !self.bases.is_empty() => Ok(()),
            Err(_) => Err("symbol list request failed"),
        }
    }
    fn subscriptions(&mut self) -> Vec<String> {
        self.subscribed.clear();
        self.args_chars = 0;
        self.cap_warned = false;
        self.new_subscriptions()
    }
    async fn on_tick(&mut self) -> Vec<String> {
        if self.refreshed.is_some_and(|t| t.elapsed() < REFRESH_EVERY) {
            return Vec::new();
        }
        // Mark first so a failing refresh is retried an hour later, not every second.
        self.refreshed = Some(Instant::now());
        match fetch_symbols(&self.http, &self.rest_base).await {
            Ok(b) if !b.is_empty() => {
                self.bases.extend(b);
                self.new_subscriptions()
            }
            _ => Vec::new(),
        }
    }
    fn ping(&self) -> Option<(Message, Duration)> {
        Some((Message::text(r#"{"op":"ping"}"#), Duration::from_secs(20)))
    }
    fn idle_timeout(&self) -> Duration {
        Duration::from_secs(60)
    }
    fn on_text(&mut self, text: &str) -> Handled {
        let store = &self.store;
        let (liqs, h) = parse(text, &self.bases, &mut |s| store.intern(s));
        for l in liqs {
            store.ingest_liquidation(l);
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::tests::plain_intern;
    use hldl_core::StoreConfig;

    const SAMPLE: &str = r#"{"topic":"allLiquidation.ROSEUSDT","type":"snapshot","ts":1739502303204,"data":[{"T":1739502302929,"s":"ROSEUSDT","S":"Sell","v":"20000","p":"0.04499"}]}"#;

    #[test]
    fn position_side_follows_docs() {
        let (l, h) = parse(SAMPLE, &HashMap::new(), &mut plain_intern);
        assert_eq!(
            h,
            Handled {
                data: true,
                bad: 0,
                upstream_error: false
            }
        );
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].side, Side::Short);
        assert_eq!(&*l[0].coin, "ROSE");
        assert_eq!(l[0].exchange, Exchange::Bybit);
        assert!((l[0].notional - 20_000.0 * 0.044_99).abs() < 1e-9);
        assert_eq!(l[0].time, 1_739_502_302_929);
        let buy = SAMPLE.replace(r#""S":"Sell""#, r#""S":"Buy""#);
        assert_eq!(
            parse(&buy, &HashMap::new(), &mut plain_intern).0[0].side,
            Side::Long
        );
    }

    #[test]
    fn base_map_wins_and_bad_records_are_counted() {
        let mut bases = HashMap::new();
        bases.insert("BTCPERP".to_owned(), "BTC".to_owned());
        let msg = r#"{"topic":"allLiquidation.BTCPERP","data":[{"T":1,"s":"BTCPERP","S":"Buy","v":"1","p":"100"},{"T":1,"s":"ETHUSDT","S":"Up","v":"1","p":"1"},{"T":1,"s":"BTCUSD","S":"Buy","v":"1","p":"1"},{"bad":true}]}"#;
        let (l, h) = parse(msg, &bases, &mut plain_intern);
        assert_eq!(l.len(), 1);
        assert_eq!(&*l[0].coin, "BTC");
        // ETHUSDT with an unknown side and the junk record are malformed;
        // the inverse BTCUSD contract is filtered without counting.
        assert_eq!(h.bad, 2);
    }

    #[test]
    fn control_messages() {
        let pong = r#"{"success":true,"ret_msg":"pong","conn_id":"x","req_id":"","op":"ping"}"#;
        assert_eq!(
            parse(pong, &HashMap::new(), &mut plain_intern).1,
            Handled::default()
        );
        let rejected = r#"{"success":false,"ret_msg":"error:handler not found","op":"subscribe"}"#;
        assert!(
            parse(rejected, &HashMap::new(), &mut plain_intern)
                .1
                .upstream_error
        );
        assert_eq!(parse("{", &HashMap::new(), &mut plain_intern).1.bad, 1);
    }

    #[test]
    fn instruments_filter_and_cursor() {
        let body = br#"{"retCode":0,"retMsg":"OK","result":{"category":"linear","list":[
            {"symbol":"BTCUSDT","contractType":"LinearPerpetual","status":"Trading","baseCoin":"BTC","quoteCoin":"USDT","settleCoin":"USDT"},
            {"symbol":"BTCPERP","contractType":"LinearPerpetual","status":"Trading","baseCoin":"BTC","quoteCoin":"USDC","settleCoin":"USDC"},
            {"symbol":"BTC-26DEC25","contractType":"LinearFutures","status":"Trading","baseCoin":"BTC","quoteCoin":"USDC"},
            {"symbol":"NEWUSDT","contractType":"LinearPerpetual","status":"PreLaunch","baseCoin":"NEW","quoteCoin":"USDT"},
            {"symbol":"ETHUSDT","contractType":"LinearPerpetual","status":"Trading","baseCoin":"ETH","quoteCoin":"USDT"}
        ],"nextPageCursor":"first%3D2"}}"#;
        let (kept, next) = parse_instruments(body).expect("parse");
        assert_eq!(kept.len(), 3);
        assert!(kept.contains(&("BTCPERP".to_owned(), "BTC".to_owned())));
        assert_eq!(next.as_deref(), Some("first%3D2"));
        let last = br#"{"retCode":0,"result":{"list":[],"nextPageCursor":""}}"#;
        assert_eq!(parse_instruments(last).expect("parse").1, None);
        assert!(parse_instruments(br#"{"retCode":10001,"result":null}"#).is_none());
        assert_eq!(encode_query("a=b%&c"), "a%3Db%25%26c");
    }

    #[test]
    fn subscriptions_are_batched_and_capped() {
        let store = Arc::new(Store::new(StoreConfig::default()));
        let mut s = BybitShard::new(store, reqwest::Client::new(), 0);
        s.shards = 1;
        for i in 0..25 {
            s.bases.insert(format!("C{i}USDT"), format!("C{i}"));
        }
        let msgs = s.subscriptions();
        assert_eq!(msgs.len(), 3);
        assert!(msgs[0].starts_with(r#"{"args":["allLiquidation."#));
        assert!(msgs[0].ends_with(r#"],"op":"subscribe"}"#));
        assert_eq!(s.subscribed.len(), 25);
        // Re-subscribing after a reconnect starts from scratch.
        assert_eq!(s.subscriptions().len(), 3);
        // Cap: shrink the budget so only some fit.
        s.subscribed.clear();
        s.args_chars = MAX_ARGS_CHARS - 50;
        let n = s.new_subscriptions().len();
        assert_eq!(n, 1);
        assert!(s.subscribed.len() < 25);
    }
}
