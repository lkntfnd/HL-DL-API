//! OKX v5 public `liquidation-orders` channel for `instType: SWAP`.
//!
//! The official page (<https://www.okx.com/docs-v5/en/#public-data-websocket-liquidation-orders-channel>)
//! could not be fetched from this environment; the payload shape below is
//! the documented example as reproduced in the ccxt OKX client
//! (`handleLiquidation`), and the URL is OKX's public endpoint
//! `wss://ws.okx.com:8443/ws/v5/public`:
//! `{"arg":{"channel":"liquidation-orders","instType":"SWAP"},"data":[{"instId":"BTC-USDT-SWAP",
//! "instFamily":"BTC-USDT","details":[{"side":"buy","posSide":"short","sz":"13","bkPx":"..","bkLoss":"0","ts":".."}]}]}`.
//!
//! - `sz` is in contracts; coin size = `sz * ctVal` and notional =
//!   `sz * ctVal * bkPx` (bankruptcy price). `ctVal` comes from the public
//!   `GET /api/v5/public/instruments?instType=SWAP` (`ctType: linear`,
//!   `ctValCcy` = base coin for USDT/USDC swaps). Inverse swaps are skipped.
//! - Liquidated side = `posSide` (`long`/`short`); for one-way (`net`)
//!   positions it is the opposite of the order `side` (a `sell` closes a long).
//! - Keep-alive: send the text `ping` when idle (< 30 s); the reply is `pong`.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use hldl_core::{Coin, Exchange, Liquidation, Side, Store};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio_tungstenite::tungstenite::Message;

use crate::{
    SourceError,
    cex::base_from_okx_inst,
    info::get_json,
    parse::{Int, Num, finite, positive},
    ws::{Handled, WsHandler, snippet},
};

pub(crate) const FEED: &str = "okx_liquidations";
pub(crate) const WS_URL: &str = "wss://ws.okx.com:8443/ws/v5/public";
pub(crate) const REST_BASE: &str = "https://www.okx.com";
const REFRESH_EVERY: Duration = Duration::from_secs(3600);
const SUBSCRIBE: &str =
    r#"{"op":"subscribe","args":[{"channel":"liquidation-orders","instType":"SWAP"}]}"#;

/// Contract facts for one swap.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Contract {
    pub(crate) base: String,
    pub(crate) ct_val: f64,
}

#[derive(Deserialize)]
struct InstrumentsResp<'a> {
    code: String,
    #[serde(borrow, default)]
    data: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instrument {
    inst_id: String,
    ct_val: Num,
    #[serde(default)]
    ct_val_ccy: String,
    #[serde(default)]
    ct_type: String,
    #[serde(default)]
    settle_ccy: String,
}

/// `instId -> Contract` for linear USDT/USDC swaps.
pub(crate) fn parse_instruments(body: &[u8]) -> Option<HashMap<String, Contract>> {
    let r: InstrumentsResp<'_> = serde_json::from_slice(body).ok()?;
    if r.code != "0" {
        return None;
    }
    Some(
        r.data
            .iter()
            .filter_map(|raw| serde_json::from_str::<Instrument>(raw.get()).ok())
            .filter(|i| i.ct_type == "linear" && matches!(i.settle_ccy.as_str(), "USDT" | "USDC"))
            .filter_map(|i| {
                let base = base_from_okx_inst(&i.inst_id)?.to_owned();
                // ctVal must be denominated in the base coin.
                if !i.ct_val_ccy.is_empty() && i.ct_val_ccy != base {
                    return None;
                }
                let ct_val = positive(i.ct_val.0)?;
                Some((i.inst_id, Contract { base, ct_val }))
            })
            .collect(),
    )
}

