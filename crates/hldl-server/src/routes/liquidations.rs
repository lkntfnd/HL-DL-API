//! Liquidation lists, stats and rolling totals.

use std::{collections::HashMap, sync::Arc};

use axum::{extract::State, response::Response};
use hldl_core::{Coin, Exchange, Liquidation, Millis, Side, Store, Window, now_ms};
use serde::{Deserialize, Serialize};

use super::{Ordered, blocking, finite};
use crate::{
    annotate::{LiqOut, LiqSnapshot},
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

pub const DEFAULT_LIMIT: usize = 500;
pub const MAX_LIMIT: usize = 5_000;
const TOP_COINS: usize = 20;
const EXCHANGES: [Exchange; 4] = [
    Exchange::Hyperliquid,
    Exchange::Binance,
    Exchange::Bybit,
    Exchange::Okx,
];

fn exchange_label(e: Exchange) -> &'static str {
    match e {
        Exchange::Hyperliquid => "hyperliquid",
        Exchange::Binance => "binance",
        Exchange::Bybit => "bybit",
        Exchange::Okx => "okx",
    }
}

/// Which venues an endpoint covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Only(Exchange),
}

impl Scope {
    fn matches(self, e: Exchange) -> bool {
        match self {
            Self::All => true,
            Self::Only(x) => x == e,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Only(e) => exchange_label(e),
        }
    }
}

/// Count and USD by side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct SideTotals {
    pub count: u64,
    pub total_usd: f64,
    pub long_count: u64,
    pub long_usd: f64,
    pub short_count: u64,
    pub short_usd: f64,
}

