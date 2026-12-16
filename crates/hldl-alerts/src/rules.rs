//! Rule matching: stream events and periodic store scans become candidates.
//! Every function here is synchronous and takes short store read locks only.

use std::{collections::HashMap, sync::Arc};

use hldl_core::{
    Address, ChangeKind, Exchange, HlpFlip, Liquidation, Millis, PolyTrade, PositionChange, Side,
    Store, StreamEvent, Tags, Trade, TradeSide,
};
use serde::Serialize;
use serde_json::Value;

use crate::{
    config::{Filters, Rule, RuleKind, SideFilter, defaults},
    format::{Message, pct, pct_signed, price, short_addr, size, usd, usd_signed, wallet},
};

/// Cap on a cooldown subject key (Polymarket market titles can be long).
const MAX_SUBJECT: usize = 160;
/// Most near-liquidation positions scanned per rule per tick.
const NEAR_LIQ_SCAN: usize = 2_000;
/// Fewest HLP samples for a z-score (matches `hldl-core`).
const MIN_Z_SAMPLES: u32 = 30;

/// A rule matched; cooldown has not been applied yet.
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub rule: usize,
    pub subject: String,
    pub time: Millis,
    pub message: Message,
    pub data: Value,
}

impl Filters {
    fn coin_ok(&self, coin: &str) -> bool {
        self.coins
            .as_ref()
            .is_none_or(|cs| cs.iter().any(|c| c.eq_ignore_ascii_case(coin)))
    }
    fn usd_ok(&self, usd: f64) -> bool {
        usd.is_finite() && usd >= self.min_usd.unwrap_or(0.0)
    }
    fn tags_ok(&self, tags: Tags) -> bool {
        self.tag_mask.is_none_or(|m| tags.intersects(m))
    }
}

fn subject(s: String) -> String {
    if s.len() <= MAX_SUBJECT {
        return s;
    }
    let mut end = MAX_SUBJECT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_owned()
}

fn exchange_name(e: Exchange) -> &'static str {
    match e {
        Exchange::Hyperliquid => "Hyperliquid",
        Exchange::Binance => "Binance",
        Exchange::Bybit => "Bybit",
        Exchange::Okx => "OKX",
    }
}

const fn side_name(s: Side) -> &'static str {
    match s {
        Side::Long => "long",
        Side::Short => "short",
    }
}

const fn trade_side_name(s: TradeSide) -> &'static str {
    match s {
        TradeSide::Buy => "buy",
        TradeSide::Sell => "sell",
    }
}

const fn change_name(k: ChangeKind) -> &'static str {
    match k {
        ChangeKind::Opened => "opened",
        ChangeKind::Increased => "increased",
        ChangeKind::Reduced => "reduced",
        ChangeKind::Closed => "closed",
        ChangeKind::Flipped => "flipped",
    }
}

/// Label and registry tags of a wallet.
struct WalletInfo {
    address: Address,
    label: Option<Arc<str>>,
    tags: Tags,
}

impl WalletInfo {
    fn lookup(store: &Store, address: Address) -> Self {
        Self {
            address,
            label: store.label(&address),
            tags: store.whales.read().tags_of(&address),
        }
    }
    fn text(&self) -> String {
        wallet(&self.address, self.label.as_deref(), self.tags)
    }
    fn json(&self) -> Value {
        serde_json::json!({
            "address": self.address,
            "label": self.label.as_deref(),
            "tags": self.tags,
        })
    }
}

/// The event serialized, with extra keys merged in.
fn data<T: Serialize>(event: &T, extra: &[(&str, Value)]) -> Value {
    let mut v = serde_json::to_value(event).unwrap_or(Value::Null);
    if let Value::Object(map) = &mut v {
        for (k, x) in extra {
            map.insert((*k).to_owned(), x.clone());
        }
    }
    v
}

