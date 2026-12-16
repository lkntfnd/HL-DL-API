//! Prometheus metrics in the text exposition format (`HLDL_METRICS=true`).
//!
//! Request series are keyed by route template (never the raw path), so
//! their number is bounded by the routes the server defines.

use std::{collections::HashMap, fmt::Write as _, time::Instant};

use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderValue, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use hldl_core::now_ms;
use parking_lot::Mutex;

use crate::{app::AppState, error::ApiResult, routes::blocking};

/// Route label of requests that matched no route.
pub const UNMATCHED: &str = "<unmatched>";

#[derive(Clone, Copy, Debug, Default)]
struct RouteStats {
    /// Responses by status class 1xx..5xx.
    by_class: [u64; 5],
    count: u64,
    sum_secs: f64,
}

/// Request counters by route template.
#[derive(Debug, Default)]
pub struct Metrics {
    routes: Mutex<HashMap<String, RouteStats>>,
}

impl Metrics {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one response.
    pub fn record(&self, route: &str, status: u16, secs: f64) {
        let class = usize::from(status / 100).clamp(1, 5) - 1;
        let mut routes = self.routes.lock();
        let stats = match routes.get_mut(route) {
            Some(s) => s,
            None => routes.entry(route.to_owned()).or_default(),
        };
        stats.by_class[class] = stats.by_class[class].saturating_add(1);
        stats.count = stats.count.saturating_add(1);
        if secs.is_finite() {
            stats.sum_secs += secs.max(0.0);
        }
    }

    fn snapshot(&self) -> Vec<(String, RouteStats)> {
        let mut v: Vec<(String, RouteStats)> = self
            .routes
            .lock()
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }
}

/// Middleware: counts every response by route template and status class.
pub async fn track(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let route = req.extensions().get::<MatchedPath>().cloned();
    let start = Instant::now();
    let resp = next.run(req).await;
    s.metrics.record(
        route.as_ref().map_or(UNMATCHED, MatchedPath::as_str),
        resp.status().as_u16(),
        start.elapsed().as_secs_f64(),
    );
    resp
}

/// Escapes a label value (`\`, `"` and newlines).
#[must_use]
pub fn escape_label(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

fn header_line(out: &mut String, name: &str, kind: &str, help: &str) {
    let _ = writeln!(out, "# HELP {name} {help}");
    let _ = writeln!(out, "# TYPE {name} {kind}");
}

/// Sizes of the in-memory collections, one lock at a time.
fn store_sizes(s: &AppState) -> Vec<(&'static str, usize)> {
    let st = &s.store;
    vec![
        ("liquidations", st.liquidations.read().len()),
        ("trades", st.trades.read().len()),
        ("whale_trades", st.whale_trades.read().len()),
        ("large_trades", st.large_trades.read().len()),
        ("poly_trades", st.poly_trades.read().len()),
        ("position_changes", st.position_changes.read().len()),
        ("near_liq_snapshots", st.near_liq.read().len()),
        ("whale_wallets", st.whales.read().len()),
        ("tracked_accounts", st.positions.read().len()),
        ("mids", st.mids.read().len()),
        ("asset_ctxs", st.asset_ctxs.read().len()),
        ("predicted_funding", st.funding.read().len()),
        ("labels", st.labels.read().len()),
    ]
}

/// The full exposition text.
#[must_use]
pub fn render(s: &AppState) -> String {
    let mut out = String::with_capacity(8 * 1024);
    let routes = s.metrics.snapshot();
    const CLASSES: [&str; 5] = ["1xx", "2xx", "3xx", "4xx", "5xx"];

    header_line(
        &mut out,
        "hldl_http_requests_total",
        "counter",
        "HTTP responses by route template and status class.",
    );
    for (route, st) in &routes {
        let r = escape_label(route);
        for (class, n) in CLASSES.iter().zip(st.by_class) {
            if n > 0 {
                let _ = writeln!(
                    out,
                    "hldl_http_requests_total{{route=\"{r}\",status=\"{class}\"}} {n}"
                );
            }
        }
    }
    header_line(
        &mut out,
        "hldl_http_request_duration_seconds",
        "summary",
        "Time to response headers by route template.",
    );
    for (route, st) in &routes {
        let r = escape_label(route);
        let _ = writeln!(
            out,
            "hldl_http_request_duration_seconds_sum{{route=\"{r}\"}} {}",
            st.sum_secs
        );
        let _ = writeln!(
            out,
            "hldl_http_request_duration_seconds_count{{route=\"{r}\"}} {}",
            st.count
        );
    }

    let feeds = s.store.feeds.snapshot();
    let feed_series: [(&str, &str, &str); 4] = [
        (
            "hldl_feed_messages_total",
            "counter",
            "Messages received per feed.",
        ),
        ("hldl_feed_errors_total", "counter", "Errors per feed."),
        (
            "hldl_feed_reconnects_total",
            "counter",
            "Reconnects per feed.",
        ),
        (
            "hldl_feed_connected",
            "gauge",
            "1 when the feed is connected.",
        ),
    ];
    for (i, (name, kind, help)) in feed_series.iter().enumerate() {
        header_line(&mut out, name, kind, help);
        for f in &feeds {
            let v = match i {
                0 => f.messages,
                1 => f.errors,
                2 => f.reconnects,
                _ => u64::from(f.connected),
            };
            let _ = writeln!(out, "{name}{{feed=\"{}\"}} {v}", escape_label(f.name));
        }
    }

    header_line(
        &mut out,
        "hldl_upstream_budget_remaining",
        "gauge",
        "Hyperliquid request weight left in the proxy budget.",
    );
    let _ = writeln!(
        out,
        "hldl_upstream_budget_remaining {}",
        s.info.budget_remaining()
    );
    header_line(
        &mut out,
        "hldl_upstream_budget_per_min",
        "gauge",
        "Refill rate of the proxy budget per minute.",
    );
    let _ = writeln!(
        out,
        "hldl_upstream_budget_per_min {}",
        s.info.budget_per_min()
    );
    header_line(
        &mut out,
        "hldl_open_streams",
        "gauge",
        "Open server-sent event streams.",
    );
    let _ = writeln!(out, "hldl_open_streams {}", s.limits.streams.open());
    header_line(
        &mut out,
        "hldl_store_items",
        "gauge",
        "Items held per in-memory collection.",
    );
    for (name, n) in store_sizes(s) {
        let _ = writeln!(out, "hldl_store_items{{store=\"{name}\"}} {n}");
    }
    header_line(
        &mut out,
        "hldl_uptime_seconds",
        "gauge",
        "Seconds since the server started.",
    );
    let _ = writeln!(
        out,
        "hldl_uptime_seconds {}",
        (now_ms() - s.store.started).max(0) / 1_000
    );
    out
}

/// `GET /metrics` (authenticated; only with `HLDL_METRICS=true`).
pub async fn handler(State(s): State<AppState>) -> ApiResult<Response> {
    let body = blocking(move || render(&s)).await?;
    Ok((
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
        )],
        body,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_by_class_and_escapes() {
        let m = Metrics::new();
        m.record("/api/a", 200, 0.5);
        m.record("/api/a", 404, 0.25);
        m.record("/api/a", 999, f64::NAN);
        let snap = m.snapshot();
        assert_eq!(snap.len(), 1);
        let st = snap[0].1;
        assert_eq!(st.by_class, [0, 1, 0, 1, 1]);
        assert_eq!(st.count, 3);
        assert!((st.sum_secs - 0.75).abs() < 1e-9);
        assert_eq!(escape_label("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}
