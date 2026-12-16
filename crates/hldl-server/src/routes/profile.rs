//! Price buckets (volume profile) built from every Hyperliquid trade the server ingests.

use std::sync::Arc;

use axum::{extract::State, response::Response};
use hldl_core::{Coin, Millis, ProfileRow, Window, now_ms};
use serde::{Deserialize, Serialize};

use super::cached_view;
use crate::{
    app::AppState,
    error::{ApiResult, to_json},
    validate::{self, ApiPath, ApiQuery},
};

pub const WINDOWS: &[Window] = &[Window::M15, Window::H1, Window::H4, Window::H24];

#[derive(Debug, Deserialize)]
pub struct ProfileQuery {
    window: Option<String>,
    buckets: Option<i64>,
}

#[derive(Debug, Serialize)]
struct VolumeProfile {
    coin: Coin,
    window: &'static str,
    mark: Option<f64>,
    bucket_size: f64,
    covered_from: Option<Millis>,
    rows: Vec<ProfileRow>,
}

/// `GET /api/volume_profile/{coin}?window=15m|1h|4h|24h&buckets=10..200`: rows price ascending, `price` is the bucket's low edge.
pub async fn volume_profile(
    State(s): State<AppState>,
    ApiPath(coin): ApiPath<String>,
    ApiQuery(q): ApiQuery<ProfileQuery>,
) -> ApiResult<Response> {
    let coin = validate::coin(&s.store, &coin)?;
    let window = match validate::non_empty(q.window.as_deref()) {
        Some(w) => validate::window(w, WINDOWS)?,
        None => Window::H1,
    };
    let buckets = validate::int_in("buckets", q.buckets, 50, 10, 200)?;
    let store = Arc::clone(&s.store);
    let key = format!("vprof|{coin}|{}|{buckets}", window.label());
    cached_view(&s, key, move || {
        let now = now_ms();
        let profile = store.price_buckets.read().profile(
            &coin,
            window.as_ms(),
            now,
            usize::try_from(buckets).unwrap_or(50),
        );
        let mark = store
            .asset_ctxs
            .read()
            .get(&coin)
            .map(|c| c.mark_px)
            .or_else(|| store.mids.read().get(&coin).copied())
            .filter(|p| p.is_finite() && *p > 0.0);
        to_json(&VolumeProfile {
            coin,
            window: window.label(),
            mark,
            bucket_size: profile.bucket_size,
            covered_from: profile.covered_from,
            rows: profile.rows,
        })
    })
    .await
}