/// Candidates for one stream event across all enabled event rules.
pub(crate) fn eval_event(rules: &[Rule], ev: &StreamEvent, store: &Store) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        if !rule.enabled {
            continue;
        }
        let c = match (rule.kind, ev) {
            (RuleKind::Liquidation, StreamEvent::Liquidation(l)) => {
                liquidation(&rule.filters, l, store)
            }
            (RuleKind::WhaleTrade, StreamEvent::WhaleTrade(t)) => {
                trade(&rule.filters, t, store, "Whale trade")
            }
            (RuleKind::LargeTrade, StreamEvent::LargeTrade(t)) => {
                trade(&rule.filters, t, store, "Large trade")
            }
            (RuleKind::PositionChange, StreamEvent::PositionChange(c)) => {
                position_change(&rule.filters, c, store)
            }
            (RuleKind::HlpFlip, StreamEvent::HlpFlip(f)) => Some(hlp_flip(f)),
            (RuleKind::PolyWhale, StreamEvent::PolyWhale(p)) => poly_whale(&rule.filters, p),
            _ => None,
        };
        if let Some((subject_key, time, message, data)) = c {
            out.push(Candidate {
                rule: i,
                subject: subject(subject_key),
                time,
                message,
                data,
            });
        }
    }
    out
}

type Matched = (String, Millis, Message, Value);

fn liquidation(f: &Filters, l: &Liquidation, store: &Store) -> Option<Matched> {
    if !(f.usd_ok(l.notional) && f.coin_ok(&l.coin)) {
        return None;
    }
    if f.exchanges
        .as_ref()
        .is_some_and(|ex| !ex.contains(&l.exchange))
    {
        return None;
    }
    match (f.side, l.side) {
        (Some(SideFilter::Long), Side::Short) | (Some(SideFilter::Short), Side::Long) => {
            return None;
        }
        _ => {}
    }
    let side = side_name(l.side);
    let mut lines = vec![format!(
        "{} · {} {} @ {}",
        exchange_name(l.exchange),
        size(l.sz),
        l.coin,
        price(l.px)
    )];
    let mut extra = Vec::new();
    if let Some(user) = l.user {
        let w = WalletInfo::lookup(store, user);
        lines.push(format!("Wallet {}", w.text()));
        extra.push(("wallet", w.json()));
    }
    let exchange = serde_json::to_value(l.exchange)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .unwrap_or_default();
    Some((
        format!("{exchange}:{}:{side}", l.coin),
        l.time,
        Message {
            title: format!("Liquidation: {} {side} {}", l.coin, usd(l.notional)),
            lines,
        },
        data(l, &extra),
    ))
}

fn trade(f: &Filters, t: &Trade, store: &Store, label: &str) -> Option<Matched> {
    if !(f.usd_ok(t.notional) && f.coin_ok(&t.coin)) {
        return None;
    }
    match (f.side, t.side) {
        (Some(SideFilter::Buy), TradeSide::Sell) | (Some(SideFilter::Sell), TradeSide::Buy) => {
            return None;
        }
        _ => {}
    }
    let buyer = t.buyer.map(|a| WalletInfo::lookup(store, a));
    let seller = t.seller.map(|a| WalletInfo::lookup(store, a));
    if let Some(mask) = f.tag_mask {
        let hit = [&buyer, &seller]
            .into_iter()
            .flatten()
            .any(|w| w.tags.intersects(mask));
        if !hit {
            return None;
        }
    }
    let side = trade_side_name(t.side);
    let mut lines = vec![format!("{} {} @ {}", size(t.sz), t.coin, price(t.px))];
    let mut extra = Vec::new();
    if let Some(w) = &buyer {
        lines.push(format!("Buyer {}", w.text()));
        extra.push(("buyer_info", w.json()));
    }
    if let Some(w) = &seller {
        lines.push(format!("Seller {}", w.text()));
        extra.push(("seller_info", w.json()));
    }
    Some((
        format!("{}:{side}", t.coin),
        t.time,
        Message {
            title: format!("{label}: {} {side} {}", t.coin, usd(t.notional)),
            lines,
        },
        data(t, &extra),
    ))
}

fn signed_size(x: f64) -> String {
    if x > 0.0 {
        format!("{} long", size(x))
    } else if x < 0.0 {
        format!("{} short", size(-x))
    } else {
        "0".to_owned()
    }
}

