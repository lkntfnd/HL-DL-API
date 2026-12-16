//! Smart and dumb money: leaderboard cohorts and their positioning.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{Coin, Millis, Position, Side, SmartSignal, TraderStats, Window, now_ms};
use serde::{Deserialize, Serialize};

use super::{RowList, cached_rows, cached_view, finite};
use crate::{
    annotate::{Labeled, label_all, wallet_meta},
    app::AppState,
    config::MAX_SMART_TOP_N,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

#[derive(Debug, Serialize)]
struct Rankings {
    /// Top wallets by 30-day PnL, best first.
    smart: Vec<Labeled<TraderStats>>,
    /// Bottom wallets by 30-day PnL, worst first.
    dumb: Vec<Labeled<TraderStats>>,
    /// When the leaderboard was read; 0 before the first read.
    rankings_updated: Millis,
    updated: Millis,
}

/// `GET /api/smart_money/rankings.json`.
pub async fn rankings(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, "smart_rankings".to_owned(), move || {
        let r = store.smart.read().rankings().clone();
        to_json(&Rankings {
            smart: label_all(&store, r.smart, |t| t.address),
            dumb: label_all(&store, r.dumb, |t| t.address),
            rankings_updated: r.updated,
            updated: now_ms(),
        })
    })
    .await
}

/// Most positions listed per wallet in `positions.top`.
pub const TOP_POSITIONS: usize = 5;

#[derive(Clone, Debug, Serialize)]
pub struct TopPosition {
    pub coin: Coin,
    pub side: Side,
    pub notional: f64,
}

/// Tracked positions of one wallet.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PositionSummary {
    /// False when no snapshot of the wallet is held yet.
    pub tracked: bool,
    pub count: usize,
    pub long_usd: f64,
    pub short_usd: f64,
    pub net_usd: f64,
    pub unrealized_pnl: f64,
    /// Largest positions by notional, at most 5.
    pub top: Vec<TopPosition>,
    pub updated: Option<Millis>,
}

#[must_use]
pub fn summarize(positions: &[Position], updated: Millis) -> PositionSummary {
    let mut s = PositionSummary {
        tracked: true,
        count: positions.len(),
        updated: Some(updated),
        ..PositionSummary::default()
    };
    for p in positions {
        let n = finite(p.notional);
        match p.side {
            Side::Long => s.long_usd += n,
            Side::Short => s.short_usd += n,
        }
        s.unrealized_pnl += finite(p.unrealized_pnl);
    }
    s.net_usd = s.long_usd - s.short_usd;
    let mut top: Vec<&Position> = positions.iter().collect();
    top.sort_by(|a, b| finite(b.notional).total_cmp(&finite(a.notional)));
    s.top = top
        .into_iter()
        .take(TOP_POSITIONS)
        .map(|p| TopPosition {
            coin: Arc::clone(&p.coin),
            side: p.side,
            notional: p.notional,
        })
        .collect();
    s
}

#[derive(Debug, Serialize)]
struct LeaderRow {
    /// 1 = highest 30-day PnL.
    rank: usize,
    #[serde(flatten)]
    stats: Labeled<TraderStats>,
    positions: PositionSummary,
}

#[derive(Debug, Deserialize)]
pub struct LimitQuery {
    limit: Option<i64>,
}

/// `GET /api/smart_money/leaderboard.json?limit=50`: smart wallets with
/// their currently tracked positions.
pub async fn leaderboard(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<LimitQuery>,
) -> ApiResult<Response> {
    let limit = validate::limit(q.limit, 50, MAX_SMART_TOP_N);
    let store = Arc::clone(&s.store);
    let rows = cached_rows(&s, "smart_leaderboard".to_owned(), move || {
        let smart = store.smart.read().rankings().smart.clone();
        let summaries: Vec<PositionSummary> = {
            let book = store.positions.read();
            smart
                .iter()
                .map(|t| {
                    book.account(&t.address)
                        .map_or_else(PositionSummary::default, |a| {
                            summarize(&a.positions, a.updated)
                        })
                })
                .collect()
        };
        let meta = wallet_meta(&store, smart.iter().map(|t| t.address));
        smart
            .into_iter()
            .zip(summaries)
            .enumerate()
            .map(|(i, (t, positions))| {
                let m = meta.get(&t.address);
                LeaderRow {
                    rank: i + 1,
                    stats: Labeled::new(t, m),
                    positions,
                }
            })
            .collect::<Vec<_>>()
    })
    .await?;
    Ok(json_response(to_json(&RowList::new(&rows, limit))?))
}

#[derive(Debug, Serialize)]
struct Signals {
    window: Window,
    count: usize,
    /// Largest `|smart_net_change_usd|` first.
    data: Vec<SmartSignal>,
    updated: Millis,
}

async fn signals(s: AppState, window: Window) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    cached_view(&s, format!("smart_signals|{}", window.label()), move || {
        let now = now_ms();
        let data = store.smart.read().signals(window, now);
        to_json(&Signals {
            window,
            count: data.len(),
            data,
            updated: now,
        })
    })
    .await
}

/// `GET /api/smart_money/signals_10m.json`.
pub async fn signals_10m(State(s): State<AppState>) -> ApiResult<Response> {
    signals(s, Window::M10).await
}

/// `GET /api/smart_money/signals_1h.json`.
pub async fn signals_1h(State(s): State<AppState>) -> ApiResult<Response> {
    signals(s, Window::H1).await
}

/// `GET /api/smart_money/signals_24h.json`.
pub async fn signals_24h(State(s): State<AppState>) -> ApiResult<Response> {
    signals(s, Window::H24).await
}
