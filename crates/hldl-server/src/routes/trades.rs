//! Recent trades, large and whale trades, and the whale wallet registry.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    sync::Arc,
};

use axum::{
    extract::State,
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use hldl_core::{Address, Coin, Millis, RingWindow, Tags, Trade, TradeSide, WhaleInfo, now_ms};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use super::{blocking, finite};
use crate::{
    annotate::{TradeOut, label_trades},
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

/// Size of `/api/trades.json`.
pub const RECENT_TRADES: usize = 500;

#[derive(Debug, Serialize)]
struct TradeList<'a> {
    count: usize,
    /// Newest first.
    data: &'a [TradeOut],
    updated: Millis,
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    coin: Option<String>,
    limit: Option<i64>,
}

fn newest(ring: &RwLock<RingWindow<Trade>>, coin: Option<&str>, limit: usize) -> Vec<Trade> {
    let ring = ring.read();
    match coin {
        None => ring.newest(limit).cloned().collect(),
        Some(c) => ring
            .newest(ring.len())
            .filter(|t| *t.coin == *c)
            .take(limit)
            .cloned()
            .collect(),
    }
}

/// Largest `limit` on trade lists.
pub const MAX_LIMIT: usize = 5_000;

async fn trade_view(
    state: &AppState,
    name: &'static str,
    pick: fn(&hldl_core::Store) -> &RwLock<RingWindow<Trade>>,
    q: LimitQuery,
    default_limit: usize,
) -> ApiResult<Response> {
    let coin = validate::coin_opt(&state.store, q.coin.as_deref())?;
    let limit = validate::limit(q.limit, default_limit, MAX_LIMIT);
    // One entry per ring and coin; `limit` is applied after the cache.
    let key = format!("{name}|{}", coin.as_deref().unwrap_or(""));
    let store = Arc::clone(&state.store);
    let all = get_or_fetch(&state.caches.trades, key, async move {
        blocking(move || {
            let trades = newest(pick(&store), coin.as_deref(), MAX_LIMIT);
            Arc::new(label_trades(&store, trades))
        })
        .await
    })
    .await?;
    let body = blocking(move || {
        let data = &all[..limit.min(all.len())];
        to_json(&TradeList {
            count: data.len(),
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}

/// `GET /api/trades.json`: the latest 500 trades (optional `coin`, `limit`).
pub async fn recent(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "trades", |st| &st.trades, q, RECENT_TRADES).await
}

/// `GET /api/large_trades.json`.
pub async fn large(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "large", |st| &st.large_trades, q, 500).await
}

/// `GET /api/whales.json`: whale-sized trades.
pub async fn whales(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    trade_view(&s, "whales", |st| &st.whale_trades, q, 500).await
}

/// `GET /api/whale_addresses.txt`: one address per line, by volume.
pub async fn whale_addresses(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "whale_addresses".to_owned(), async move {
        let list = store.whales.read().list();
        let mut out = String::with_capacity(list.len() * 43);
        for w in &list {
            let _ = writeln!(out, "{}", w.address);
        }
        Ok(bytes::Bytes::from(out))
    })
    .await?;
    Ok((
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        )],
        body,
    )
        .into_response())
}

#[derive(Debug, Serialize)]
struct WalletOut {
    #[serde(flatten)]
    info: WhaleInfo,
    label: Option<Arc<str>>,
}

#[derive(Debug, Serialize)]
struct WalletList {
    count: usize,
    /// By `volume_usd`, descending.
    data: Vec<WalletOut>,
    updated: Millis,
}

/// `GET /api/whales/wallets.json`: the whale registry.
pub async fn whale_wallets(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "whale_wallets".to_owned(), async move {
        blocking(move || {
            let list = store.whales.read().list();
            let data: Vec<WalletOut> = {
                let labels = store.labels.read();
                list.into_iter()
                    .map(|info| WalletOut {
                        label: labels.get(&info.address).cloned(),
                        info,
                    })
                    .collect()
            };
            to_json(&WalletList {
                count: data.len(),
                data,
                updated: now_ms(),
            })
        })
        .await?
    })
    .await?;
    Ok(json_response(body))
}

/// Most buy-side trades `/api/buyers.json` considers (newest first).
pub const MAX_BUYER_TRADES: usize = 50_000;
/// Buyers listed in `by_buyer`.
pub const TOP_BUYERS: usize = 50;

