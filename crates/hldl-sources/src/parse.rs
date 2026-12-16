//! Defensive parsers for Hyperliquid payloads plus helpers shared by every
//! source. Upstream numbers arrive as decimal strings or JSON numbers; a
//! record with a missing, unparsable or non-finite required number is skipped,
//! never a panic.
//!
//! Shapes follow <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint>,
//! <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals>
//! and <https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions>,
//! checked against live responses.

use std::{fmt, sync::Arc};

use hldl_core::{
    AccountSnapshot, Address, AssetCtx, Coin, Liquidation, Millis, Position, Side, Trade, TradeSide,
};
use serde::{
    Deserialize, Deserializer,
    de::{self, Visitor},
};
use serde_json::value::RawValue;

use crate::info::UserFill;

/// A number that may be encoded as a JSON string or a JSON number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Num(pub(crate) f64);

impl Num {
    /// The value if it is finite.
    pub(crate) fn finite(self) -> Option<f64> {
        self.0.is_finite().then_some(self.0)
    }
}

impl<'de> Deserialize<'de> for Num {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Num;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a number or a decimal string")
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Num, E> {
                Ok(Num(v))
            }
            #[allow(clippy::cast_precision_loss)]
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Num, E> {
                Ok(Num(v as f64))
            }
            #[allow(clippy::cast_precision_loss)]
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Num, E> {
                Ok(Num(v as f64))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Num, E> {
                v.trim()
                    .parse::<f64>()
                    .map(Num)
                    .map_err(|_| E::custom("invalid decimal string"))
            }
        }
        d.deserialize_any(V)
    }
}

/// An integer that may be encoded as a JSON string or a JSON number
/// (OKX sends millisecond timestamps as strings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Int(pub(crate) i64);

impl<'de> Deserialize<'de> for Int {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Int;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an integer or an integer string")
            }
            fn visit_i64<E: de::Error>(self, v: i64) -> Result<Int, E> {
                Ok(Int(v))
            }
            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Int, E> {
                i64::try_from(v)
                    .map(Int)
                    .map_err(|_| E::custom("integer out of range"))
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Int, E> {
                v.trim()
                    .parse::<i64>()
                    .map(Int)
                    .map_err(|_| E::custom("invalid integer string"))
            }
        }
        d.deserialize_any(V)
    }
}

pub(crate) fn finite(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

pub(crate) fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.0).then_some(v)
}

pub(crate) fn parse_address(s: &str) -> Option<Address> {
    s.parse().ok()
}

/// Unicode format characters (general category Cf): invisible characters
/// and bidirectional overrides that can make one text look like another
/// (for example U+202E reversing an address). Unicode 15.1.
pub(crate) fn is_format_char(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Upstream free text made safe to show: no control or format (Cf)
/// characters, trimmed, at most `max` characters; `None` if nothing is left.
pub(crate) fn clean_text(s: &str, max: usize) -> Option<String> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control() && !is_format_char(*c))
        .collect();
    let t: String = t.trim().chars().take(max).collect();
    let t = t.trim_end();
    (!t.is_empty()).then(|| t.to_owned())
}

/// Coins that belong in the perp mids map. Spot pairs (`@107`, `PURR/USDC`)
/// and outcome tokens (`#114910`) are left out.
pub(crate) fn is_perp_coin(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('@') && !name.starts_with('#') && !name.contains('/')
}

/// Full coin name for a coin of `dex`. HIP-3 universes already carry the
/// `dex:` prefix; add it only if missing.
pub(crate) fn qualified_coin(dex: &str, name: &str) -> String {
    if dex.is_empty() || name.contains(':') {
        name.to_owned()
    } else {
        format!("{dex}:{name}")
    }
}

/// Strict side letters: `B` = bid/buy, `A` = ask/sell. For trades the letter
/// is the aggressing side.
pub(crate) fn trade_side(s: &str) -> Option<TradeSide> {
    match s {
        "B" => Some(TradeSide::Buy),
        "A" => Some(TradeSide::Sell),
        _ => None,
    }
}

// ---------------------------------------------------------------- WebSocket

#[derive(Deserialize)]
pub(crate) struct WsEnvelope<'a> {
    #[serde(borrow)]
    pub(crate) channel: std::borrow::Cow<'a, str>,
    #[serde(borrow, default)]
    pub(crate) data: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WsTrade {
    coin: String,
    side: String,
    px: Num,
    sz: Num,
    #[serde(default)]
    hash: Option<String>,
    time: Millis,
    tid: u64,
    #[serde(default)]
    users: Option<Vec<String>>,
}

