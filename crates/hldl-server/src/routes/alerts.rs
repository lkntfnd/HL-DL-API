//! Read-only views of the alerts engine (`HLDL_ALERTS_FILE`). With alerts
//! off every endpoint answers 200 with `"enabled": false` and empty lists.

use axum::{extract::State, response::Response};
use hldl_alerts::{AlertStats, ChannelSummary, FiredAlert, RECENT_MAX, RuleSummary};
use hldl_core::{Millis, now_ms};
use serde::{Deserialize, Serialize};

use crate::{
    app::AppState,
    error::{ApiResult, json_response, to_json},
    validate::{self, ApiQuery},
};

#[derive(Debug, Serialize)]
struct Rules {
    enabled: bool,
    /// In file order. No secrets and no URLs.
    rules: Vec<RuleSummary>,
    /// Name, kind and limits only.
    channels: Vec<ChannelSummary>,
}

/// `GET /api/alerts/rules.json`.
pub async fn rules(State(s): State<AppState>) -> ApiResult<Response> {
    let body = match &s.alerts {
        Some(a) => Rules {
            enabled: true,
            rules: a.rules(),
            channels: a.channels(),
        },
        None => Rules {
            enabled: false,
            rules: Vec::new(),
            channels: Vec::new(),
        },
    };
    Ok(json_response(to_json(&body)?))
}

#[derive(Debug, Deserialize)]
pub struct RecentQuery {
    limit: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Recent {
    enabled: bool,
    count: usize,
    /// Newest first.
    data: Vec<FiredAlert>,
    updated: Millis,
}

/// `GET /api/alerts/recent.json?limit=100` (1..=1000).
pub async fn recent(
    State(s): State<AppState>,
    ApiQuery(q): ApiQuery<RecentQuery>,
) -> ApiResult<Response> {
    let limit = validate::limit(q.limit, 100, RECENT_MAX);
    let data = s.alerts.as_ref().map_or_else(Vec::new, |a| a.recent(limit));
    Ok(json_response(to_json(&Recent {
        enabled: s.alerts.is_some(),
        count: data.len(),
        data,
        updated: now_ms(),
    })?))
}

#[derive(Debug, Serialize)]
struct Stats {
    enabled: bool,
    #[serde(flatten)]
    stats: AlertStats,
    updated: Millis,
}

/// `GET /api/alerts/stats.json`: engine and per-channel delivery counters.
pub async fn stats(State(s): State<AppState>) -> ApiResult<Response> {
    Ok(json_response(to_json(&Stats {
        enabled: s.alerts.is_some(),
        stats: s
            .alerts
            .as_ref()
            .map(hldl_alerts::Alerts::stats)
            .unwrap_or_default(),
        updated: now_ms(),
    })?))
}
