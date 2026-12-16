//! Order flow imbalance and cumulative volume delta.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{Coin, CvdPoint, FlowSummary, Millis, Window, now_ms};
use serde::{Deserialize, Serialize};

use super::{Ordered, blocking};
use crate::{
    app::AppState,
    cache::get_or_fetch,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiPath, ApiQuery},
};

#[derive(Debug, Serialize)]
struct OrderFlow {
    windows: Ordered<&'static str, FlowSummary>,
    updated: Millis,
}

/// `GET /api/orderflow.json`: flow summary for every imbalance window.
pub async fn orderflow(State(s): State<AppState>) -> ApiResult<Response> {
    let store = Arc::clone(&s.store);
    let body = get_or_fetch(&s.caches.views, "orderflow".to_owned(), async move {
        blocking(move || {
            let now = now_ms();
            let windows = {
                let flow = store.flow.read();
                Window::IMBALANCE
                    .iter()
                    .map(|w| (w.label(), flow.summary(*w, now, None)))
                    .collect()
            };
            to_json(&OrderFlow {
                windows: Ordered(windows),
                updated: now,
            })
        })
        .await?
    })
    .await?;
    Ok(json_response(body))
}

/// `GET /api/imbalance/{window}.json`.
pub async fn imbalance(
    State(s): State<AppState>,
    ApiPath(file): ApiPath<String>,
) -> ApiResult<Response> {
    let window = validate::window_file(&file, Window::IMBALANCE)?;
    let store = Arc::clone(&s.store);
    let key = format!("imbalance|{}", window.label());
    let body = get_or_fetch(&s.caches.views, key, async move {
        blocking(move || {
            let summary = store.flow.read().summary(window, now_ms(), None);
            to_json(&summary)
        })
        .await?
    })
    .await?;
    Ok(json_response(body))
}

#[derive(Debug, Deserialize)]
pub struct CvdQuery {
    window: Option<String>,
}

#[derive(Debug, Serialize)]
struct Cvd {
    coin: Coin,
    window: Window,
    /// Per minute, oldest first.
    points: Vec<CvdPoint>,
    updated: Millis,
}

/// `GET /api/cvd/{coin}?window=1h`.
pub async fn cvd(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<CvdQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let window = match validate::non_empty(q.window.as_deref()) {
        Some(w) => validate::window(w, Window::IMBALANCE)?,
        None => Window::H1,
    };
    let store = Arc::clone(&s.store);
    let key = format!("cvd|{coin}|{}", window.label());
    let body = get_or_fetch(&s.caches.views, key, async move {
        let now = now_ms();
        let points = store.flow.read().cvd(&coin, window, now);
        to_json(&Cvd {
            coin,
            window,
            points,
            updated: now,
        })
    })
    .await?;
    Ok(json_response(body))
}