/// Parse the `data` of a `trades` message. `users` is `[buyer, seller]`.
/// Returns the trades and the number of skipped records.
pub(crate) fn parse_ws_trades(
    data: &RawValue,
    intern: &mut impl FnMut(&str) -> Coin,
) -> (Vec<Trade>, u64) {
    let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(data.get()) else {
        return (Vec::new(), 1);
    };
    let mut out = Vec::with_capacity(items.len());
    let mut bad = 0;
    for raw in items {
        match serde_json::from_str::<WsTrade>(raw.get())
            .ok()
            .and_then(|t| ws_trade(t, intern))
        {
            Some(t) => out.push(t),
            None => bad += 1,
        }
    }
    (out, bad)
}

fn ws_trade(t: WsTrade, intern: &mut impl FnMut(&str) -> Coin) -> Option<Trade> {
    let side = trade_side(&t.side)?;
    let px = positive(t.px.0)?;
    let sz = positive(t.sz.0)?;
    let notional = finite(px * sz)?;
    if t.coin.is_empty() {
        return None;
    }
    let (buyer, seller) = match t.users.as_deref() {
        Some([b, s]) => (parse_address(b), parse_address(s)),
        _ => (None, None),
    };
    Some(Trade {
        coin: intern(&t.coin),
        side,
        px,
        sz,
        notional,
        time: t.time,
        tid: t.tid,
        hash: t.hash.filter(|h| !h.is_empty()).map(Arc::from),
        buyer,
        seller,
    })
}

#[derive(Deserialize)]
struct WsMids {
    mids: std::collections::HashMap<String, serde_json::Value>,
}

/// Parse the `data` of an `allMids` message into perp mids.
pub(crate) fn parse_ws_mids(data: &RawValue) -> Option<Vec<(String, f64)>> {
    let m: WsMids = serde_json::from_str(data.get()).ok()?;
    Some(perp_mids(m.mids))
}

/// Perp entries with a positive finite price; one bad value skips only itself.
pub(crate) fn perp_mids(
    map: std::collections::HashMap<String, serde_json::Value>,
) -> Vec<(String, f64)> {
    map.into_iter()
        .filter(|(k, _)| is_perp_coin(k))
        .filter_map(|(k, v)| value_f64(&v).and_then(positive).map(|v| (k, v)))
        .collect()
}

