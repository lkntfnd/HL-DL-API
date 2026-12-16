//! Live server-sent events from `Store::subscribe`.

use std::{convert::Infallible, time::Duration};

use axum::{
    Extension,
    extract::State,
    http::{HeaderValue, header::HeaderName},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use hldl_core::StreamEvent;
use serde::Deserialize;
use tokio_stream::wrappers::{BroadcastStream, errors::BroadcastStreamRecvError};

use crate::{
    app::AppState,
    auth::Identity,
    error::{ApiError, ApiResult},
    validate::ApiQuery,
};

pub const KEEP_ALIVE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topics {
    pub liquidations: bool,
    pub whales: bool,
    pub poly: bool,
}

/// Parses `topics=liquidations,whales,poly`. Empty or absent: all topics.
pub fn parse_topics(raw: Option<&str>) -> ApiResult<Topics> {
    let raw = raw.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return Ok(Topics {
            liquidations: true,
            whales: true,
            poly: true,
        });
    }
    let mut t = Topics {
        liquidations: false,
        whales: false,
        poly: false,
    };
    for part in raw
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .take(16)
    {
        match part {
            "liquidations" => t.liquidations = true,
            "whales" => t.whales = true,
            "poly" => t.poly = true,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_topic",
                    "topics must be a comma-separated subset of: liquidations, whales, poly",
                ));
            }
        }
    }
    Ok(t)
}

fn to_event(e: &StreamEvent, t: Topics) -> Option<Event> {
    let (name, ev) = match e {
        StreamEvent::Liquidation(l) if t.liquidations => {
            ("liquidation", Event::default().json_data(l))
        }
        StreamEvent::WhaleTrade(x) if t.whales => ("whale_trade", Event::default().json_data(x)),
        StreamEvent::PolyWhale(p) if t.poly => ("poly_whale", Event::default().json_data(p)),
        _ => return None,
    };
    match ev {
        Ok(ev) => Some(ev.event(name)),
        Err(e) => {
            tracing::error!(error = %e, "stream event serialization failed");
            None
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    topics: Option<String>,
}

/// `GET /api/stream?topics=liquidations,whales,poly`.
pub async fn stream(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiQuery(q): ApiQuery<StreamQuery>,
) -> ApiResult<Response> {
    let topics = parse_topics(q.topics.as_deref())?;
    let permit = s.limits.streams.acquire(id).ok_or_else(|| {
        ApiError::too_many(
            "too_many_streams",
            "too many open streams; close one and retry",
            Duration::from_secs(5),
        )
    })?;
    let rx = s.store.subscribe();
    let events = tokio_stream::StreamExt::filter_map(BroadcastStream::new(rx), move |item| {
        // The permit lives as long as the stream and frees its slot on drop.
        let _slot = &permit;
        let ev = match item {
            Ok(e) => to_event(&e, topics)?,
            Err(BroadcastStreamRecvError::Lagged(n)) => Event::default()
                .event("lagged")
                .data(format!("{{\"skipped\":{n}}}")),
        };
        Some(Ok::<_, Infallible>(ev))
    });
    let shutdown = {
        let s = s.clone();
        async move { s.shutdown_signal().await }
    };
    let events = futures_util::StreamExt::take_until(events, Box::pin(shutdown));
    let mut resp = Sse::new(events)
        .keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
        .into_response();
    // Tells nginx-style proxies not to buffer the stream.
    resp.headers_mut().insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );
    Ok(resp)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn topics() {
        let all = parse_topics(None).unwrap();
        assert!(all.liquidations && all.whales && all.poly);
        let one = parse_topics(Some("whales")).unwrap();
        assert!(!one.liquidations && one.whales && !one.poly);
        assert_eq!(
            parse_topics(Some("liquidations,bogus")).unwrap_err().code,
            "invalid_topic"
        );
    }
}
