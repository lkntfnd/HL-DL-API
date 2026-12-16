//! Wallet proxy endpoints backed by the Hyperliquid info API.

use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};

use axum::{Extension, extract::State, http::StatusCode, response::Response};
use hldl_core::{Address, Coin, Millis, TradeSide, now_ms};
use hldl_sources::{
    InfoClient, SourceError, UserFill,
    info::{FILLS_ITEMS_PER_WEIGHT, FILLS_PAGE, ReserveError, W_LIGHT, W_STANDARD},
};
use serde::{Deserialize, Serialize};

use super::{finite, upfront_spent};
use crate::{
    app::AppState,
    auth::Identity,
    cache::{FillSet, proxied},
    error::{ApiError, ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

#[derive(Debug, Deserialize)]
pub struct DexQuery {
    dex: Option<String>,
}

/// `GET /api/account/{address}` and `/api/hl/clearinghouse/{address}?dex=`:
/// raw `clearinghouseState`, cached 2 s.
pub async fn clearinghouse(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(addr): ApiPath<String>,
    ApiQuery(q): ApiQuery<DexQuery>,
) -> ApiResult<Response> {
    let addr = validate::address(&addr)?;
    let dex = validate::dex(&s.store, q.dex.as_deref())?;
    let info = Arc::clone(&s.info);
    let key = format!("ch|{addr}|{dex}");
    let body = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.account,
        key,
        W_LIGHT,
        move || async move {
            let r = info.clearinghouse_state(addr, &dex).await;
            let spent = upfront_spent(&r, W_LIGHT);
            (r.map_err(ApiError::from), spent)
        },
    )
    .await?;
    Ok(json_response(body))
}

#[derive(Debug, Deserialize)]
pub struct OpenOrdersQuery {
    coin: Option<String>,
    dex: Option<String>,
}

/// `GET /api/hl/open_orders/{address}?coin=&dex=`: upstream
/// `frontendOpenOrders`, cached 2 s, optionally filtered by coin.
pub async fn open_orders(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(addr): ApiPath<String>,
    ApiQuery(q): ApiQuery<OpenOrdersQuery>,
) -> ApiResult<Response> {
    let addr = validate::address(&addr)?;
    let coin = validate::coin_opt(&s.store, q.coin.as_deref())?;
    let dex = validate::dex(&s.store, q.dex.as_deref())?;
    let info = Arc::clone(&s.info);
    let key = format!("oo|{addr}|{dex}");
    let raw = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.account,
        key,
        W_STANDARD,
        move || async move {
            let r = info.open_orders(addr, &dex).await;
            let spent = upfront_spent(&r, W_STANDARD);
            (r.map_err(ApiError::from), spent)
        },
    )
    .await?;
    let Some(coin) = coin else {
        return Ok(json_response(raw));
    };
    let orders: Vec<serde_json::Value> = serde_json::from_slice(&raw).map_err(|_| {
        tracing::warn!("open orders response was not a JSON array");
        ApiError::new(
            StatusCode::BAD_GATEWAY,
            "upstream_error",
            "upstream request failed",
        )
    })?;
    let filtered: Vec<&serde_json::Value> = orders
        .iter()
        .filter(|o| o.get("coin").and_then(serde_json::Value::as_str) == Some(&*coin))
        .collect();
    Ok(json_response(to_json(&filtered)?))
}

/// `GET /api/user/{address}/positions`: parsed account snapshot, cached 2 s.
pub async fn positions(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(addr): ApiPath<String>,
) -> ApiResult<Response> {
    let addr = validate::address(&addr)?;
    let info = Arc::clone(&s.info);
    let key = format!("snap|{addr}");
    let body = proxied(
        &s.caches,
        &s.limits.upstream,
        id,
        &s.caches.account,
        key,
        W_LIGHT,
        move || async move {
            let r = info.account_snapshot(addr).await;
            let spent = upfront_spent(&r, W_LIGHT);
            match r {
                Ok(snap) => (to_json(&snap), spent),
                Err(e) => (Err(e.into()), spent),
            }
        },
    )
    .await?;
    Ok(json_response(body))
}

