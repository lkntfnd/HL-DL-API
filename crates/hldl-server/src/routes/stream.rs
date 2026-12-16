//! Live server-sent events from `Store::subscribe`, plus batches of changed
//! mids computed once per second by one shared ticker.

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
    validate::{ApiQuery, coin_syntax_ok},
};

pub const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// Interval of `mids` events.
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
}

const TOPIC_NAMES: &str = "liquidations, whales, poly, large_trades, positions, hlp, mids";

/// Parses `topics=liquidations,whales,...`. Empty or absent: the original
/// three topics (`liquidations`, `whales`, `poly`); the others are opt-in.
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

/// Body of one `mids` event.
#[derive(Debug, Serialize)]
pub struct MidsBatch {
    pub time: Millis,
    /// Coins whose mid changed since the previous `mids` event, sorted.
    pub mids: Ordered<Coin, f64>,
}

/// Mids that differ from `last` (all of them on the first call), and
/// records them in `last`. Coins failing the coin syntax check (spot `@N`
/// keys) are skipped. `None` when nothing changed.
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

/// Serialized `mids` event data shared by every stream.
pub type MidsData = Arc<str>;

/// Buffered `mids` batches per subscriber before it counts as lagging.
const MIDS_BUFFER: usize = 16;

/// One ticker per server: every second it diffs the mids against the
/// previous tick once and broadcasts the serialized batch to every stream.
/// Started by the first `mids` subscriber; ticks without subscribers skip
/// the diff.
#[derive(Debug, Default)]
pub struct MidsHub {
    tx: OnceLock<broadcast::Sender<MidsData>>,
}

impl MidsHub {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// True once the shared ticker runs.
    #[must_use]
    pub fn started(&self) -> bool {
        self.tx.get().is_some()
    }

    /// Subscribes to the shared batches, starting the ticker on first use.
    /// Must be called inside the Tokio runtime.
    pub fn subscribe(&self, state: &AppState) -> broadcast::Receiver<MidsData> {
        self.tx
            .get_or_init(|| {
                let (tx, _) = broadcast::channel(MIDS_BUFFER);
                // Primed now, before the caller's snapshot: every later
                // change reaches the broadcast.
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
            // New subscribers start from a full snapshot, so a stale `last`
            // only makes the next batch larger, never wrong.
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
    // Subscribe before the snapshot so no change falls in between.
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
}

/// `GET /api/stream?topics=liquidations,whales,poly,large_trades,positions,hlp,mids`.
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
    let mids: EventStream = if topics.mids {
        mids_events(&s)
    } else {
        Box::pin(futures_util::stream::empty())
    };
    let shutdown = {
        let s = s.clone();
        async move { s.shutdown_signal().await }
    };
    let events = futures_util::stream::select(Box::pin(events) as EventStream, mids)
        .take_until(Box::pin(shutdown));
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
