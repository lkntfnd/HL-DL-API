//! Input validation. Every path and query value is checked here before a
//! handler touches the store, the cache or the upstream.

use std::sync::Arc;

use axum::{
    extract::{FromRequestParts, Path, Query},
    http::request::Parts,
};
use hldl_core::{Address, Coin, Millis, Store, Window};
use serde::de::DeserializeOwned;

use crate::error::{ApiError, ApiResult};

const MIN: Millis = 60_000;
const HOUR: Millis = 60 * MIN;
const DAY: Millis = 24 * HOUR;

/// Query extractor whose rejection is a JSON 400.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApiQuery<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiQuery<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Query::<T>::try_from_uri(&parts.uri)
            .map(|Query(v)| Self(v))
            .map_err(|_| ApiError::bad_request("invalid_query", "invalid query parameters"))
    }
}

/// Path extractor whose rejection is a JSON 400.
#[derive(Debug, Clone, Copy, Default)]
pub struct ApiPath<T>(pub T);

impl<T, S> FromRequestParts<S> for ApiPath<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        Path::<T>::from_request_parts(parts, state)
            .await
            .map(|Path(v)| Self(v))
            .map_err(|_| ApiError::bad_request("invalid_path", "invalid path parameter"))
    }
}

/// `Some(s)` only for a non-empty, non-blank string.
#[must_use]
pub fn non_empty(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|s| !s.is_empty())
}

pub fn address(s: &str) -> ApiResult<Address> {
    s.parse().map_err(|_| {
        ApiError::bad_request(
            "invalid_address",
            "address must be 0x followed by 40 hex characters",
        )
    })
}