/// Upstream serves only the 10 000 most recent fills, so this many pages
/// (with boundary overlap) always reach the end.
const MAX_PAGES: u32 = 6;
/// Worst-case weight of one full `userFillsByTime` page (20 + 2000/20).
#[allow(clippy::cast_possible_truncation)]
pub const FILLS_PAGE_COST: u32 = W_STANDARD + (FILLS_PAGE / FILLS_ITEMS_PER_WEIGHT) as u32;
/// Fill windows are fetched from a start rounded down to this step so
/// pollers inside the same step share one cache entry.
const START_STEP_MS: Millis = 2_000;
/// Default fills window when none is given (3 days).
const DEFAULT_WINDOW_MS: Millis = validate::MAX_MINUTES * 60_000;

/// Pages one request may use: as many full pages as the proxy budget can
/// ever reserve at once, at least one.
#[must_use]
pub fn fill_pages(info: &InfoClient) -> u32 {
    (info.max_reservation() / FILLS_PAGE_COST).clamp(1, MAX_PAGES)
}

/// Longest a coalesced fills fetch waits for the shared budget to refill
/// before answering 503; kept well under the 30 s request timeout.
const MAX_RESERVE_WAIT: Duration = Duration::from_secs(10);

/// Reserves `want` weight, waiting for the bucket to refill when the wait is
/// at most `max_wait` in total. Returns the wait to advertise on failure.
async fn reserve_within(
    info: &InfoClient,
    want: u32,
    max_wait: Duration,
) -> Result<hldl_sources::info::Reservation<'_>, Duration> {
    let mut waited = Duration::ZERO;
    loop {
        match info.reserve(want) {
            Ok(r) => return Ok(r),
            Err(ReserveError::NeverFits) => return Err(Duration::from_secs(60)),
            Err(ReserveError::Wait(wait)) => {
                let wait = wait.max(Duration::from_millis(10));
                if waited + wait > max_wait {
                    return Err(wait);
                }
                tokio::time::sleep(wait).await;
                waited += wait;
            }
        }
    }
}

fn budget_busy(wait: Duration) -> ApiError {
    ApiError::from(SourceError::BudgetExhausted).with_retry_after(wait)
}

/// Pages `userFillsByTime` forward from `start` until the end is reached.
///
/// The worst-case weight of every page the request may use is reserved
/// before the first call, so the request either is refused up front (503
/// with `Retry-After`) or never stalls half way on the shared budget.
/// Returns the result and the weight spent.
async fn fetch_fills(info: &InfoClient, user: Address, start: Millis) -> (ApiResult<FillSet>, u32) {
    let pages = fill_pages(info);
    let want = pages
        .saturating_mul(FILLS_PAGE_COST)
        .min(info.max_reservation());
    let mut res = match reserve_within(info, want, MAX_RESERVE_WAIT).await {
        Ok(r) => r,
        Err(wait) => return (Err(budget_busy(wait)), 0),
    };
    let mut fills: Vec<UserFill> = Vec::new();
    let mut seen: HashSet<(u64, Millis, bool, String)> = HashSet::new();
    let mut cursor = start;
    for _ in 0..pages {
        let page = match info
            .user_fills_by_time_reserved(&mut res, user, cursor, None)
            .await
        {
            Ok(p) => p,
            Err(e) => return (Err(e.into()), res.spent()),
        };
        let full = page.len() >= FILLS_PAGE;
        let last = page.iter().map(|f| f.time).max();
        for f in page {
            // A page boundary re-reads fills at the cursor millisecond.
            let id = (f.tid, f.time, f.side == TradeSide::Buy, f.hash.clone());
            if seen.insert(id) {
                fills.push(f);
            }
        }
        if !full {
            fills.sort_by(|a, b| a.time.cmp(&b.time).then(a.tid.cmp(&b.tid)));
            return (Ok(FillSet { fills }), res.spent());
        }
        match last {
            Some(t) if t > cursor => cursor = t,
            // A full page inside one millisecond: paging cannot advance.
            _ => break,
        }
    }
    let err = ApiError::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "fills_window_too_large",
        "the window holds more fills than one request may read within the upstream budget; \
         use a narrower window",
    );
    (Err(err), res.spent())
}

