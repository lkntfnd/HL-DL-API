//! Server-sent events from `Store::subscribe` plus shared per-second mids batches.

use std::{
    collections::HashMap,
    convert::Infallible,
    pin::Pin,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Extension,
    extract::State,
    http::{HeaderValue, header::HeaderName},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::{Stream, StreamExt as _};
use hldl_core::{Coin, Millis, Store, StreamEvent, now_ms};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tokio_stream::wrappers::{BroadcastStream, errors::BroadcastStreamRecvError};

use super::Ordered;
use crate::{
    app::AppState,
    auth::Identity,
    error::{ApiError, ApiResult},
    limits::ClientId,
    notify::NotifyEvent,
    validate::{ApiQuery, coin_syntax_ok, non_empty},
};

pub const KEEP_ALIVE: Duration = Duration::from_secs(15);
pub const MIDS_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Topics {
    pub liquidations: bool,
    pub whales: bool,
    pub poly: bool,
    pub large_trades: bool,
    pub positions: bool,
    pub hlp: bool,
    pub mids: bool,
    pub news: bool,
    pub x: bool,
    pub price_alerts: bool,
}

const TOPIC_NAMES: &str =
    "liquidations, whales, poly, large_trades, positions, hlp, mids, news, x, price_alerts";

pub fn parse_topics(raw: Option<&str>) -> ApiResult<Topics> {
    let raw = raw.map(str::trim).unwrap_or("");
    if raw.is_empty() {
        return Ok(Topics {
            liquidations: true,
            whales: true,
            poly: true,
            ..Topics::default()
        });
    }
    let mut t = Topics::default();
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
            "large_trades" => t.large_trades = true,
            "positions" => t.positions = true,
            "hlp" => t.hlp = true,
            "mids" => t.mids = true,
            "news" => t.news = true,
            "x" => t.x = true,
            "price_alerts" => t.price_alerts = true,
            _ => {
                return Err(ApiError::bad_request(
                    "invalid_topic",
                    format!("topics must be a comma-separated subset of: {TOPIC_NAMES}"),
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
        StreamEvent::LargeTrade(x) if t.large_trades => {
            ("large_trade", Event::default().json_data(x))
        }
        StreamEvent::PolyWhale(p) if t.poly => ("poly_whale", Event::default().json_data(p)),
        StreamEvent::PositionChange(c) if t.positions => {
            ("position_change", Event::default().json_data(c))
        }
        StreamEvent::HlpFlip(f) if t.hlp => ("hlp_flip", Event::default().json_data(f)),
        StreamEvent::News(n) if t.news => ("news", Event::default().json_data(n)),
        StreamEvent::XPost(p) if t.x => ("x_post", Event::default().json_data(p)),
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

#[derive(Serialize)]
struct Changed {
    time: Millis,
}

fn notify_event(e: &NotifyEvent) -> Option<Event> {
    let (name, ev) = match e {
        NotifyEvent::PriceAlert(f) => ("price_alert", Event::default().json_data(f)),
        NotifyEvent::PriceAlertsChanged { time } => (
            "price_alerts_changed",
            Event::default().json_data(Changed { time: *time }),
        ),
    };
    match ev {
        Ok(ev) => Some(ev.event(name)),
        Err(e) => {
            tracing::error!(error = %e, "price alert event serialization failed");
            None
        }
    }
}

fn price_alert_events(state: &AppState) -> EventStream {
    let Some(n) = state.notify.as_ref() else {
        return Box::pin(futures_util::stream::empty());
    };
    let events = tokio_stream::StreamExt::filter_map(BroadcastStream::new(n.subscribe()), |item| {
        let ev = match item {
            Ok(e) => notify_event(&e)?,
            Err(BroadcastStreamRecvError::Lagged(n)) => Event::default()
                .event("lagged")
                .data(format!("{{\"skipped\":{n}}}")),
        };
        Some(Ok::<_, Infallible>(ev))
    });
    Box::pin(events)
}

#[derive(Debug, Serialize)]
pub struct MidsBatch {
    pub time: Millis,
    pub mids: Ordered<Coin, f64>,
}

pub fn changed_mids(
    store: &Store,
    last: &mut HashMap<Coin, f64>,
    now: Millis,
) -> Option<MidsBatch> {
    let mut changed: Vec<(Coin, f64)> = {
        let mids = store.mids.read();
        mids.iter()
            .filter(|(c, px)| px.is_finite() && coin_syntax_ok(c) && last.get(*c) != Some(*px))
            .map(|(c, px)| (Arc::clone(c), *px))
            .collect()
    };
    if changed.is_empty() {
        return None;
    }
    for (c, px) in &changed {
        last.insert(Arc::clone(c), *px);
    }
    changed.sort_by(|a, b| a.0.cmp(&b.0));
    Some(MidsBatch {
        time: now,
        mids: Ordered(changed),
    })
}

type EventStream = Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>>;

pub type MidsData = Arc<str>;

const MIDS_BUFFER: usize = 16;

#[derive(Debug, Default)]
pub struct MidsHub {
    tx: OnceLock<broadcast::Sender<MidsData>>,
}

impl MidsHub {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn started(&self) -> bool {
        self.tx.get().is_some()
    }

    pub fn subscribe(&self, state: &AppState) -> broadcast::Receiver<MidsData> {
        self.tx
            .get_or_init(|| {
                let (tx, _) = broadcast::channel(MIDS_BUFFER);
                let mut last = HashMap::new();
                let _ = changed_mids(&state.store, &mut last, now_ms());
                tokio::spawn(run_mids_ticker(state.clone(), tx.clone(), last));
                tx
            })
            .subscribe()
    }
}

fn serialize_batch(batch: &MidsBatch) -> Option<MidsData> {
    match serde_json::to_string(batch) {
        Ok(s) => Some(Arc::from(s)),
        Err(e) => {
            tracing::error!(error = %e, "mids batch serialization failed");
            None
        }
    }
}

async fn run_mids_ticker(
    state: AppState,
    tx: broadcast::Sender<MidsData>,
    mut last: HashMap<Coin, f64>,
) {
    let mut tick = tokio::time::interval(MIDS_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let shutdown = state.shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = &mut shutdown => return,
        }
        if tx.receiver_count() == 0 {
            continue;
        }
        if let Some(data) = changed_mids(&state.store, &mut last, now_ms())
            .as_ref()
            .and_then(serialize_batch)
        {
            let _ = tx.send(data);
        }
    }
}

fn mids_event(data: &str) -> Event {
    Event::default().event("mids").data(data)
}

/// A full snapshot first, then the shared per-second batches.
fn mids_events(state: &AppState) -> EventStream {
    let rx = state.mids.subscribe(state);
    let first = changed_mids(&state.store, &mut HashMap::new(), now_ms())
        .as_ref()
        .and_then(serialize_batch)
        .map(|d| Ok(mids_event(&d)));
    let batches = BroadcastStream::new(rx).map(|item| {
        Ok(match item {
            Ok(d) => mids_event(&d),
            Err(BroadcastStreamRecvError::Lagged(n)) => Event::default()
                .event("lagged")
                .data(format!("{{\"skipped\":{n}}}")),
        })
    });
    Box::pin(futures_util::stream::iter(first).chain(batches))
}

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    topics: Option<String>,
    client: Option<String>,
}

fn parse_client(raw: Option<&str>) -> ApiResult<Option<ClientId>> {
    non_empty(raw)
        .map(|c| {
            ClientId::parse(c).ok_or_else(|| {
                ApiError::bad_request(
                    "invalid_param",
                    "client must be 8-64 characters of A-Z, a-z, 0-9, _ and -",
                )
            })
        })
        .transpose()
}

/// `GET /api/stream?topics=liquidations,whales,poly,large_trades,positions,hlp,mids,news,x,price_alerts&client=<id>`.
/// A new stream with the `client` of an open stream of the same key replaces that stream.
pub async fn stream(
    State(s): State<AppState>,
    Extension(id): Extension<Identity>,
    ApiQuery(q): ApiQuery<StreamQuery>,
) -> ApiResult<Response> {
    let topics = parse_topics(q.topics.as_deref())?;
    let client = parse_client(q.client.as_deref())?;
    let mut permit = s.limits.streams.acquire(id, client).ok_or_else(|| {
        ApiError::too_many(
            "too_many_streams",
            "too many open streams; close one and retry",
            Duration::from_secs(5),
        )
    })?;
    let replaced = permit.replaced();
    let rx = s.store.subscribe();
    let events = tokio_stream::StreamExt::filter_map(BroadcastStream::new(rx), move |item| {
        let _slot = &permit;
        let ev = match item {
            Ok(e) => to_event(&e, topics)?,
            Err(BroadcastStreamRecvError::Lagged(n)) => Event::default()
                .event("lagged")
                .data(format!("{{\"skipped\":{n}}}")),
        };
        Some(Ok::<_, Infallible>(ev))
    });
    let mids: EventStream = if topics.mids {
        mids_events(&s)
    } else {
        Box::pin(futures_util::stream::empty())
    };
    let prices: EventStream = if topics.price_alerts {
        price_alert_events(&s)
    } else {
        Box::pin(futures_util::stream::empty())
    };
    let end = {
        let s = s.clone();
        async move {
            tokio::select! {
                () = s.shutdown_signal() => {}
                () = replaced => {}
            }
        }
    };
    // An immediate frame flushes the headers through buffering proxies before the first event.
    let opened = futures_util::stream::once(std::future::ready(Ok::<_, Infallible>(
        Event::default().comment("open"),
    )));
    let events = opened
        .chain(futures_util::stream::select(
            futures_util::stream::select(Box::pin(events) as EventStream, mids),
            prices,
        ))
        .take_until(Box::pin(end));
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
    use hldl_core::StoreConfig;

    use super::*;

    #[test]
    fn topics() {
        let def = parse_topics(None).unwrap();
        assert!(def.liquidations && def.whales && def.poly);
        assert!(!def.large_trades && !def.positions && !def.hlp && !def.mids);
        assert!(!def.news && !def.x && !def.price_alerts);
        let alerts = parse_topics(Some("price_alerts")).unwrap();
        assert!(alerts.price_alerts && !alerts.liquidations);
        let feeds = parse_topics(Some("news,x")).unwrap();
        assert!(feeds.news && feeds.x && !feeds.liquidations);
        let one = parse_topics(Some("whales")).unwrap();
        assert!(!one.liquidations && one.whales && !one.poly);
        let new = parse_topics(Some("large_trades, positions,hlp,mids")).unwrap();
        assert!(new.large_trades && new.positions && new.hlp && new.mids && !new.whales);
        assert_eq!(
            parse_topics(Some("liquidations,bogus")).unwrap_err().code,
            "invalid_topic"
        );
    }

    #[test]
    fn mids_are_batched_by_change() {
        let store = Store::new(StoreConfig::default());
        let mut last = HashMap::new();
        assert!(changed_mids(&store, &mut last, 1).is_none(), "no mids yet");
        store.set_mids([
            (Coin::from("ETH"), 2.0),
            (Coin::from("BTC"), 1.0),
            (Coin::from("@107"), 9.0),
        ]);
        let first = changed_mids(&store, &mut last, 2).unwrap();
        let coins: Vec<&str> = first.mids.0.iter().map(|(c, _)| &**c).collect();
        assert_eq!(coins, ["BTC", "ETH"], "first batch has every coin, sorted");
        assert!(
            changed_mids(&store, &mut last, 3).is_none(),
            "nothing changed"
        );
        store.set_mids([(Coin::from("ETH"), 2.5), (Coin::from("BTC"), 1.0)]);
        let next = changed_mids(&store, &mut last, 4).unwrap();
        assert_eq!(next.mids.0, vec![(Coin::from("ETH"), 2.5)]);
        assert_eq!(next.time, 4);
    }
}