fn allowed_list(allowed: &[Window]) -> String {
    allowed
        .iter()
        .map(|w| w.label())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Parses a window label and checks it against the endpoint's set.
pub fn window(s: &str, allowed: &[Window]) -> ApiResult<Window> {
    let w: Window = s.parse().map_err(|_| {
        ApiError::bad_request(
            "invalid_window",
            format!("invalid window; allowed: {}", allowed_list(allowed)),
        )
    })?;
    if allowed.contains(&w) {
        Ok(w)
    } else {
        Err(ApiError::bad_request(
            "window_not_allowed",
            format!(
                "window not offered on this endpoint; allowed: {}",
                allowed_list(allowed)
            ),
        ))
    }
}

/// Parses a `{window}.json` path segment.
pub fn window_file(segment: &str, allowed: &[Window]) -> ApiResult<Window> {
    let label = segment
        .strip_suffix(".json")
        .ok_or_else(|| ApiError::not_found("not_found", "no such endpoint"))?;
    window(label, allowed)
}

fn alnum_1_20(s: &str) -> bool {
    (1..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// `^[A-Za-z0-9]{1,20}(:[A-Za-z0-9]{1,20})?$`
#[must_use]
pub fn coin_syntax_ok(s: &str) -> bool {
    match s.split_once(':') {
        Some((dex, ticker)) => alnum_1_20(dex) && alnum_1_20(ticker),
        None => alnum_1_20(s),
    }
}

/// Upper-cases the ticker and lower-cases a dex prefix: `xyz:TSLA`, `BTC`.
fn canonical_case(s: &str) -> String {
    match s.split_once(':') {
        Some((dex, ticker)) => format!(
            "{}:{}",
            dex.to_ascii_lowercase(),
            ticker.to_ascii_uppercase()
        ),
        None => s.to_ascii_uppercase(),
    }
}

/// Validates a coin and returns the store's interned symbol. Unknown coins
/// are 404 so arbitrary strings never reach the upstream or a cache key.
pub fn coin(store: &Store, raw: &str) -> ApiResult<Coin> {
    if !coin_syntax_ok(raw) {
        return Err(ApiError::bad_request(
            "invalid_coin",
            "coin must be 1-20 letters or digits, optionally prefixed by a dex and ':'",
        ));
    }
    let alt = canonical_case(raw);
    let candidates = [raw, alt.as_str()];
    {
        let mids = store.mids.read();
        for c in candidates {
            if let Some((k, _)) = mids.get_key_value(c) {
                return Ok(Arc::clone(k));
            }
        }
    }
    {
        let ctxs = store.asset_ctxs.read();
        for c in candidates {
            if let Some((k, _)) = ctxs.get_key_value(c) {
                return Ok(Arc::clone(k));
            }
        }
    }
    Err(ApiError::not_found("unknown_coin", "unknown coin"))
}

/// Optional coin filter: empty means none.
pub fn coin_opt(store: &Store, raw: Option<&str>) -> ApiResult<Option<Coin>> {
    non_empty(raw).map(|c| coin(store, c)).transpose()
}

/// Validates a perp dex name. Empty means the main dex. A named dex must be
/// known to the store.
pub fn dex(store: &Store, raw: Option<&str>) -> ApiResult<String> {
    let Some(name) = non_empty(raw) else {
        return Ok(String::new());
    };
    if !alnum_1_20(name) {
        return Err(ApiError::bad_request(
            "invalid_dex",
            "dex must be 1-20 letters or digits",
        ));
    }
    let name = name.to_ascii_lowercase();
    // One lock at a time.
    let in_ctxs = store.asset_ctxs.read().values().any(|c| *c.dex == *name);
    let known = in_ctxs || {
        let prefix = format!("{name}:");
        store.mids.read().keys().any(|k| k.starts_with(&prefix))
    };
    if known {
        Ok(name)
    } else {
        Err(ApiError::not_found("unknown_dex", "unknown dex"))
    }
}

/// Clamps `limit` into `1..=max`; `None` gives `default`.
#[must_use]
pub fn limit(v: Option<i64>, default: usize, max: usize) -> usize {
    match v {
        None => default.min(max),
        Some(n) => usize::try_from(n.max(1)).unwrap_or(max).min(max),
    }
}

/// A finite, non-negative USD amount; `None` gives `default`.
pub fn usd(name: &'static str, v: Option<f64>, default: f64) -> ApiResult<f64> {
    match v {
        None => Ok(default),
        Some(x) if x.is_finite() => Ok(x.max(0.0)),
        Some(_) => Err(ApiError::bad_request(
            "invalid_param",
            format!("{name} must be a finite number"),
        )),
    }
}

/// A finite percentage clamped into `(0, max]`.
pub fn pct(name: &'static str, v: Option<f64>, default: f64, max: f64) -> ApiResult<f64> {
    match v {
        None => Ok(default),
        Some(x) if x.is_finite() => Ok(x.clamp(0.0, max)),
        Some(_) => Err(ApiError::bad_request(
            "invalid_param",
            format!("{name} must be a finite number"),
        )),
    }
}

/// Longest look-back for fills and flow via `minutes` (3 days).
pub const MAX_MINUTES: i64 = 4_320;
/// Oldest accepted `since_ms`, relative to now.
pub const MAX_SINCE_AGE_MS: Millis = 30 * DAY;

/// Resolves the window start from `minutes` (clamped to 1..=4320) and
/// `since_ms` (clamped to the last 30 days). When both are given the later
/// start wins.
#[must_use]
pub fn since(minutes: Option<i64>, since_ms: Option<i64>, now: Millis) -> Option<Millis> {
    let from_minutes = minutes.map(|m| now - m.clamp(1, MAX_MINUTES) * MIN);
    let from_since = since_ms.map(|s| s.clamp(now - MAX_SINCE_AGE_MS, now));
    match (from_minutes, from_since) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// Candle intervals accepted by Hyperliquid, with their length.
pub const CANDLE_INTERVALS: &[(&str, Millis)] = &[
    ("1m", MIN),
    ("3m", 3 * MIN),
    ("5m", 5 * MIN),
    ("15m", 15 * MIN),
    ("30m", 30 * MIN),
    ("1h", HOUR),
    ("2h", 2 * HOUR),
    ("4h", 4 * HOUR),
    ("8h", 8 * HOUR),
    ("12h", 12 * HOUR),
    ("1d", DAY),
    ("3d", 3 * DAY),
    ("1w", 7 * DAY),
    ("1M", 30 * DAY),
];

pub fn interval(s: &str) -> ApiResult<(&'static str, Millis)> {
    CANDLE_INTERVALS
        .iter()
        .find(|(label, _)| *label == s)
        .copied()
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_interval",
                "interval must be one of 1m 3m 5m 15m 30m 1h 2h 4h 8h 12h 1d 3d 1w 1M",
            )
        })
}

/// Most candles one request may cover.
pub const MAX_CANDLES: Millis = 5_000;

/// Resolves a candle time range. Defaults to the last 24 h. The start is
/// rounded down and the end up to the interval boundary, so requests that
/// differ only inside one candle share a cache entry and an upstream call.
/// The start is then moved forward so the range covers at most 5000 candles.
pub fn candle_range(
    start: Option<i64>,
    end: Option<i64>,
    interval_ms: Millis,
    now: Millis,
) -> ApiResult<(Millis, Millis)> {
    let bad = || {
        ApiError::bad_request(
            "invalid_time_range",
            "start_time and end_time must be epoch milliseconds with start_time < end_time",
        )
    };
    let latest = now + DAY;
    let end = match end {
        Some(e) if (0..=latest).contains(&e) => e,
        Some(_) => return Err(bad()),
        None => now,
    };
    let start = match start {
        Some(s) if (0..=latest).contains(&s) => s,
        Some(_) => return Err(bad()),
        None => end - DAY,
    };
    if start >= end {
        return Err(bad());
    }
    let step = interval_ms.max(1);
    let start = start - start.rem_euclid(step);
    let end = end.saturating_add((step - end.rem_euclid(step)) % step);
    let span = MAX_CANDLES.saturating_mul(step);
    Ok((start.max(end.saturating_sub(span)), end))
}

/// Most coins one list parameter (`symbols`, `coins`) may name.
pub const MAX_SYMBOLS: usize = 20;

/// A comma-separated list of known coins, de-duplicated in order. Empty or
/// absent gives `None`.
pub fn coin_list(store: &Store, raw: Option<&str>, max: usize) -> ApiResult<Option<Vec<Coin>>> {
    let Some(raw) = non_empty(raw) else {
        return Ok(None);
    };
    let parts: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .take(max + 1)
        .collect();
    if parts.len() > max {
        return Err(ApiError::bad_request(
            "invalid_param",
            format!("at most {max} coins per request"),
        ));
    }
    let mut out: Vec<Coin> = Vec::with_capacity(parts.len());
    for p in parts {
        let c = coin(store, p)?;
        if !out.contains(&c) {
            out.push(c);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// An integer in `min..=max`; `None` gives `default`. Out of range is a 400.
pub fn int_in(
    name: &'static str,
    v: Option<i64>,
    default: u32,
    min: u32,
    max: u32,
) -> ApiResult<u32> {
    let Some(v) = v else {
        return Ok(default);
    };
    u32::try_from(v)
        .ok()
        .filter(|n| (min..=max).contains(n))
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_param",
                format!("{name} must be an integer between {min} and {max}"),
            )
        })
}

/// A finite number in `[min, max]`; `None` gives `default`. Out of range is a 400.
pub fn float_in(
    name: &'static str,
    v: Option<f64>,
    default: f64,
    min: f64,
    max: f64,
) -> ApiResult<f64> {
    let Some(v) = v else {
        return Ok(default);
    };
    if v.is_finite() && (min..=max).contains(&v) {
        Ok(v)
    } else {
        Err(ApiError::bad_request(
            "invalid_param",
            format!("{name} must be a number between {min} and {max}"),
        ))
    }
}

/// One of a fixed set of names; empty or absent gives `default`.
pub fn one_of<T: Copy>(
    name: &'static str,
    raw: Option<&str>,
    default: T,
    options: &[(&'static str, T)],
) -> ApiResult<T> {
    let Some(raw) = non_empty(raw) else {
        return Ok(default);
    };
    options
        .iter()
        .find(|(label, _)| label.eq_ignore_ascii_case(raw))
        .map(|(_, v)| *v)
        .ok_or_else(|| {
            let names: Vec<&str> = options.iter().map(|(l, _)| *l).collect();
            ApiError::bad_request(
                "invalid_param",
                format!("{name} must be one of: {}", names.join(", ")),
            )
        })
}

/// Which markets a position view covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Market {
    All,
    /// Main-dex perps.
    Crypto,
    /// HIP-3 perps (`dex:TICKER`).
    Hip3,
}

impl Market {
    pub const OPTIONS: &'static [(&'static str, Market)] = &[
        ("all", Self::All),
        ("crypto", Self::Crypto),
        ("hip3", Self::Hip3),
    ];

    #[must_use]
    pub fn matches(self, coin: &str) -> bool {
        match self {
            Self::All => true,
            Self::Crypto => !coin.contains(':'),
            Self::Hip3 => coin.contains(':'),
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Crypto => "crypto",
            Self::Hip3 => "hip3",
        }
    }
}