async fn fills_since(
    state: &AppState,
    id: Identity,
    user: Address,
    since: Millis,
) -> ApiResult<Arc<FillSet>> {
    let start = since - since.rem_euclid(START_STEP_MS);
    let info = Arc::clone(&state.info);
    let key = format!("fills|{user}|{start}");
    proxied(
        &state.caches,
        &state.limits.upstream,
        id,
        &state.caches.fills,
        key,
        FILLS_PAGE_COST,
        move || async move {
            let (r, spent) = fetch_fills(&info, user, start).await;
            (r.map(Arc::new), spent)
        },
    )
    .await
}

#[derive(Debug, Deserialize)]
pub struct FillsQuery {
    limit: Option<i64>,
    minutes: Option<i64>,
    since_ms: Option<i64>,
}

#[derive(Debug, Default, Serialize)]
struct PageSummary {
    total_pnl: f64,
    total_volume: f64,
    total_fees: f64,
}

#[derive(Debug, Serialize)]
struct Fills<'a> {
    address: Address,
    since_ms: Millis,
    order: &'static str,
    limit: usize,
    count: usize,
    /// Fills in the window beyond `limit` exist (exact).
    truncated: bool,
    newest_ms: Option<Millis>,
    oldest_ms: Option<Millis>,
    /// Totals of the returned page only.
    page_summary: PageSummary,
    fills: Vec<&'a UserFill>,
    timestamp: Millis,
}

/// `GET /api/user/{address}/fills?limit=100&minutes=&since_ms=`: newest first.
pub async fn fills(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(addr): ApiPath<String>,
    ApiQuery(q): ApiQuery<FillsQuery>,
) -> ApiResult<Response> {
    let addr = validate::address(&addr)?;
    let limit = validate::limit(q.limit, 100, 2_000);
    let now = now_ms();
    let since = validate::since(q.minutes, q.since_ms, now).unwrap_or(now - DEFAULT_WINDOW_MS);
    let set = fills_since(&s, id, addr, since).await?;
    let mut window: Vec<&UserFill> = set.fills.iter().filter(|f| f.time >= since).collect();
    window.sort_by(|a, b| b.time.cmp(&a.time).then(b.tid.cmp(&a.tid)));
    let truncated = window.len() > limit;
    window.truncate(limit);
    let mut summary = PageSummary::default();
    for f in &window {
        summary.total_pnl += finite(f.closed_pnl);
        summary.total_volume += finite(f.px * f.sz);
        summary.total_fees += finite(f.fee);
    }
    let body = Fills {
        address: addr,
        since_ms: since,
        order: "newest_first",
        limit,
        count: window.len(),
        truncated,
        newest_ms: window.first().map(|f| f.time),
        oldest_ms: window.last().map(|f| f.time),
        page_summary: summary,
        fills: window,
        timestamp: now,
    };
    Ok(json_response(to_json(&body)?))
}