/// A JSON number or decimal string as `f64`.
pub(crate) fn value_f64(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

// ---------------------------------------------------------------- REST

/// `allMids` REST response: `{coin: "mid"}`.
pub(crate) fn parse_all_mids(body: &[u8]) -> Option<Vec<(String, f64)>> {
    let m: std::collections::HashMap<String, serde_json::Value> =
        serde_json::from_slice(body).ok()?;
    Some(perp_mids(m))
}

#[derive(Deserialize)]
struct DexEntry {
    name: String,
}

/// `perpDexs`: array whose first element (main dex) is `null`.
pub(crate) fn parse_perp_dexs(body: &[u8]) -> Option<Vec<String>> {
    let v: Vec<Option<&RawValue>> = serde_json::from_slice(body).ok()?;
    Some(
        v.into_iter()
            .flatten()
            .filter_map(|r| serde_json::from_str::<DexEntry>(r.get()).ok())
            .map(|d| d.name)
            .filter(|n| !n.is_empty())
            .collect(),
    )
}

#[derive(Deserialize)]
struct Meta {
    universe: Vec<UniverseEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UniverseEntry {
    name: String,
    #[serde(default)]
    max_leverage: Option<u32>,
    #[serde(default)]
    is_delisted: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCtx {
    funding: Num,
    open_interest: Num,
    oracle_px: Num,
    mark_px: Num,
    #[serde(default)]
    mid_px: Option<Num>,
    day_ntl_vlm: Num,
    /// Optional and informational: a bad value drops only this field.
    #[serde(default)]
    prev_day_px: Option<serde_json::Value>,
}

/// `metaAndAssetCtxs` for one dex. Delisted assets are skipped. Coins of a
/// non-main dex are `dex:TICKER`. Returns `None` if the envelope is malformed.
pub(crate) fn parse_meta_and_ctxs(body: &[u8], dex: &str, now: Millis) -> Option<Vec<AssetCtx>> {
    let (meta, ctxs): (Meta, Vec<&RawValue>) = serde_json::from_slice(body).ok()?;
    let dex_arc: Arc<str> = Arc::from(dex);
    let out = meta
        .universe
        .iter()
        .zip(ctxs)
        .filter(|(u, _)| !u.is_delisted && !u.name.is_empty())
        .filter_map(|(u, raw)| {
            let c: RawCtx = serde_json::from_str(raw.get()).ok()?;
            let mark_px = finite(c.mark_px.0)?;
            let open_interest = finite(c.open_interest.0)?;
            Some(AssetCtx {
                coin: Arc::from(qualified_coin(dex, &u.name)),
                dex: dex_arc.clone(),
                mark_px,
                mid_px: c.mid_px.and_then(Num::finite),
                oracle_px: finite(c.oracle_px.0)?,
                funding: finite(c.funding.0)?,
                open_interest,
                open_interest_usd: finite(open_interest * mark_px)?,
                day_volume_usd: finite(c.day_ntl_vlm.0)?,
                prev_day_px: c
                    .prev_day_px
                    .as_ref()
                    .and_then(value_f64)
                    .and_then(positive),
                max_leverage: u.max_leverage.unwrap_or(0),
                updated: now,
            })
        })
        .collect();
    Some(out)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClearinghouseState<'a> {
    margin_summary: MarginSummary,
    #[serde(borrow)]
    asset_positions: Vec<&'a RawValue>,
    #[serde(default)]
    time: Option<Millis>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarginSummary {
    account_value: Num,
    total_ntl_pos: Num,
}

#[derive(Deserialize)]
struct AssetPosition {
    position: RawPosition,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPosition {
    coin: String,
    szi: Num,
    #[serde(default)]
    entry_px: Option<Num>,
    position_value: Num,
    unrealized_pnl: Num,
    #[serde(default)]
    leverage: Option<RawLeverage>,
    #[serde(default)]
    liquidation_px: Option<Num>,
}

#[derive(Deserialize)]
struct RawLeverage {
    #[serde(default)]
    value: Option<Num>,
}

/// `clearinghouseState` into an [`AccountSnapshot`]. Positive `szi` is long,
/// negative is short, zero is skipped. `liquidationPx: null` stays `None`.
/// `mark_px` is derived as `positionValue / |szi|`.
pub(crate) fn parse_clearinghouse(
    body: &[u8],
    user: Address,
    now: Millis,
) -> Option<AccountSnapshot> {
    let st: ClearinghouseState<'_> = serde_json::from_slice(body).ok()?;
    let updated = st.time.unwrap_or(now);
    let positions = st
        .asset_positions
        .iter()
        .filter_map(|raw| serde_json::from_str::<AssetPosition>(raw.get()).ok())
        .filter_map(|ap| position(ap.position, user, updated))
        .collect();
    Some(AccountSnapshot {
        address: user,
        account_value: finite(st.margin_summary.account_value.0)?,
        total_notional: finite(st.margin_summary.total_ntl_pos.0)?,
        positions,
        updated,
    })
}

fn position(p: RawPosition, user: Address, updated: Millis) -> Option<Position> {
    let szi = finite(p.szi.0)?;
    if szi == 0.0 || p.coin.is_empty() {
        return None;
    }
    let side = if szi > 0.0 { Side::Long } else { Side::Short };
    let size = szi.abs();
    let notional = finite(p.position_value.0)?.abs();
    Some(Position {
        address: user,
        coin: Arc::from(p.coin.as_str()),
        side,
        size,
        entry_px: p.entry_px.and_then(Num::finite)?,
        mark_px: positive(notional / size),
        notional,
        unrealized_pnl: finite(p.unrealized_pnl.0)?,
        leverage: p.leverage.and_then(|l| l.value).and_then(Num::finite),
        liquidation_px: p.liquidation_px.and_then(Num::finite).filter(|v| *v > 0.0),
        updated,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFill {
    coin: String,
    px: Num,
    sz: Num,
    side: String,
    time: Millis,
    #[serde(default)]
    dir: String,
    #[serde(default)]
    closed_pnl: Option<Num>,
    #[serde(default)]
    fee: Option<Num>,
    #[serde(default)]
    start_position: Option<Num>,
    #[serde(default)]
    hash: String,
    tid: u64,
    #[serde(default)]
    crossed: bool,
    #[serde(default)]
    liquidation: Option<RawFillLiquidation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFillLiquidation {
    #[serde(default)]
    liquidated_user: Option<String>,
}

/// A parsed fill plus the liquidation details the public [`UserFill`] omits.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Fill {
    pub(crate) fill: UserFill,
    /// Set when the fill carries a `liquidation` object whose
    /// `liquidatedUser` parsed. `None` inside `Some` = field absent.
    pub(crate) liquidated_user: Option<Option<Address>>,
}

/// `userFills` / `userFillsByTime`. Returns the fills and the item count of
/// the raw array (for post-hoc weight).
pub(crate) fn parse_fills(body: &[u8]) -> Option<(Vec<Fill>, usize)> {
    let items: Vec<&RawValue> = serde_json::from_slice(body).ok()?;
    let n = items.len();
    let fills = items
        .into_iter()
        .filter_map(|r| serde_json::from_str::<RawFill>(r.get()).ok())
        .filter_map(fill)
        .collect();
    Some((fills, n))
}

fn fill(f: RawFill) -> Option<Fill> {
    let side = trade_side(&f.side)?;
    let liquidated_user = f
        .liquidation
        .map(|l| l.liquidated_user.as_deref().and_then(parse_address));
    Some(Fill {
        fill: UserFill {
            coin: f.coin,
            px: positive(f.px.0)?,
            sz: positive(f.sz.0)?,
            side,
            time: f.time,
            dir: f.dir,
            closed_pnl: f.closed_pnl.and_then(Num::finite).unwrap_or(0.0),
            fee: f.fee.and_then(Num::finite).unwrap_or(0.0),
            start_position: f.start_position.and_then(Num::finite).unwrap_or(0.0),
            hash: f.hash,
            tid: f.tid,
            crossed: f.crossed,
            liquidation: liquidated_user.is_some(),
        },
        liquidated_user,
    })
}

/// Side of the liquidated position for a liquidation fill seen in the fills
/// of `owner`. The liquidated account closes (or hands over) its position, so
/// its own trade side is the opposite of its position side; any other owner
/// (book counterparty or the backstop liquidator vault) traded the opposite
/// side of the liquidated account.
pub(crate) fn liquidated_side(owner: Address, liquidated: Address, owner_side: TradeSide) -> Side {
    let liquidated_trade_side = if owner == liquidated {
        owner_side
    } else {
        match owner_side {
            TradeSide::Buy => TradeSide::Sell,
            TradeSide::Sell => TradeSide::Buy,
        }
    };
    match liquidated_trade_side {
        TradeSide::Sell => Side::Long,
        TradeSide::Buy => Side::Short,
    }
}

/// Build a [`Liquidation`] from a fill of `owner` that carries a
/// `liquidation` object. Spot fills (`@N`) are ignored.
pub(crate) fn liquidation_from_fill(
    owner: Address,
    f: &Fill,
    intern: &mut impl FnMut(&str) -> Coin,
) -> Option<Liquidation> {
    let liquidated = f.liquidated_user?.unwrap_or(owner);
    if !is_perp_coin(&f.fill.coin) {
        return None;
    }
    let notional = finite(f.fill.px * f.fill.sz)?;
    Some(Liquidation {
        exchange: hldl_core::Exchange::Hyperliquid,
        coin: intern(&f.fill.coin),
        side: liquidated_side(owner, liquidated, f.fill.side),
        px: f.fill.px,
        sz: f.fill.sz,
        notional,
        time: f.fill.time,
        user: Some(liquidated),
    })
}

/// Number of elements of a top-level JSON array (0 if it is not an array).
pub(crate) fn array_len(body: &[u8]) -> usize {
    serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(body).map_or(0, |v| v.len())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn clean_text_strips_control_and_format_characters() {
        assert_eq!(
            clean_text("\u{202e}evil\u{200b}name\u{2066}\u{feff}\u{7}", 64).as_deref(),
            Some("evilname")
        );
        assert_eq!(clean_text("\u{200f}\u{e0041} ", 64), None);
        assert_eq!(
            clean_text("caf\u{e9} \u{1f600}", 64).as_deref(),
            Some("caf\u{e9} \u{1f600}")
        );
        for c in ['\u{ad}', '\u{61c}', '\u{2069}', '\u{fff9}', '\u{e007f}'] {
            assert!(is_format_char(c), "{c:?}");
        }
        for c in ['a', '\u{e9}', '\u{2070}', '\u{fffc}', '\u{200a}'] {
            assert!(!is_format_char(c), "{c:?}");
        }
    }

    pub(crate) fn plain_intern(s: &str) -> Coin {
        Arc::from(s)
    }

    pub(crate) fn addr(s: &str) -> Address {
        s.parse().expect("valid address")
    }

    #[test]
    fn num_accepts_strings_and_numbers() {
        let v: Vec<Num> = serde_json::from_str(r#"["1.5", 2, -3.25, " 4 ", 1e3]"#).expect("parse");
        assert_eq!(
            v,
            vec![Num(1.5), Num(2.0), Num(-3.25), Num(4.0), Num(1000.0)]
        );
        assert!(serde_json::from_str::<Num>(r#""abc""#).is_err());
        assert!(serde_json::from_str::<Num>("null").is_err());
        assert_eq!(
            serde_json::from_str::<Num>(r#""NaN""#)
                .expect("nan")
                .finite(),
            None
        );
        assert_eq!(
            serde_json::from_str::<Num>(r#""inf""#)
                .expect("inf")
                .finite(),
            None
        );
        let i: Vec<Int> = serde_json::from_str(r#"["1692266434010", 5]"#).expect("ints");
        assert_eq!(i, vec![Int(1_692_266_434_010), Int(5)]);
    }

    #[test]
    fn perp_coin_filter() {
        assert!(is_perp_coin("BTC"));
        assert!(is_perp_coin("xyz:TSLA"));
        assert!(!is_perp_coin("@107"));
        assert!(!is_perp_coin("PURR/USDC"));
        assert!(!is_perp_coin("#114910"));
        assert!(!is_perp_coin(""));
        assert_eq!(qualified_coin("", "BTC"), "BTC");
        assert_eq!(qualified_coin("xyz", "xyz:TSLA"), "xyz:TSLA");
        assert_eq!(qualified_coin("xyz", "TSLA"), "xyz:TSLA");
    }

    // From the WsTrade docs, values from a live `recentTrades` sample.
    const WS_TRADES: &str = r#"{"channel":"trades","data":[
        {"coin":"BTC","side":"B","px":"43824.0","sz":"0.5","time":1797414187424,
         "hash":"0x0dea1e76a194696a0f63044b14ec8302028a005c3c97883cb1b2c9c960984354",
         "tid":764009758440488,
         "users":["0xdc1a74c1bc64032ce9c347171268ac497f3d19ff","0xc926ddba8b7617dbc65712f20cf8e1b58b8598d3"]},
        {"coin":"xyz:TSLA","side":"A","px":"400.5","sz":"10","time":1797414186765,"hash":"0x00","tid":7,"users":["0xdc1a74c1bc64032ce9c347171268ac497f3d19ff","bad"]},
        {"coin":"BTC","side":"X","px":"1","sz":"1","time":1,"hash":"","tid":1,"users":[]},
        {"coin":"BTC","side":"B","px":"NaN","sz":"1","time":1,"hash":"","tid":1},
        {"coin":"BTC","side":"B","px":"1","sz":"0","time":1,"hash":"","tid":1},
        {"unexpected":true}
    ]}"#;

    #[test]
    fn ws_trades_map_buyer_seller_and_aggressor() {
        let env: WsEnvelope<'_> = serde_json::from_str(WS_TRADES).expect("envelope");
        assert_eq!(env.channel, "trades");
        let (trades, bad) = parse_ws_trades(env.data.expect("data"), &mut plain_intern);
        assert_eq!(bad, 4);
        assert_eq!(trades.len(), 2);
        let t = &trades[0];
        assert_eq!(&*t.coin, "BTC");
        assert_eq!(t.side, TradeSide::Buy);
        assert!((t.notional - 21_912.0).abs() < 1e-9);
        assert_eq!(
            t.buyer,
            Some(addr("0xdc1a74c1bc64032ce9c347171268ac497f3d19ff"))
        );
        assert_eq!(
            t.seller,
            Some(addr("0xc926ddba8b7617dbc65712f20cf8e1b58b8598d3"))
        );
        assert_eq!(t.tid, 764_009_758_440_488);
        assert!(t.hash.is_some());
        let t = &trades[1];
        assert_eq!(&*t.coin, "xyz:TSLA");
        assert_eq!(t.side, TradeSide::Sell);
        assert_eq!(t.seller, None);
        assert!(t.buyer.is_some());
    }

    #[test]
    fn ws_trades_garbage_is_counted_not_fatal() {
        let raw: &RawValue = serde_json::from_str(r#"{"not":"an array"}"#).expect("raw");
        let (t, bad) = parse_ws_trades(raw, &mut plain_intern);
        assert!(t.is_empty());
        assert_eq!(bad, 1);
    }

    #[test]
    fn ws_mids_keep_perps_only() {
        let msg = r##"{"channel":"allMids","data":{"mids":{"BTC":"43827.5","@1":"0.5","PURR/USDC":"0.2","#114910":"0.5","xyz:AAPL":"329.3","ETH":"bad","SOL":"-1"}}}"##;
        let env: WsEnvelope<'_> = serde_json::from_str(msg).expect("env");
        let mut mids = parse_ws_mids(env.data.expect("data")).expect("mids");
        mids.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            mids,
            vec![("BTC".to_owned(), 43_827.5), ("xyz:AAPL".to_owned(), 329.3)]
        );
        let rest = parse_all_mids(br#"{"APE":"4.33245","@107":"1.0"}"#).expect("rest");
        assert_eq!(rest, vec![("APE".to_owned(), 4.332_45)]);
        assert!(parse_all_mids(b"[1,2]").is_none());
    }

    #[test]
    fn perp_dexs_skip_null_main_dex() {
        let body = br#"[null,{"name":"xyz","fullName":"XYZ","deployer":"0x88806a71d74ad0a510b350545c9ae490912f0888"},{"name":"flx"},{"bad":1}]"#;
        assert_eq!(parse_perp_dexs(body).expect("dexs"), vec!["xyz", "flx"]);
        assert!(parse_perp_dexs(b"{}").is_none());
    }

    // Shape from the perpetuals docs; values from live main and xyz responses.
    const META_MAIN: &str = r#"[{"universe":[
        {"szDecimals":5,"name":"BTC","maxLeverage":40,"marginTableId":56},
        {"szDecimals":2,"name":"OLD","maxLeverage":3,"isDelisted":true},
        {"szDecimals":2,"name":"ETH","maxLeverage":25},
        {"szDecimals":2,"name":"BAD","maxLeverage":25}
    ],"marginTables":[],"collateralToken":0},[
        {"funding":"0.0000046051","openInterest":"44333.32406","prevDayPx":"44725.0","dayNtlVlm":"3559175568.2387270927","premium":"-0.0005928764","oraclePx":"43854.0","markPx":"43828.0","midPx":"43827.5","impactPxs":["43822.1","43828.0"],"dayBaseVlm":"79187.11739"},
        {"funding":"0.0","openInterest":"0.0","prevDayPx":"1","dayNtlVlm":"0.0","premium":null,"oraclePx":"1","markPx":"1","midPx":null,"impactPxs":null},
        {"funding":"0.0000125","openInterest":"100","prevDayPx":"2000","dayNtlVlm":"1000","premium":null,"oraclePx":"2001","markPx":"2000","midPx":null,"impactPxs":null},
        {"funding":"x","openInterest":"1","dayNtlVlm":"1","oraclePx":"1","markPx":"1"}
    ]]"#;

    #[test]
    fn meta_and_ctxs_main_dex() {
        let ctxs = parse_meta_and_ctxs(META_MAIN.as_bytes(), "", 42).expect("parse");
        assert_eq!(ctxs.len(), 2);
        let btc = &ctxs[0];
        assert_eq!(&*btc.coin, "BTC");
        assert_eq!(&*btc.dex, "");
        assert_eq!(btc.max_leverage, 40);
        assert_eq!(btc.mid_px, Some(43_827.5));
        assert!((btc.open_interest_usd - 44_333.324_06 * 43_828.0).abs() < 1e-3);
        assert_eq!(btc.updated, 42);
        assert_eq!(btc.prev_day_px, Some(44_725.0));
        let eth = &ctxs[1];
        assert_eq!(&*eth.coin, "ETH");
        assert_eq!(eth.mid_px, None);
        assert_eq!(eth.prev_day_px, Some(2_000.0));
    }

    #[test]
    fn prev_day_px_absent_null_or_bad_is_none() {
        let body = r#"[{"universe":[{"name":"A"},{"name":"B"},{"name":"C"},{"name":"D"}]},[
            {"funding":"0","openInterest":"1","dayNtlVlm":"1","oraclePx":"1","markPx":"1"},
            {"funding":"0","openInterest":"1","dayNtlVlm":"1","oraclePx":"1","markPx":"1","prevDayPx":null},
            {"funding":"0","openInterest":"1","dayNtlVlm":"1","oraclePx":"1","markPx":"1","prevDayPx":"0.0"},
            {"funding":"0","openInterest":"1","dayNtlVlm":"1","oraclePx":"1","markPx":"1","prevDayPx":"x"}
        ]]"#;
        let ctxs = parse_meta_and_ctxs(body.as_bytes(), "", 1).expect("parse");
        assert_eq!(ctxs.len(), 4);
        assert!(ctxs.iter().all(|c| c.prev_day_px.is_none()));
    }

    #[test]
    fn meta_and_ctxs_hip3_naming() {
        let body = r#"[{"universe":[{"szDecimals":4,"name":"xyz:XYZ100","maxLeverage":30},{"szDecimals":2,"name":"TSLA","maxLeverage":10}]},[
            {"funding":"0.00000625","openInterest":"16691.8542","prevDayPx":"26097.0","dayNtlVlm":"480583514.77","premium":"-0.000125072","oraclePx":"26025.0","markPx":"26023.0","midPx":"26021.5","impactPxs":["26021.0","26022.49"],"dayBaseVlm":"18531.3757"},
            {"funding":"0","openInterest":"1","dayNtlVlm":"1","oraclePx":"400","markPx":"400","midPx":"400"}
        ]]"#;
        let ctxs = parse_meta_and_ctxs(body.as_bytes(), "xyz", 1).expect("parse");
        let names: Vec<&str> = ctxs.iter().map(|c| &*c.coin).collect();
        assert_eq!(names, vec!["xyz:XYZ100", "xyz:TSLA"]);
        assert!(ctxs.iter().all(|c| &*c.dex == "xyz"));
        assert!(parse_meta_and_ctxs(b"[]", "", 0).is_none());
    }

    // Shape from the clearinghouseState docs.
    const CLEARINGHOUSE: &str = r#"{
      "assetPositions":[
        {"position":{"coin":"ETH","cumFunding":{"allTime":"514.085417","sinceChange":"0.0","sinceOpen":"0.0"},
          "entryPx":"2986.3","leverage":{"rawUsd":"-95.059824","type":"isolated","value":20},
          "liquidationPx":"2866.26936529","marginUsed":"4.967826","maxLeverage":50,"positionValue":"100.02765",
          "returnOnEquity":"-0.0026789","szi":"0.0335","unrealizedPnl":"-0.0134"},"type":"oneWay"},
        {"position":{"coin":"BTC","entryPx":"44000.0","leverage":{"type":"cross","value":5},
          "liquidationPx":null,"marginUsed":"1000","maxLeverage":40,"positionValue":"87656.0",
          "returnOnEquity":"0.1","szi":"-2.0","unrealizedPnl":"344.0"},"type":"oneWay"},
        {"position":{"coin":"SOL","entryPx":"100","leverage":{"type":"cross","value":5},"liquidationPx":"1","positionValue":"0","szi":"0.0","unrealizedPnl":"0"},"type":"oneWay"},
        {"position":{"coin":"DOGE","szi":"abc"},"type":"oneWay"}
      ],
      "crossMaintenanceMarginUsed":"0.0",
      "crossMarginSummary":{"accountValue":"13104.514502","totalMarginUsed":"0.0","totalNtlPos":"0.0","totalRawUsd":"13104.514502"},
      "marginSummary":{"accountValue":"13109.482328","totalMarginUsed":"4.967826","totalNtlPos":"87756.02765","totalRawUsd":"13009.454504"},
      "time":1708622398623,
      "withdrawable":"13104.514502"
    }"#;

    #[test]
    fn clearinghouse_signs_and_null_liquidation() {
        let user = addr("0x010461c14e146ac35fe42271bdc1134ee31c703a");
        let s = parse_clearinghouse(CLEARINGHOUSE.as_bytes(), user, 5).expect("parse");
        assert_eq!(s.address, user);
        assert_eq!(s.updated, 1_708_622_398_623);
        assert!((s.account_value - 13_109.482_328).abs() < 1e-9);
        assert!((s.total_notional - 87_756.027_65).abs() < 1e-9);
        assert_eq!(s.positions.len(), 2);
        let eth = &s.positions[0];
        assert_eq!(eth.side, Side::Long);
        assert!((eth.size - 0.0335).abs() < 1e-12);
        assert_eq!(eth.leverage, Some(20.0));
        assert_eq!(eth.liquidation_px, Some(2_866.269_365_29));
        let mark = eth.mark_px.expect("mark");
        assert!((mark - 100.027_65 / 0.0335).abs() < 1e-9);
        let btc = &s.positions[1];
        assert_eq!(btc.side, Side::Short);
        assert!((btc.size - 2.0).abs() < 1e-12);
        assert_eq!(btc.liquidation_px, None);
        assert!((btc.notional - 87_656.0).abs() < 1e-9);
        assert!(parse_clearinghouse(b"null", user, 0).is_none());
    }

    // Live userFillsByTime samples (shape matches the WsFill docs).
    pub(crate) const FILLS: &str = r#"[
      {"coin":"INIT","px":"0.16472","sz":"751.0","side":"A","time":1797391814296,"startPosition":"-319628.0","dir":"Open Short","closedPnl":"0.0","hash":"0xf4af","oid":636030871311,"crossed":false,"fee":"0.0","tid":669939800983966,
       "liquidation":{"liquidatedUser":"0x1c6c962091d1cbb57142742ce4ffeb9a867792cc","markPx":"0.16443","method":"market"},"feeToken":"USDC","twapId":null},
      {"coin":"IMX","px":"0.08023","sz":"179.4","side":"A","time":1797379215672,"startPosition":"0.0","dir":"Liquidated Isolated Short","closedPnl":"0.0","hash":"0xec98","oid":635873472684,"crossed":true,"fee":"0.0","tid":784278908801575,
       "liquidation":{"liquidatedUser":"0x0bdd0b4ff652937122c55c20b83d3587a63cf723","markPx":"0.07597","method":"backstop"},"feeToken":"USDC","twapId":null},
      {"coin":"AVAX","px":"18.435","sz":"93.53","side":"B","time":1681222254710,"startPosition":"26.86","dir":"Open Long","closedPnl":"0.0","hash":"0xa166","oid":90542681,"crossed":false,"fee":"0.01","tid":118906512037719,"feeToken":"USDC"},
      {"coin":"ETH","px":"2000","sz":"1","side":"A","time":1,"dir":"Close Long","closedPnl":"-50","hash":"0x1","tid":2,"crossed":true,"fee":"0.5",
       "liquidation":{"markPx":"1990","method":"market"}},
      {"coin":"BAD","px":"x","sz":"1","side":"A","time":1,"tid":3}
    ]"#;

    #[test]
    fn fills_parse_liquidation_flag() {
        let (fills, n) = parse_fills(FILLS.as_bytes()).expect("parse");
        assert_eq!(n, 5);
        assert_eq!(fills.len(), 4);
        assert!(fills[0].fill.liquidation);
        assert_eq!(
            fills[0].liquidated_user,
            Some(Some(addr("0x1c6c962091d1cbb57142742ce4ffeb9a867792cc")))
        );
        assert_eq!(fills[0].fill.side, TradeSide::Sell);
        assert!((fills[0].fill.start_position + 319_628.0).abs() < 1e-9);
        assert!(!fills[2].fill.liquidation);
        assert_eq!(fills[2].liquidated_user, None);
        assert!((fills[2].fill.fee - 0.01).abs() < 1e-12);
        assert!(fills[3].fill.liquidation);
        assert_eq!(fills[3].liquidated_user, Some(None));
    }

    #[test]
    fn liquidation_side_mapping() {
        let me = addr("0x0000000000000000000000000000000000000001");
        let other = addr("0x0000000000000000000000000000000000000002");
        // Own fill: selling closes a long, buying closes a short.
        assert_eq!(liquidated_side(me, me, TradeSide::Sell), Side::Long);
        assert_eq!(liquidated_side(me, me, TradeSide::Buy), Side::Short);
        // Counterparty fill: the counterparty sold, so the liquidated account bought.
        assert_eq!(liquidated_side(me, other, TradeSide::Sell), Side::Short);
        assert_eq!(liquidated_side(me, other, TradeSide::Buy), Side::Long);
    }

    #[test]
    fn liquidations_from_vault_and_own_fills() {
        let vault = addr("0x2ed5c4484ea3ff8b57d5f2fb152a40d9f2b68308");
        let (fills, _) = parse_fills(FILLS.as_bytes()).expect("parse");
        // Backstop: the vault took the liquidated short (vault side A).
        let l = liquidation_from_fill(vault, &fills[1], &mut plain_intern).expect("liq");
        assert_eq!(l.side, Side::Short);
        assert_eq!(
            l.user,
            Some(addr("0x0bdd0b4ff652937122c55c20b83d3587a63cf723"))
        );
        assert_eq!(l.exchange, hldl_core::Exchange::Hyperliquid);
        assert!((l.notional - 0.080_23 * 179.4).abs() < 1e-9);
        // Not a liquidation fill.
        assert!(liquidation_from_fill(vault, &fills[2], &mut plain_intern).is_none());
        // Own fill without liquidatedUser: the owner is the liquidated account.
        let me = addr("0x0000000000000000000000000000000000000009");
        let l = liquidation_from_fill(me, &fills[3], &mut plain_intern).expect("own");
        assert_eq!(l.side, Side::Long);
        assert_eq!(l.user, Some(me));
    }

    #[test]
    fn array_len_counts_items() {
        assert_eq!(array_len(b"[1,{\"a\":2},[3]]"), 3);
        assert_eq!(array_len(b"{}"), 0);
    }
}