async fn fetch_contracts(
    http: &reqwest::Client,
    base: &str,
) -> Result<HashMap<String, Contract>, SourceError> {
    let body = get_json(
        http,
        &format!("{base}/api/v5/public/instruments?instType=SWAP"),
    )
    .await?;
    parse_instruments(&body).ok_or(SourceError::Decode)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WsMsg<'a> {
    #[serde(default)]
    event: Option<String>,
    #[serde(borrow, default)]
    data: Option<Vec<&'a RawValue>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item<'a> {
    inst_id: String,
    #[serde(borrow, default)]
    details: Vec<&'a RawValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Detail {
    #[serde(default)]
    side: String,
    #[serde(default)]
    pos_side: String,
    sz: Num,
    bk_px: Num,
    ts: Int,
}

/// Parse one text message. Liquidations of unknown instruments are counted
/// in `unknown` (the caller refreshes the contract list).
pub(crate) fn parse(
    text: &str,
    contracts: &HashMap<String, Contract>,
    intern: &mut impl FnMut(&str) -> Coin,
) -> (Vec<Liquidation>, Handled, u64) {
    if text == "pong" {
        return (Vec::new(), Handled::default(), 0);
    }
    let Ok(m) = serde_json::from_str::<WsMsg<'_>>(text) else {
        return (
            Vec::new(),
            Handled {
                bad: 1,
                ..Handled::default()
            },
            0,
        );
    };
    if m.event.as_deref() == Some("error") {
        tracing::debug!(feed = FEED, msg = snippet(text), "request rejected");
        return (
            Vec::new(),
            Handled {
                upstream_error: true,
                ..Handled::default()
            },
            0,
        );
    }
    let Some(data) = m.data else {
        return (Vec::new(), Handled::default(), 0);
    };
    let mut out = Vec::new();
    let mut bad = 0;
    let mut unknown = 0;
    for raw in data {
        let Ok(item) = serde_json::from_str::<Item<'_>>(raw.get()) else {
            bad += 1;
            continue;
        };
        let Some(contract) = contracts.get(&item.inst_id) else {
            // Inverse swaps are expected here; only count USDT/USDC ones.
            if base_from_okx_inst(&item.inst_id).is_some() {
                unknown += 1;
            }
            continue;
        };
        for d in item.details {
            match serde_json::from_str::<Detail>(d.get())
                .ok()
                .and_then(|d| liquidation(&d, contract, intern))
            {
                Some(l) => out.push(l),
                None => bad += 1,
            }
        }
    }
    (
        out,
        Handled {
            data: true,
            bad,
            upstream_error: false,
        },
        unknown,
    )
}