#[derive(Debug, Deserialize)]
pub struct FlowQuery {
    minutes: Option<i64>,
    since_ms: Option<i64>,
    coin: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
struct CoinFlow {
    bought_sz: f64,
    sold_sz: f64,
    net_sz: f64,
    bought_usd: f64,
    sold_usd: f64,
    net_usd: f64,
    count: u64,
}

impl CoinFlow {
    fn add(&mut self, f: &UserFill) {
        let sz = finite(f.sz);
        let usd = finite(f.px * f.sz);
        match f.side {
            TradeSide::Buy => {
                self.bought_sz += sz;
                self.bought_usd += usd;
            }
            TradeSide::Sell => {
                self.sold_sz += sz;
                self.sold_usd += usd;
            }
        }
        self.net_sz = self.bought_sz - self.sold_sz;
        self.net_usd = self.bought_usd - self.sold_usd;
        self.count += 1;
    }
}

#[derive(Debug, Serialize)]
struct Flow {
    address: Address,
    since_ms: Millis,
    coin: Option<Coin>,
    count: u64,
    first_ms: Option<Millis>,
    last_ms: Option<Millis>,
    /// Always false: every fill in the window is aggregated.
    truncated: bool,
    bought_usd: f64,
    sold_usd: f64,
    net_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    bought_sz: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sold_sz: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    net_sz: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    coins: Option<BTreeMap<String, CoinFlow>>,
    timestamp: Millis,
}

/// `GET /api/user/{address}/flow?minutes=|since_ms=&coin=`: net buy/sell over
/// every fill in the window. A window is required.
pub async fn flow(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiPath(addr): ApiPath<String>,
    ApiQuery(q): ApiQuery<FlowQuery>,
) -> ApiResult<Response> {
    let addr = validate::address(&addr)?;
    let now = now_ms();
    let since = validate::since(q.minutes, q.since_ms, now).ok_or_else(|| {
        ApiError::bad_request(
            "window_required",
            "a window is required: pass minutes=N (1-4320) or since_ms=<epoch ms>",
        )
    })?;
    let coin = validate::coin_opt(&s.store, q.coin.as_deref())?;
    let set = fills_since(&s, id, addr, since).await?;

    let mut total = CoinFlow::default();
    let mut per_coin: BTreeMap<String, CoinFlow> = BTreeMap::new();
    let (mut first, mut last) = (None::<Millis>, None::<Millis>);
    for f in set.fills.iter().filter(|f| f.time >= since) {
        if coin.as_deref().is_some_and(|c| f.coin != c) {
            continue;
        }
        total.add(f);
        if coin.is_none() {
            per_coin.entry(f.coin.clone()).or_default().add(f);
        }
        first = Some(first.map_or(f.time, |t| t.min(f.time)));
        last = Some(last.map_or(f.time, |t| t.max(f.time)));
    }
    let with_coin = coin.is_some();
    let body = Flow {
        address: addr,
        since_ms: since,
        coin,
        count: total.count,
        first_ms: first,
        last_ms: last,
        truncated: false,
        bought_usd: total.bought_usd,
        sold_usd: total.sold_usd,
        net_usd: total.net_usd,
        bought_sz: with_coin.then_some(total.bought_sz),
        sold_sz: with_coin.then_some(total.sold_sz),
        net_sz: with_coin.then_some(total.net_sz),
        coins: (!with_coin).then_some(per_coin),
        timestamp: now,
    };
    Ok(json_response(to_json(&body)?))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use hldl_sources::SourcesConfig;

    use super::*;

    fn client(weight_per_min: u32) -> InfoClient {
        InfoClient::with_budget(&SourcesConfig::default(), weight_per_min).expect("client")
    }

    #[tokio::test]
    async fn reservation_waits_for_a_short_refill() {
        // 1200/min refills 20 weight per second.
        let info = client(1_200);
        // Held for the whole test so its weight is not handed back.
        let _held = info.reserve(info.max_reservation()).expect("drain");
        let started = std::time::Instant::now();
        let r = reserve_within(&info, 20, Duration::from_secs(5)).await;
        assert!(r.is_ok());
        assert!(started.elapsed() >= Duration::from_millis(500));
    }

    #[tokio::test]
    async fn reservation_gives_up_beyond_the_wait_limit() {
        // 60/min refills 1 weight per second; 20 weight needs about 20 s.
        let info = client(60);
        let _held = info.reserve(info.max_reservation()).expect("drain");
        let r = reserve_within(&info, 20, Duration::from_millis(200)).await;
        assert!(r.is_err());
    }
}