fn position_change(f: &Filters, c: &PositionChange, store: &Store) -> Option<Matched> {
    if f.kinds.as_ref().is_some_and(|k| !k.contains(&c.kind)) {
        return None;
    }
    if !(f.usd_ok(c.delta_usd) && f.coin_ok(&c.coin)) {
        return None;
    }
    if f.wallets.as_ref().is_some_and(|w| !w.contains(&c.address)) {
        return None;
    }
    let w = WalletInfo::lookup(store, c.address);
    if !f.tags_ok(w.tags) {
        return None;
    }
    let kind = change_name(c.kind);
    let direction = match c.kind {
        ChangeKind::Flipped if c.size_after > 0.0 => "short → long",
        ChangeKind::Flipped => "long → short",
        ChangeKind::Closed if c.size_before > 0.0 => "long",
        ChangeKind::Closed => "short",
        _ if c.size_after > 0.0 => "long",
        _ => "short",
    };
    let mut lines = vec![
        format!("Wallet {}", w.text()),
        format!(
            "Size {} → {}",
            signed_size(c.size_before),
            signed_size(c.size_after)
        ),
        format!("Price {}", price(c.px)),
    ];
    if let Some(liq) = c.liquidation_px {
        lines.push(format!("Liq. price {}", price(liq)));
    }
    Some((
        format!("{}:{}:{kind}", c.address, c.coin),
        c.time,
        Message {
            title: format!(
                "Position {kind}: {} {direction} {}",
                c.coin,
                usd(c.delta_usd)
            ),
            lines,
        },
        data(c, &[("wallet", w.json())]),
    ))
}

fn hlp_flip(f: &HlpFlip) -> Matched {
    let to = if f.to_delta_usd > 0.0 {
        "long"
    } else {
        "short"
    };
    let mut lines = vec![format!(
        "Net delta {} → {}",
        usd_signed(f.from_delta_usd),
        usd_signed(f.to_delta_usd)
    )];
    let pxs: Vec<String> = [("BTC", f.btc_px), ("ETH", f.eth_px)]
        .into_iter()
        .filter_map(|(c, p)| p.map(|p| format!("{c} {}", price(p))))
        .collect();
    if !pxs.is_empty() {
        lines.push(pxs.join(" · "));
    }
    (
        "hlp".to_owned(),
        f.time,
        Message {
            title: format!("HLP net delta flipped {to}"),
            lines,
        },
        data(f, &[]),
    )
}

fn poly_wallet(w: &str) -> String {
    w.parse::<Address>()
        .map_or_else(|_| w.chars().take(42).collect(), |a| short_addr(&a))
}

fn poly_whale(f: &Filters, p: &PolyTrade) -> Option<Matched> {
    if !f.usd_ok(p.usd) {
        return None;
    }
    let trader = match &p.name {
        Some(n) if !n.trim().is_empty() => format!("{} ({})", n.trim(), poly_wallet(&p.wallet)),
        _ => poly_wallet(&p.wallet),
    };
    let market_key = p.slug.as_deref().unwrap_or(&p.market);
    Some((
        format!("{}:{market_key}", p.wallet),
        p.time,
        Message {
            title: format!(
                "Polymarket whale: {} {} {}",
                usd(p.usd),
                trade_side_name(p.side),
                p.outcome
            ),
            lines: vec![
                format!("Market: {}", p.market),
                format!("Price {:.3} · {} shares", p.price, size(p.size)),
                format!("Trader {trader}"),
            ],
        },
        data(p, &[]),
    ))
}

/// Candidates of every enabled periodic rule from current store state.
pub(crate) fn eval_periodic(rules: &[Rule], store: &Store, now: Millis) -> Vec<Candidate> {
    let mut out = Vec::new();
    for (i, rule) in rules.iter().enumerate() {
        if !rule.enabled {
            continue;
        }
        let found = match rule.kind {
            RuleKind::NearLiquidation => near_liquidation(&rule.filters, store),
            RuleKind::Funding => funding(&rule.filters, store),
            RuleKind::OiChange => oi_change(&rule.filters, store, now),
            RuleKind::HlpSentiment => hlp_sentiment(&rule.filters, store, now),
            _ => continue,
        };
        out.extend(found.into_iter().map(|(s, message, data)| Candidate {
            rule: i,
            subject: subject(s),
            time: now,
            message,
            data,
        }));
    }
    out
}

type Found = (String, Message, Value);