impl SideTotals {
    fn add(&mut self, l: &Liquidation) {
        let usd = finite(l.notional);
        self.count += 1;
        self.total_usd += usd;
        match l.side {
            Side::Long => {
                self.long_count += 1;
                self.long_usd += usd;
            }
            Side::Short => {
                self.short_count += 1;
                self.short_usd += usd;
            }
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ListQuery {
    coin: Option<String>,
    min_usd: Option<f64>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct LiquidationList<'a> {
    pub window: Window,
    pub exchange: &'static str,
    /// Matches in the window (before `limit`).
    pub count: u64,
    pub total_usd: f64,
    pub long_usd: f64,
    pub short_usd: f64,
    pub long_count: u64,
    pub short_count: u64,
    /// True when `data` holds fewer items than `count`.
    pub truncated: bool,
    /// Newest first; `label` and `tags` when `user` is known.
    pub data: Vec<LiqOut<'a>>,
    pub updated: Millis,
}

/// Copies the liquidations of one scope, window and optional coin under a
/// short read lock, newest first.
#[must_use]
pub fn snapshot(
    store: &Store,
    scope: Scope,
    window: Window,
    coin: Option<&str>,
    now: Millis,
) -> Vec<Liquidation> {
    let ring = store.liquidations.read();
    ring.since(now - window.as_ms())
        .rev()
        .filter(|l| scope.matches(l.exchange) && coin.is_none_or(|c| *l.coin == *c))
        .cloned()
        .collect()
}

/// The cached snapshot for `(scope, window, coin)` with the labels and tags
/// of the liquidated wallets, computed off the async workers.
async fn window_items(
    state: &AppState,
    scope: Scope,
    window: Window,
    coin: Option<Coin>,
) -> ApiResult<Arc<LiqSnapshot>> {
    let key = format!(
        "{}|{}|{}",
        scope.label(),
        window.label(),
        coin.as_deref().unwrap_or("")
    );
    let store = Arc::clone(&state.store);
    get_or_fetch(&state.caches.liquidations, key, async move {
        blocking(move || {
            let items = snapshot(&store, scope, window, coin.as_deref(), now_ms());
            Arc::new(LiqSnapshot::new(&store, items))
        })
        .await
    })
    .await
}

/// Applies `min_usd` and `limit` to a snapshot. Totals cover every match.
#[must_use]
pub fn build_list(
    snap: &LiqSnapshot,
    scope: Scope,
    window: Window,
    min_usd: f64,
    limit: usize,
    now: Millis,
) -> LiquidationList<'_> {
    let mut totals = SideTotals::default();
    let mut data = Vec::with_capacity(limit.min(1_024));
    for l in snap.items.iter().filter(|l| finite(l.notional) >= min_usd) {
        totals.add(l);
        if data.len() < limit {
            data.push(snap.out(l));
        }
    }
    LiquidationList {
        window,
        exchange: scope.label(),
        count: totals.count,
        total_usd: totals.total_usd,
        long_usd: totals.long_usd,
        short_usd: totals.short_usd,
        long_count: totals.long_count,
        short_count: totals.short_count,
        truncated: (data.len() as u64) < totals.count,
        data,
        updated: now,
    }
}

async fn list(state: AppState, scope: Scope, file: &str, q: ListQuery) -> ApiResult<Response> {
    let window = validate::window_file(file, Window::LIQUIDATIONS)?;
    let coin = validate::coin_opt(&state.store, q.coin.as_deref())?;
    let min_usd = validate::usd("min_usd", q.min_usd, 0.0)?;
    let limit = validate::limit(q.limit, DEFAULT_LIMIT, MAX_LIMIT);
    let items = window_items(&state, scope, window, coin).await?;
    let body =
        blocking(move || to_json(&build_list(&items, scope, window, min_usd, limit, now_ms())))
            .await??;
    Ok(json_response(body))
}

pub async fn hl_list(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Response> {
    list(s, Scope::Only(Exchange::Hyperliquid), &file, q).await
}

pub async fn all_list(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Response> {
    list(s, Scope::All, &file, q).await
}

pub async fn binance_list(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Response> {
    list(s, Scope::Only(Exchange::Binance), &file, q).await
}

pub async fn bybit_list(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Response> {
    list(s, Scope::Only(Exchange::Bybit), &file, q).await
}

pub async fn okx_list(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> ApiResult<Response> {
    list(s, Scope::Only(Exchange::Okx), &file, q).await
}

#[derive(Debug, Serialize)]
pub struct CoinTotals {
    pub coin: Coin,
    #[serde(flatten)]
    pub totals: SideTotals,
}

#[derive(Debug, Serialize)]
pub struct WindowStats {
    #[serde(flatten)]
    pub totals: SideTotals,
    pub by_exchange: Ordered<&'static str, SideTotals>,
    /// Top coins by USD, at most 20.
    pub top_coins: Vec<CoinTotals>,
}

#[derive(Debug, Serialize)]
pub struct Stats {
    pub exchange: &'static str,
    pub windows: Ordered<&'static str, WindowStats>,
    pub updated: Millis,
}

#[derive(Default)]
struct Acc {
    totals: SideTotals,
    by_exchange: [SideTotals; 4],
    by_coin: HashMap<Coin, SideTotals>,
}

fn exchange_index(e: Exchange) -> usize {
    match e {
        Exchange::Hyperliquid => 0,
        Exchange::Binance => 1,
        Exchange::Bybit => 2,
        Exchange::Okx => 3,
    }
}

/// Aggregates every window in `windows` in one pass over a snapshot.
fn aggregate(
    items: &[Liquidation],
    scope: Scope,
    windows: &[Window],
    with_coins: bool,
    now: Millis,
) -> Vec<Acc> {
    let mut accs: Vec<Acc> = windows.iter().map(|_| Acc::default()).collect();
    for l in items.iter().filter(|l| scope.matches(l.exchange)) {
        let age = now - l.time;
        for (acc, w) in accs.iter_mut().zip(windows) {
            if age > w.as_ms() {
                continue;
            }
            acc.totals.add(l);
            acc.by_exchange[exchange_index(l.exchange)].add(l);
            if with_coins {
                acc.by_coin.entry(Arc::clone(&l.coin)).or_default().add(l);
            }
        }
    }
    accs
}

/// The widest window of a set.
fn widest(windows: &[Window]) -> Window {
    windows
        .iter()
        .copied()
        .max_by_key(|w| w.as_ms())
        .unwrap_or(Window::D7)
}

fn exchanges_for(scope: Scope) -> Vec<Exchange> {
    EXCHANGES
        .into_iter()
        .filter(|e| scope.matches(*e))
        .collect()
}

#[must_use]
pub fn compute_stats(items: &[Liquidation], scope: Scope, now: Millis) -> Stats {
    let windows = Window::LIQUIDATIONS;
    let accs = aggregate(items, scope, windows, true, now);
    let venues = exchanges_for(scope);
    let windows = windows
        .iter()
        .zip(accs)
        .map(|(w, acc)| {
            let mut top: Vec<CoinTotals> = acc
                .by_coin
                .into_iter()
                .map(|(coin, totals)| CoinTotals { coin, totals })
                .collect();
            top.sort_by(|a, b| {
                b.totals
                    .total_usd
                    .total_cmp(&a.totals.total_usd)
                    .then_with(|| a.coin.cmp(&b.coin))
            });
            top.truncate(TOP_COINS);
            let by_exchange = venues
                .iter()
                .map(|e| (exchange_label(*e), acc.by_exchange[exchange_index(*e)]))
                .collect();
            (
                w.label(),
                WindowStats {
                    totals: acc.totals,
                    by_exchange: Ordered(by_exchange),
                    top_coins: top,
                },
            )
        })
        .collect();
    Stats {
        exchange: scope.label(),
        windows: Ordered(windows),
        updated: now,
    }
}

#[derive(Debug, Serialize)]
pub struct TotalsWindow {
    #[serde(flatten)]
    pub totals: SideTotals,
    pub by_exchange: Ordered<&'static str, SideTotals>,
}

#[derive(Debug, Serialize)]
pub struct Totals {
    pub windows: Ordered<&'static str, TotalsWindow>,
    pub updated: Millis,
}

#[must_use]
pub fn compute_totals(items: &[Liquidation], now: Millis) -> Totals {
    let windows = Window::TOTALS;
    let accs = aggregate(items, Scope::All, windows, false, now);
    let windows = windows
        .iter()
        .zip(accs)
        .map(|(w, acc)| {
            let by_exchange = EXCHANGES
                .iter()
                .map(|e| (exchange_label(*e), acc.by_exchange[exchange_index(*e)]))
                .collect();
            (
                w.label(),
                TotalsWindow {
                    totals: acc.totals,
                    by_exchange: Ordered(by_exchange),
                },
            )
        })
        .collect();
    Totals {
        windows: Ordered(windows),
        updated: now,
    }
}

async fn stats(state: AppState, scope: Scope) -> ApiResult<Response> {
    let key = format!("liqstats|{}", scope.label());
    let st = state.clone();
    let body = get_or_fetch(&state.caches.views, key, async move {
        let items = window_items(&st, Scope::All, widest(Window::LIQUIDATIONS), None).await?;
        blocking(move || to_json(&compute_stats(&items.items, scope, now_ms()))).await?
    })
    .await?;
    Ok(json_response(body))
}

pub async fn hl_stats(State(s): State<AppState>) -> ApiResult<Response> {
    stats(s, Scope::Only(Exchange::Hyperliquid)).await
}

pub async fn all_stats(State(s): State<AppState>) -> ApiResult<Response> {
    stats(s, Scope::All).await
}

pub async fn totals(State(s): State<AppState>) -> ApiResult<Response> {
    let st = s.clone();
    let body = get_or_fetch(&s.caches.views, "liqtotals".to_owned(), async move {
        let items = window_items(&st, Scope::All, widest(Window::TOTALS), None).await?;
        blocking(move || to_json(&compute_totals(&items.items, now_ms()))).await?
    })
    .await?;
    Ok(json_response(body))
}