pub fn market(raw: Option<&str>) -> ApiResult<Market> {
    one_of("market", raw, Market::All, Market::OPTIONS)
}

/// Bar intervals with their length in minutes.
pub const BAR_INTERVALS: &[(&str, u32)] = &[
    ("1m", 1),
    ("5m", 5),
    ("15m", 15),
    ("1h", 60),
    ("4h", 240),
    ("1d", 1_440),
];

pub fn bar_interval(s: &str) -> ApiResult<(&'static str, u32)> {
    BAR_INTERVALS
        .iter()
        .find(|(label, _)| *label == s)
        .copied()
        .ok_or_else(|| {
            ApiError::bad_request(
                "invalid_interval",
                "interval must be one of 1m 5m 15m 1h 4h 1d",
            )
        })
}

/// Longest `/api/funding/history` range.
pub const MAX_FUNDING_RANGE_MS: Millis = 30 * DAY;

/// Resolves a funding-history range: default the last 7 days, start rounded
/// down and end up to the hour, at most 30 days.
pub fn funding_range(
    start: Option<i64>,
    end: Option<i64>,
    now: Millis,
) -> ApiResult<(Millis, Millis)> {
    let bad = || {
        ApiError::bad_request(
            "invalid_time_range",
            "start_time and end_time must be epoch milliseconds with start_time < end_time",
        )
    };
    let latest = now + DAY;
    let end = match end {
        Some(e) if (0..=latest).contains(&e) => e,
        Some(_) => return Err(bad()),
        None => now,
    };
    let start = match start {
        Some(s) if (0..=latest).contains(&s) => s,
        Some(_) => return Err(bad()),
        None => end - 7 * DAY,
    };
    if start >= end {
        return Err(bad());
    }
    let start = start - start.rem_euclid(HOUR);
    let end = end.saturating_add((HOUR - end.rem_euclid(HOUR)) % HOUR);
    if end - start > MAX_FUNDING_RANGE_MS {
        return Err(ApiError::bad_request(
            "time_range_too_large",
            "the range from start_time to end_time may cover at most 30 days",
        ));
    }
    Ok((start, end))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn coin_syntax() {
        for ok in ["BTC", "kPEPE", "xyz:TSLA", "A", "a1234567890123456789"] {
            assert!(coin_syntax_ok(ok), "{ok}");
        }
        for bad in [
            "",
            ":",
            "BTC:",
            ":BTC",
            "a:b:c",
            "BTC-USD",
            "@107",
            "PURR/USDC",
            "a12345678901234567890",
            "B TC",
        ] {
            assert!(!coin_syntax_ok(bad), "{bad}");
        }
    }

    #[test]
    fn windows_by_endpoint() {
        assert_eq!(window("1h", Window::LIQUIDATIONS).unwrap(), Window::H1);
        assert_eq!(
            window("2h", Window::LIQUIDATIONS).unwrap_err().code,
            "window_not_allowed"
        );
        assert_eq!(
            window("bogus", Window::IMBALANCE).unwrap_err().code,
            "invalid_window"
        );
        assert_eq!(
            window_file("4h.json", Window::LIQUIDATIONS).unwrap(),
            Window::H4
        );
        assert_eq!(
            window_file("4h", Window::LIQUIDATIONS).unwrap_err().code,
            "not_found"
        );
    }

    #[test]
    fn limits_clamp() {
        assert_eq!(limit(None, 500, 5000), 500);
        assert_eq!(limit(Some(0), 500, 5000), 1);
        assert_eq!(limit(Some(-7), 500, 5000), 1);
        assert_eq!(limit(Some(9_999_999), 500, 5000), 5000);
        assert_eq!(limit(Some(42), 500, 5000), 42);
    }

    #[test]
    fn since_resolution() {
        let now = 100 * DAY;
        assert_eq!(since(None, None, now), None);
        assert_eq!(since(Some(10), None, now), Some(now - 10 * MIN));
        assert_eq!(since(Some(0), None, now), Some(now - MIN));
        assert_eq!(
            since(Some(99_999), None, now),
            Some(now - MAX_MINUTES * MIN)
        );
        assert_eq!(since(None, Some(0), now), Some(now - MAX_SINCE_AGE_MS));
        assert_eq!(since(None, Some(now + 5), now), Some(now));
        assert_eq!(
            since(Some(60), Some(now - 10 * MIN), now),
            Some(now - 10 * MIN)
        );
        assert_eq!(since(Some(10), Some(now - HOUR), now), Some(now - 10 * MIN));
    }

    #[test]
    fn candle_ranges() {
        let now = 1_000 * DAY + 12_345;
        let (s, e) = candle_range(None, None, HOUR, now).unwrap();
        assert_eq!((s % HOUR, e % HOUR), (0, 0));
        assert!(e >= now && e - now < HOUR);
        assert_eq!(e - s, DAY + HOUR);
        // Inputs inside the same candle resolve to the same range.
        let a = candle_range(Some(10 * HOUR + 1), Some(20 * HOUR - 1), HOUR, now).unwrap();
        let b = candle_range(Some(10 * HOUR + 59 * MIN), Some(20 * HOUR), HOUR, now).unwrap();
        assert_eq!(a, (10 * HOUR, 20 * HOUR));
        assert_eq!(a, b);
        let (s, e) = candle_range(Some(0), Some(now), MIN, now).unwrap();
        assert_eq!(e - s, MAX_CANDLES * MIN);
        assert!(candle_range(Some(10), Some(5), MIN, now).is_err());
        assert!(candle_range(Some(-1), None, MIN, now).is_err());
        assert!(candle_range(None, Some(now + 2 * DAY), MIN, now).is_err());
        assert_eq!(interval("1M").unwrap().0, "1M");
        assert!(interval("2m").is_err());
    }

    #[test]
    fn bounded_params() {
        assert_eq!(int_in("hours", None, 24, 1, 168).unwrap(), 24);
        assert_eq!(int_in("hours", Some(168), 24, 1, 168).unwrap(), 168);
        for bad in [0, -1, 169, i64::MAX] {
            assert_eq!(
                int_in("hours", Some(bad), 24, 1, 168).unwrap_err().code,
                "invalid_param"
            );
        }
        assert!((float_in("band_pct", Some(0.05), 0.5, 0.05, 5.0).unwrap() - 0.05).abs() < 1e-12);
        for bad in [0.01, 5.01, f64::NAN, f64::INFINITY] {
            assert!(float_in("band_pct", Some(bad), 0.5, 0.05, 5.0).is_err());
        }
        assert_eq!(market(None).unwrap(), Market::All);
        assert_eq!(market(Some("HIP3")).unwrap(), Market::Hip3);
        assert_eq!(market(Some("spot")).unwrap_err().code, "invalid_param");
        assert!(Market::Hip3.matches("xyz:TSLA") && !Market::Hip3.matches("BTC"));
        assert!(Market::Crypto.matches("BTC") && !Market::Crypto.matches("xyz:TSLA"));
        assert_eq!(bar_interval("4h").unwrap(), ("4h", 240));
        assert_eq!(bar_interval("3m").unwrap_err().code, "invalid_interval");
    }

    #[test]
    fn funding_ranges() {
        let now = 1_000 * DAY + 12_345;
        let (s, e) = funding_range(None, None, now).unwrap();
        assert_eq!((s % HOUR, e % HOUR), (0, 0));
        assert!(e >= now && e - now < HOUR);
        assert_eq!(e - s, 7 * DAY + HOUR);
        let a = funding_range(Some(10 * HOUR + 1), Some(20 * HOUR - 1), now).unwrap();
        assert_eq!(a, (10 * HOUR, 20 * HOUR));
        assert_eq!(
            funding_range(Some(now - 31 * DAY), None, now)
                .unwrap_err()
                .code,
            "time_range_too_large"
        );
        assert!(funding_range(Some(now - 30 * DAY + HOUR), None, now).is_ok());
        assert_eq!(
            funding_range(Some(5), Some(5), now).unwrap_err().code,
            "invalid_time_range"
        );
    }
}