fn near_liquidation(f: &Filters, store: &Store) -> Vec<Found> {
    let max = f.max_distance_pct.unwrap_or(defaults::MAX_DISTANCE_PCT);
    let positions = store.positions.read().near_liquidation(max, NEAR_LIQ_SCAN);
    let candidates: Vec<_> = positions
        .into_iter()
        .filter(|p| f.usd_ok(p.notional) && f.coin_ok(&p.coin))
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let tags: HashMap<Address, Tags> = {
        let whales = store.whales.read();
        candidates
            .iter()
            .map(|p| (p.address, whales.tags_of(&p.address)))
            .collect()
    };
    candidates
        .into_iter()
        .filter(|p| f.tags_ok(tags.get(&p.address).copied().unwrap_or_default()))
        .filter_map(|p| {
            let distance = p.distance_to_liq_pct()?;
            let w = WalletInfo {
                address: p.address,
                label: store.label(&p.address),
                tags: tags.get(&p.address).copied().unwrap_or_default(),
            };
            let message = Message {
                title: format!(
                    "Near liquidation: {} {} {} away",
                    p.coin,
                    side_name(p.side),
                    pct(distance, 2)
                ),
                lines: vec![
                    format!("Wallet {}", w.text()),
                    format!("Size {} {} · {}", size(p.size), p.coin, usd(p.notional)),
                    format!(
                        "Mark {} · Liq. {}",
                        p.mark_px.map_or_else(|| "n/a".to_owned(), price),
                        p.liquidation_px.map_or_else(|| "n/a".to_owned(), price)
                    ),
                ],
            };
            let d = data(
                &p,
                &[
                    ("distance_pct", serde_json::json!(distance)),
                    ("wallet", w.json()),
                ],
            );
            Some((format!("{}:{}", p.address, p.coin), message, d))
        })
        .collect()
}

fn funding(f: &Filters, store: &Store) -> Vec<Found> {
    let Some(min) = f.min_abs_hourly else {
        return Vec::new();
    };
    let mut hits: Vec<_> = store
        .asset_ctxs
        .read()
        .values()
        .filter(|c| c.funding.is_finite() && c.funding.abs() >= min && f.coin_ok(&c.coin))
        .cloned()
        .collect();
    hits.sort_by(|a, b| a.coin.cmp(&b.coin));
    let predicted = store.funding.read();
    hits.into_iter()
        .map(|c| {
            let mut lines = vec![
                format!(
                    "Annualised {}",
                    pct_signed(c.funding * 24.0 * 365.0 * 100.0, 1)
                ),
                format!(
                    "Mark {} · OI {}",
                    price(c.mark_px),
                    usd(c.open_interest_usd)
                ),
            ];
            let mut extra = Vec::new();
            if let Some(p) = predicted.get(&c.coin) {
                let venues: Vec<String> = p
                    .venues
                    .iter()
                    .take(5)
                    .map(|v| format!("{} {}/h", v.venue, pct_signed(v.rate_hourly * 100.0, 4)))
                    .collect();
                if !venues.is_empty() {
                    lines.push(format!("Predicted: {}", venues.join(", ")));
                }
                extra.push(("predicted", serde_json::to_value(p).unwrap_or(Value::Null)));
            }
            let message = Message {
                title: format!("Funding: {} {}/h", c.coin, pct_signed(c.funding * 100.0, 4)),
                lines,
            };
            (c.coin.to_string(), message, data(&c, &extra))
        })
        .collect()
}

fn oi_change(f: &Filters, store: &Store, now: Millis) -> Vec<Found> {
    let (Some(window), Some(min_pct)) = (f.window, f.min_pct) else {
        return Vec::new();
    };
    let min_oi = f.min_oi_usd.unwrap_or(0.0);
    let changes = store.oi.read().changes(window, now);
    let mut hits: Vec<_> = changes
        .into_iter()
        .filter(|c| {
            c.from_usd > 0.0
                && c.change_pct.is_finite()
                && c.change_pct.abs() >= min_pct
                && c.from_usd.max(c.to_usd) >= min_oi
                && f.coin_ok(&c.coin)
        })
        .collect();
    hits.sort_by(|a, b| a.coin.cmp(&b.coin));
    hits.into_iter()
        .map(|c| {
            let message = Message {
                title: format!(
                    "OI {} {}: {}",
                    window.label(),
                    c.coin,
                    pct_signed(c.change_pct, 1)
                ),
                lines: vec![
                    format!(
                        "{} → {} ({})",
                        usd(c.from_usd),
                        usd(c.to_usd),
                        usd_signed(c.change_usd)
                    ),
                    format!("Price {}", pct_signed(c.price_change_pct, 2)),
                ],
            };
            let d = data(&c, &[("window", serde_json::json!(window.label()))]);
            (c.coin.to_string(), message, d)
        })
        .collect()
}