/// Buy-side (taker buy) trades of the whale and large-trade stores, newest
/// first, without duplicates, at most [`MAX_BUYER_TRADES`].
#[must_use]
pub fn buy_trades(store: &hldl_core::Store) -> Vec<Trade> {
    let mut out: Vec<Trade> = Vec::new();
    let mut seen: HashSet<(Coin, u64)> = HashSet::new();
    for ring in [&store.whale_trades, &store.large_trades] {
        let ring = ring.read();
        for t in ring
            .newest(MAX_BUYER_TRADES)
            .filter(|t| t.side == TradeSide::Buy)
        {
            if seen.insert((Arc::clone(&t.coin), t.tid)) {
                out.push(t.clone());
            }
        }
    }
    out.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.tid.cmp(&a.tid)));
    out.truncate(MAX_BUYER_TRADES);
    out
}

#[derive(Debug, Deserialize)]
pub struct BuyersQuery {
    min_usd: Option<f64>,
    coins: Option<String>,
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Buyer {
    address: Address,
    label: Option<Arc<str>>,
    tags: Tags,
    buy_usd: f64,
    trades: u64,
    last_time: Millis,
}

#[derive(Debug, Serialize)]
struct Buyers<'a> {
    min_usd: f64,
    coins: Option<Vec<Coin>>,
    /// Matching trades (before `limit`).
    count: usize,
    total_usd: f64,
    truncated: bool,
    /// By `buy_usd` descending, at most 50.
    by_buyer: Vec<Buyer>,
    /// Newest first.
    data: Vec<&'a TradeOut>,
    updated: Millis,
}

/// `GET /api/buyers.json?min_usd=5000&coins=BTC,ETH&limit=200`: taker buys
/// from the whale and large-trade stores, with the largest buyers.
pub async fn buyers(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<BuyersQuery>,
) -> ApiResult<Response> {
    let min_usd = validate::usd("min_usd", q.min_usd, 5_000.0)?;
    let coins = validate::coin_list(&s.store, q.coins.as_deref(), validate::MAX_SYMBOLS)?;
    let limit = validate::limit(q.limit, 200, MAX_LIMIT);
    let store = Arc::clone(&s.store);
    // One cached list; every parameter is applied after the cache.
    let all = get_or_fetch(&s.caches.trades, "buyers".to_owned(), async move {
        blocking(move || Arc::new(label_trades(&store, buy_trades(&store)))).await
    })
    .await?;
    let body = blocking(move || {
        let coin_set: Option<HashSet<&str>> =
            coins.as_ref().map(|c| c.iter().map(|c| &**c).collect());
        let mut data = Vec::with_capacity(limit.min(1_024));
        let mut count = 0usize;
        let mut total_usd = 0.0;
        let mut by: HashMap<Address, Buyer> = HashMap::new();
        for t in all.iter().filter(|t| {
            finite(t.trade.notional) >= min_usd
                && coin_set
                    .as_ref()
                    .is_none_or(|set| set.contains(&*t.trade.coin))
        }) {
            count += 1;
            total_usd += finite(t.trade.notional);
            if data.len() < limit {
                data.push(t);
            }
            if let Some(addr) = t.trade.buyer {
                let b = by.entry(addr).or_insert_with(|| Buyer {
                    address: addr,
                    label: t.buyer_label.clone().flatten(),
                    tags: t.buyer_tags.unwrap_or_default(),
                    buy_usd: 0.0,
                    trades: 0,
                    last_time: t.trade.time,
                });
                b.buy_usd += finite(t.trade.notional);
                b.trades += 1;
                b.last_time = b.last_time.max(t.trade.time);
            }
        }
        let mut by_buyer: Vec<Buyer> = by.into_values().collect();
        by_buyer.sort_by(|a, b| {
            b.buy_usd
                .total_cmp(&a.buy_usd)
                .then_with(|| a.address.cmp(&b.address))
        });
        by_buyer.truncate(TOP_BUYERS);
        to_json(&Buyers {
            min_usd,
            coins,
            count,
            total_usd,
            truncated: data.len() < count,
            by_buyer,
            data,
            updated: now_ms(),
        })
    })
    .await??;
    Ok(json_response(body))
}