fn liquidation(
    d: &Detail,
    c: &Contract,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Option<Liquidation> {
    let side = match (d.pos_side.as_str(), d.side.as_str()) {
        ("long", _) | ("net" | "", "sell") => Side::Long,
        ("short", _) | ("net" | "", "buy") => Side::Short,
        _ => return None,
    };
    let contracts = positive(d.sz.0)?;
    let px = positive(d.bk_px.0)?;
    let sz = finite(contracts * c.ct_val)?;
    Some(Liquidation {
        exchange: Exchange::Okx,
        coin: intern(&c.base),
        side,
        px,
        sz,
        notional: finite(sz * px)?,
        time: d.ts.0,
        user: None,
    })
}

#[derive(Debug)]
pub(crate) struct OkxFeed {
    store: Arc<Store>,
    http: reqwest::Client,
    ws_url: String,
    rest_base: String,
    contracts: HashMap<String, Contract>,
    refreshed: Option<Instant>,
    unknown_seen: bool,
}

impl OkxFeed {
    pub(crate) fn new(store: Arc<Store>, http: reqwest::Client) -> Self {
        Self {
            store,
            http,
            ws_url: WS_URL.into(),
            rest_base: REST_BASE.into(),
            contracts: HashMap::new(),
            refreshed: None,
            unknown_seen: false,
        }
    }
}

impl WsHandler for OkxFeed {
    fn feed(&self) -> &'static str {
        FEED
    }
    fn url(&self) -> &str {
        &self.ws_url
    }
    async fn prepare(&mut self) -> Result<(), &'static str> {
        let fresh = self.refreshed.is_some_and(|t| t.elapsed() < REFRESH_EVERY);
        if fresh && !self.contracts.is_empty() {
            return Ok(());
        }
        match fetch_contracts(&self.http, &self.rest_base).await {
            Ok(c) if !c.is_empty() => {
                self.contracts = c;
                self.refreshed = Some(Instant::now());
                Ok(())
            }
            Ok(_) => Err("no instruments listed"),
            Err(_) if !self.contracts.is_empty() => Ok(()),
            Err(_) => Err("instrument list request failed"),
        }
    }
    fn subscriptions(&mut self) -> Vec<String> {
        vec![SUBSCRIBE.to_owned()]
    }
    async fn on_tick(&mut self) -> Vec<String> {
        let stale = self.refreshed.is_none_or(|t| t.elapsed() >= REFRESH_EVERY);
        // New listings show up as unknown instruments; refresh at most every 5 min for them.
        let early = self.unknown_seen
            && self
                .refreshed
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(300));
        if stale || early {
            self.refreshed = Some(Instant::now());
            self.unknown_seen = false;
            if let Ok(c) = fetch_contracts(&self.http, &self.rest_base).await {
                if !c.is_empty() {
                    self.contracts = c;
                }
            }
        }
        Vec::new()
    }
    fn ping(&self) -> Option<(Message, Duration)> {
        Some((Message::text("ping"), Duration::from_secs(25)))
    }
    fn idle_timeout(&self) -> Duration {
        Duration::from_secs(60)
    }
    fn on_text(&mut self, text: &str) -> Handled {
        let store = &self.store;
        let (liqs, h, unknown) = parse(text, &self.contracts, &mut |s| store.intern(s));
        if unknown > 0 {
            self.unknown_seen = true;
        }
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

    fn contracts() -> HashMap<String, Contract> {
        let body = br#"{"code":"0","msg":"","data":[
            {"instType":"SWAP","instId":"BTC-USDT-SWAP","uly":"BTC-USDT","instFamily":"BTC-USDT","settleCcy":"USDT","ctVal":"0.01","ctMult":"1","ctValCcy":"BTC","ctType":"linear","state":"live"},
            {"instType":"SWAP","instId":"IOST-USDT-SWAP","settleCcy":"USDT","ctVal":"1000","ctValCcy":"IOST","ctType":"linear","state":"live"},
            {"instType":"SWAP","instId":"BTC-USD-SWAP","settleCcy":"BTC","ctVal":"100","ctValCcy":"USD","ctType":"inverse","state":"live"},
            {"instType":"SWAP","instId":"ETH-USDC-SWAP","settleCcy":"USDC","ctVal":"0.001","ctValCcy":"ETH","ctType":"linear"},
            {"instType":"SWAP","instId":"BAD-USDT-SWAP","settleCcy":"USDT","ctVal":"0","ctValCcy":"BAD","ctType":"linear"}
        ]}"#;
        parse_instruments(body).expect("instruments")
    }

    #[test]
    fn instruments_keep_linear_usd_swaps() {
        let c = contracts();
        assert_eq!(c.len(), 3);
        assert_eq!(
            c["BTC-USDT-SWAP"],
            Contract {
                base: "BTC".into(),
                ct_val: 0.01
            }
        );
        assert!(!c.contains_key("BTC-USD-SWAP"));
        assert!(parse_instruments(br#"{"code":"50011","msg":"rate limit","data":[]}"#).is_none());
    }

    // The documented example as carried by ccxt.
    const SAMPLE: &str = r#"{"arg":{"channel":"liquidation-orders","instType":"SWAP"},"data":[{"details":[{"bkLoss":"0","bkPx":"0.007831","ccy":"","posSide":"short","side":"buy","sz":"13","ts":"1692266434010"}],"instFamily":"IOST-USDT","instId":"IOST-USDT-SWAP","instType":"SWAP","uly":"IOST-USDT"}]}"#;

    #[test]
    fn contracts_convert_to_coins_and_usd() {
        let (l, h, unknown) = parse(SAMPLE, &contracts(), &mut plain_intern);
        assert_eq!(
            h,
            Handled {
                data: true,
                bad: 0,
                upstream_error: false
            }
        );
        assert_eq!(unknown, 0);
        let l = &l[0];
        assert_eq!(l.exchange, Exchange::Okx);
        assert_eq!(&*l.coin, "IOST");
        assert_eq!(l.side, Side::Short);
        assert!((l.sz - 13_000.0).abs() < 1e-9);
        assert!((l.notional - 13_000.0 * 0.007_831).abs() < 1e-9);
        assert_eq!(l.time, 1_692_266_434_010);
    }

    #[test]
    fn net_mode_uses_order_side() {
        let msg = r#"{"arg":{},"data":[{"instId":"BTC-USDT-SWAP","details":[
            {"posSide":"net","side":"sell","sz":"2","bkPx":"40000","ts":"1"},
            {"posSide":"","side":"buy","sz":"1","bkPx":"40000","ts":"2"},
            {"posSide":"long","side":"sell","sz":"1","bkPx":"40000","ts":"3"},
            {"posSide":"net","side":"hold","sz":"1","bkPx":"1","ts":"4"},
            {"posSide":"long","sz":"x","bkPx":"1","ts":"5"}
        ]}]}"#;
        let (l, h, _) = parse(msg, &contracts(), &mut plain_intern);
        assert_eq!(
            l.iter().map(|x| x.side).collect::<Vec<_>>(),
            vec![Side::Long, Side::Short, Side::Long]
        );
        assert!((l[0].notional - 2.0 * 0.01 * 40_000.0).abs() < 1e-9);
        assert_eq!(h.bad, 2);
    }

    #[test]
    fn unknown_and_control_messages() {
        let msg = SAMPLE.replace("IOST-USDT-SWAP", "NEW-USDT-SWAP");
        let (l, _, unknown) = parse(&msg, &contracts(), &mut plain_intern);
        assert!(l.is_empty());
        assert_eq!(unknown, 1);
        let inverse = SAMPLE.replace("IOST-USDT-SWAP", "BTC-USD-SWAP");
        assert_eq!(parse(&inverse, &contracts(), &mut plain_intern).2, 0);
        assert_eq!(
            parse("pong", &contracts(), &mut plain_intern).1,
            Handled::default()
        );
        let sub = r#"{"event":"subscribe","arg":{"channel":"liquidation-orders","instType":"SWAP"},"connId":"a4d3ae55"}"#;
        assert_eq!(
            parse(sub, &contracts(), &mut plain_intern).1,
            Handled::default()
        );
        let err = r#"{"event":"error","code":"60012","msg":"Invalid request","connId":"a4d3ae55"}"#;
        assert!(parse(err, &contracts(), &mut plain_intern).1.upstream_error);
        assert_eq!(parse("{{", &contracts(), &mut plain_intern).1.bad, 1);
    }
}