fn hlp_sentiment(f: &Filters, store: &Store, now: Millis) -> Vec<Found> {
    let hours = f.hours.unwrap_or(defaults::HOURS);
    let min_z = f.min_abs_z.unwrap_or(defaults::MIN_ABS_Z);
    let Some(s) = store.hlp.read().sentiment(now, hours) else {
        return Vec::new();
    };
    if s.samples < MIN_Z_SAMPLES || !s.z_score.is_finite() || s.z_score.abs() < min_z {
        return Vec::new();
    }
    let message = Message {
        title: format!("HLP sentiment: {} (z {:+.2})", s.signal, s.z_score),
        lines: vec![
            format!(
                "Net delta {} vs mean {} over {hours}h",
                usd_signed(s.net_delta_usd),
                usd_signed(s.mean_usd)
            ),
            format!(
                "Percentile {} · {} samples",
                pct(s.percentile, 0),
                s.samples
            ),
        ],
    };
    vec![(s.signal.to_owned(), message, data(&s, &[]))]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod tests {
    use hldl_core::{AccountSnapshot, AssetCtx, Coin, HlpStrategy, Position, StoreConfig};

    use super::*;
    use crate::config::tests::parse;

    pub(crate) fn addr(n: u8) -> Address {
        Address([n; 20])
    }

    pub(crate) fn store() -> Store {
        Store::new(StoreConfig::default())
    }

    pub(crate) fn rules(text: &str) -> Vec<Rule> {
        parse(text).unwrap().rules
    }

    pub(crate) fn liq(coin: &str, side: Side, notional: f64, exchange: Exchange) -> Liquidation {
        Liquidation {
            exchange,
            coin: Coin::from(coin),
            side,
            px: 100.0,
            sz: notional / 100.0,
            notional,
            time: 1_000,
            user: None,
        }
    }

    fn trade_ev(side: TradeSide, notional: f64) -> Trade {
        Trade {
            coin: Coin::from("BTC"),
            side,
            px: 100_000.0,
            sz: notional / 100_000.0,
            notional,
            time: 5,
            tid: 1,
            hash: None,
            buyer: Some(addr(1)),
            seller: Some(addr(2)),
        }
    }

    fn names(c: &[Candidate], rules: &[Rule]) -> Vec<String> {
        c.iter().map(|c| rules[c.rule].name.clone()).collect()
    }

    #[test]
    fn liquidation_filters() {
        let r = rules(
            r#"
[[rule]]
name = "all"
kind = "liquidation"
channels = ["tg"]

[[rule]]
name = "big-btc-long-hl"
kind = "liquidation"
channels = ["tg"]
min_usd = 1_000_000
coins = ["btc"]
exchanges = ["hyperliquid"]
side = "long"

[[rule]]
name = "off"
kind = "liquidation"
channels = ["tg"]
enabled = false
"#,
        );
        let s = store();
        let ev = |l| StreamEvent::Liquidation(l);
        let big = liq("BTC", Side::Long, 2_000_000.0, Exchange::Hyperliquid);
        assert_eq!(
            names(&eval_event(&r, &ev(big.clone()), &s), &r),
            ["all", "big-btc-long-hl"]
        );
        for miss in [
            liq("BTC", Side::Long, 999_999.0, Exchange::Hyperliquid),
            liq("ETH", Side::Long, 2_000_000.0, Exchange::Hyperliquid),
            liq("BTC", Side::Short, 2_000_000.0, Exchange::Hyperliquid),
            liq("BTC", Side::Long, 2_000_000.0, Exchange::Binance),
        ] {
            assert_eq!(names(&eval_event(&r, &ev(miss), &s), &r), ["all"]);
        }
        let c = &eval_event(&r, &ev(big), &s)[1];
        assert_eq!(c.subject, "hyperliquid:BTC:long");
        assert_eq!(c.message.title, "Liquidation: BTC long $2,000,000");
        assert_eq!(c.message.lines[0], "Hyperliquid · 20,000 BTC @ $100.00");
        assert_eq!(c.data["coin"], "BTC");
        // Other event kinds never match a liquidation rule.
        assert!(
            eval_event(
                &r,
                &StreamEvent::WhaleTrade(trade_ev(TradeSide::Buy, 1e9)),
                &s
            )
            .is_empty()
        );
    }

    #[test]
    fn liquidation_with_user_shows_label_and_tags() {
        let r = rules("[[rule]]\nname = \"l\"\nkind = \"liquidation\"\nchannels = [\"tg\"]\n");
        let s = store();
        s.set_labels([(addr(7), Arc::from("Fund <A>"))].into_iter().collect());
        s.whales.write().tag(addr(7), Tags::SMART, 0);
        let mut l = liq("ETH", Side::Short, 50_000.0, Exchange::Hyperliquid);
        l.user = Some(addr(7));
        let c = eval_event(&r, &StreamEvent::Liquidation(l), &s);
        assert_eq!(
            c[0].message.lines[1],
            "Wallet 0x0707…0707 (Fund <A>) [smart]"
        );
        assert_eq!(c[0].data["wallet"]["label"], "Fund <A>");
        assert_eq!(c[0].data["wallet"]["tags"][0], "smart");
    }

    #[test]
    fn trade_rules_filter_side_size_and_tags() {
        let r = rules(
            r#"
[[rule]]
name = "whale-buys"
kind = "whale_trade"
channels = ["tg"]
side = "buy"
min_usd = 50_000

[[rule]]
name = "smart-large"
kind = "large_trade"
channels = ["tg"]
tags = ["smart"]
"#,
        );
        let s = store();
        let whale = |t| StreamEvent::WhaleTrade(t);
        assert_eq!(
            names(
                &eval_event(&r, &whale(trade_ev(TradeSide::Buy, 60_000.0)), &s),
                &r
            ),
            ["whale-buys"]
        );
        assert!(eval_event(&r, &whale(trade_ev(TradeSide::Sell, 60_000.0)), &s).is_empty());
        assert!(eval_event(&r, &whale(trade_ev(TradeSide::Buy, 40_000.0)), &s).is_empty());
        let large = StreamEvent::LargeTrade(trade_ev(TradeSide::Sell, 500_000.0));
        assert!(eval_event(&r, &large, &s).is_empty(), "no smart wallet yet");
        s.whales.write().tag(addr(2), Tags::SMART, 0);
        let c = eval_event(&r, &large, &s);
        assert_eq!(names(&c, &r), ["smart-large"]);
        assert_eq!(c[0].subject, "BTC:sell");
        assert_eq!(c[0].message.title, "Large trade: BTC sell $500,000");
        assert_eq!(c[0].message.lines[2], "Seller 0x0202…0202 [smart]");
    }

    fn change(kind: ChangeKind, delta: f64, who: u8) -> PositionChange {
        PositionChange {
            address: addr(who),
            coin: Coin::from("SOL"),
            kind,
            size_before: 0.0,
            size_after: 100.0,
            delta_usd: delta,
            px: 150.0,
            liquidation_px: Some(120.0),
            time: 9,
        }
    }

    #[test]
    fn position_change_filters() {
        let w = addr(3).to_string();
        let r = rules(&format!(
            r#"
[[rule]]
name = "opens"
kind = "position_change"
channels = ["tg"]
kinds = ["opened", "flipped"]
min_usd = 10_000
wallets = ["{w}"]

[[rule]]
name = "whales"
kind = "position_change"
channels = ["tg"]
tags = ["whale"]
"#
        ));
        let s = store();
        let ev = |c| StreamEvent::PositionChange(c);
        let c = eval_event(&r, &ev(change(ChangeKind::Opened, 15_000.0, 3)), &s);
        assert_eq!(names(&c, &r), ["opens"]);
        assert_eq!(c[0].subject, format!("{w}:SOL:opened"));
        assert_eq!(c[0].message.title, "Position opened: SOL long $15,000");
        assert_eq!(c[0].message.lines[1], "Size 0 → 100 long");
        assert_eq!(c[0].message.lines[3], "Liq. price $120.00");
        assert!(eval_event(&r, &ev(change(ChangeKind::Reduced, 15_000.0, 3)), &s).is_empty());
        assert!(eval_event(&r, &ev(change(ChangeKind::Opened, 5_000.0, 3)), &s).is_empty());
        assert!(eval_event(&r, &ev(change(ChangeKind::Opened, 15_000.0, 4)), &s).is_empty());
        s.whales.write().observe(addr(4), 1e6, 0);
        assert_eq!(
            names(
                &eval_event(&r, &ev(change(ChangeKind::Reduced, 1.0, 4)), &s),
                &r
            ),
            ["whales"]
        );
    }

    #[test]
    fn hlp_flip_and_poly_whale() {
        let r = rules(
            r#"
[[rule]]
name = "flip"
kind = "hlp_flip"
channels = ["tg"]

[[rule]]
name = "poly"
kind = "poly_whale"
channels = ["tg"]
min_usd = 10_000
"#,
        );
        let s = store();
        let flip = StreamEvent::HlpFlip(HlpFlip {
            time: 60_000,
            from_delta_usd: -1_234_567.0,
            to_delta_usd: 2_345_678.0,
            btc_px: Some(100_000.0),
            eth_px: None,
        });
        let c = eval_event(&r, &flip, &s);
        assert_eq!(names(&c, &r), ["flip"]);
        assert_eq!(c[0].message.title, "HLP net delta flipped long");
        assert_eq!(
            c[0].message.lines,
            ["Net delta -$1,234,567 → +$2,345,678", "BTC $100,000"]
        );
        let poly = |usd: f64| {
            StreamEvent::PolyWhale(PolyTrade {
                wallet: Arc::from("0xabcdefabcdef0123456789abcdefabcdef012345"),
                name: Some(Arc::from("gambler")),
                market: Arc::from("Will it rain?"),
                slug: Some(Arc::from("rain")),
                outcome: Arc::from("Yes"),
                side: TradeSide::Buy,
                price: 0.62,
                size: usd / 0.62,
                usd,
                time: 3,
                tx: Arc::from("0x1"),
            })
        };
        assert!(eval_event(&r, &poly(9_999.0), &s).is_empty());
        let c = eval_event(&r, &poly(50_000.0), &s);
        assert_eq!(c[0].message.title, "Polymarket whale: $50,000 buy Yes");
        assert_eq!(c[0].message.lines[2], "Trader gambler (0xabcd…2345)");
        assert_eq!(
            c[0].subject,
            "0xabcdefabcdef0123456789abcdefabcdef012345:rain"
        );
    }

    fn position(who: u8, coin: &str, mark: f64, liq: f64, notional: f64) -> Position {
        Position {
            address: addr(who),
            coin: Coin::from(coin),
            side: Side::Long,
            size: notional / mark,
            entry_px: mark,
            mark_px: Some(mark),
            notional,
            unrealized_pnl: 0.0,
            leverage: None,
            liquidation_px: Some(liq),
            updated: 0,
        }
    }

    #[test]
    fn near_liquidation_from_positions() {
        let r = rules(
            r#"
[[rule]]
name = "near"
kind = "near_liquidation"
channels = ["tg"]
max_distance_pct = 3
min_usd = 100_000
tags = ["whale"]
"#,
        );
        let s = store();
        s.upsert_account(AccountSnapshot {
            address: addr(1),
            account_value: 0.0,
            total_notional: 0.0,
            positions: vec![
                position(1, "BTC", 100.0, 98.0, 200_000.0),
                position(1, "ETH", 100.0, 90.0, 200_000.0),
                position(1, "SOL", 100.0, 99.0, 50_000.0),
            ],
            updated: 0,
        });
        assert!(
            eval_periodic(&r, &s, 0).is_empty(),
            "wallet not tagged whale"
        );
        s.whales.write().observe(addr(1), 1e6, 0);
        let c = eval_periodic(&r, &s, 77);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].subject, format!("{}:BTC", addr(1)));
        assert_eq!(c[0].time, 77);
        assert_eq!(c[0].message.title, "Near liquidation: BTC long 2.00% away");
        assert_eq!(c[0].data["distance_pct"], 2.0);
    }

    fn ctx(coin: &str, funding: f64, oi_usd: f64, mark: f64, updated: Millis) -> AssetCtx {
        AssetCtx {
            coin: Coin::from(coin),
            dex: Arc::from(""),
            mark_px: mark,
            mid_px: None,
            oracle_px: mark,
            funding,
            open_interest: oi_usd / mark,
            open_interest_usd: oi_usd,
            day_volume_usd: 0.0,
            prev_day_px: None,
            max_leverage: 10,
            updated,
        }
    }

    #[test]
    fn funding_threshold_and_coins() {
        let r = rules(
            r#"
[[rule]]
name = "fund"
kind = "funding"
channels = ["tg"]
min_abs_hourly = 0.0005
coins = ["ETH", "DOGE"]
"#,
        );
        let s = store();
        s.set_asset_ctxs([
            ctx("BTC", 0.001, 1e9, 100_000.0, 0),
            ctx("ETH", -0.0006, 1e9, 3_000.0, 0),
            ctx("DOGE", 0.0001, 1e9, 0.1, 0),
        ]);
        let c = eval_periodic(&r, &s, 0);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].subject, "ETH");
        assert_eq!(c[0].message.title, "Funding: ETH -0.0600%/h");
        assert_eq!(c[0].message.lines[0], "Annualised -525.6%");
    }

    #[test]
    fn oi_change_window_and_thresholds() {
        let r = rules(
            r#"
[[rule]]
name = "oi"
kind = "oi_change"
channels = ["tg"]
window = "1h"
min_pct = 10
min_oi_usd = 1_000_000
"#,
        );
        let s = store();
        const M: Millis = 60_000;
        s.set_asset_ctxs([
            ctx("BTC", 0.0, 10_000_000.0, 100.0, 0),
            ctx("ETH", 0.0, 10_000_000.0, 100.0, 0),
            ctx("TINY", 0.0, 10_000.0, 1.0, 0),
        ]);
        s.set_asset_ctxs([
            ctx("BTC", 0.0, 12_000_000.0, 105.0, 61 * M),
            ctx("ETH", 0.0, 10_500_000.0, 100.0, 61 * M),
            ctx("TINY", 0.0, 50_000.0, 1.0, 61 * M),
        ]);
        let c = eval_periodic(&r, &s, 61 * M);
        assert_eq!(
            c.len(),
            1,
            "{:?}",
            c.iter().map(|c| &c.subject).collect::<Vec<_>>()
        );
        assert_eq!(c[0].subject, "BTC");
        assert_eq!(c[0].message.title, "OI 1h BTC: +20.0%");
        assert_eq!(
            c[0].message.lines[0],
            "$10,000,000 → $12,000,000 (+$2,000,000)"
        );
        assert_eq!(c[0].message.lines[1], "Price +5.00%");
    }

    #[test]
    fn hlp_sentiment_needs_samples_and_z() {
        let r = rules(
            r#"
[[rule]]
name = "sent"
kind = "hlp_sentiment"
channels = ["tg"]
min_abs_z = 1.5
hours = 2
"#,
        );
        let s = store();
        const M: Millis = 60_000;
        let strat = |notional: f64| HlpStrategy {
            address: addr(9),
            name: None,
            account_value: 1.0,
            positions: vec![Position {
                notional,
                ..position(9, "BTC", 100.0, 50.0, notional)
            }],
            updated: 0,
        };
        assert!(eval_periodic(&r, &s, 0).is_empty(), "no HLP data");
        for i in 0..40_i32 {
            s.upsert_hlp_strategy(strat(1_000.0 + f64::from(i % 2)));
            s.hlp.write().sample(Millis::from(i) * M, None, None);
        }
        s.upsert_hlp_strategy(strat(5_000.0));
        let c = eval_periodic(&r, &s, 40 * M);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].subject, "retail_heavily_short");
        assert!(
            c[0].message
                .title
                .starts_with("HLP sentiment: retail_heavily_short (z +")
        );
    }

    #[test]
    fn long_subjects_are_capped() {
        let s = subject("é".repeat(200));
        assert!(s.len() <= MAX_SUBJECT);
    }
}
