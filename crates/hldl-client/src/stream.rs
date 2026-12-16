//! The live stream (`GET /api/stream`) as a typed `Stream` of [`Event`]s.

use std::{collections::VecDeque, pin::Pin, time::Duration};

use bytes::Bytes;
use futures_util::{
    Stream, StreamExt as _,
    stream::{self, BoxStream},
};
use hldl_core::{HlpFlip, Liquidation, PolyTrade, PositionChange, Trade};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    client::Client,
    error::{Error, Result},
    params::{Query, Topic, topics_param},
    sse::{SseMessage, SseParser},
    types::MidsBatch,
};

/// Longest wait the server's `Retry-After` may impose on a reconnect.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(300);

/// An event of the live stream. The `event:` name selects the variant.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Event {
    /// `liquidation`: a forced liquidation on any venue.
    Liquidation(Liquidation),
    /// `whale_trade`: a trade at or above the whale threshold.
    WhaleTrade(Trade),
    /// `large_trade`: a trade at or above the large-trade threshold.
    LargeTrade(Trade),
    /// `poly_whale`: a large Polymarket fill.
    PolyWhale(PolyTrade),
    /// `position_change`: a tracked wallet changed a position.
    PositionChange(PositionChange),
    /// `hlp_flip`: the HLP net delta changed sign.
    HlpFlip(HlpFlip),
    /// `mids`: changed mid prices.
    Mids(MidsBatch),
    /// `lagged`: this client fell behind and the server skipped events.
    Lagged {
        /// Events dropped.
        skipped: u64,
    },
    /// An event name this client does not know; `data` is the raw text.
    Unknown {
        /// The `event:` name (`message` when absent).
        name: String,
        /// The raw `data:` text.
        data: String,
    },
}

impl Event {
    /// The wire name of the event.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::Liquidation(_) => "liquidation",
            Self::WhaleTrade(_) => "whale_trade",
            Self::LargeTrade(_) => "large_trade",
            Self::PolyWhale(_) => "poly_whale",
            Self::PositionChange(_) => "position_change",
            Self::HlpFlip(_) => "hlp_flip",
            Self::Mids(_) => "mids",
            Self::Lagged { .. } => "lagged",
            Self::Unknown { name, .. } => name,
        }
    }
}

fn decode<T: DeserializeOwned>(m: &SseMessage) -> Result<T> {
    serde_json::from_str(&m.data).map_err(|source| Error::Decode {
        endpoint: format!(
            "/api/stream event {}",
            m.event.as_deref().unwrap_or("message")
        ),
        source,
    })
}

/// Turns one SSE message into an [`Event`].
///
/// # Errors
/// [`Error::Decode`] when the data does not match the event's type.
pub fn decode_event(m: &SseMessage) -> Result<Event> {
    Ok(match m.event.as_deref() {
        Some("liquidation") => Event::Liquidation(decode(m)?),
        Some("whale_trade") => Event::WhaleTrade(decode(m)?),
        Some("large_trade") => Event::LargeTrade(decode(m)?),
        Some("poly_whale") => Event::PolyWhale(decode(m)?),
        Some("position_change") => Event::PositionChange(decode(m)?),
        Some("hlp_flip") => Event::HlpFlip(decode(m)?),
        Some("mids") => Event::Mids(decode(m)?),
        Some("lagged") => {
            #[derive(Deserialize)]
            struct Lagged {
                skipped: u64,
            }
            Event::Lagged {
                skipped: decode::<Lagged>(m)?.skipped,
            }
        }
        other => Event::Unknown {
            name: other.unwrap_or("message").to_owned(),
            data: m.data.clone(),
        },
    })
}

/// A boxed stream of events. An `Err` item is either one undecodable event
/// ([`Error::is_decode`], the stream goes on) or the failure that ends the
/// stream.
pub type EventStream = BoxStream<'static, Result<Event>>;

type Body = Pin<Box<dyn Stream<Item = std::result::Result<Bytes, reqwest::Error>> + Send>>;

/// One open connection: body, parser and events not yet handed out.
struct Conn {
    body: Body,
    parser: SseParser,
    queue: VecDeque<Result<Event>>,
}

impl Conn {
    async fn open(client: &Client, topics: &[Topic]) -> Result<Self> {
        let mut query = Query::new();
        let names = topics_param(topics);
        if !names.is_empty() {
            query.push(("topics", names));
        }
        let resp = client.open_sse(&query).await?;
        Ok(Self {
            body: Box::pin(resp.bytes_stream()),
            parser: SseParser::new(),
            queue: VecDeque::new(),
        })
    }

    /// The next event, `None` when the server closed the stream.
    async fn next(&mut self) -> Option<Result<Event>> {
        loop {
            if let Some(item) = self.queue.pop_front() {
                return Some(item);
            }
            match self.body.next().await? {
                Err(e) => return Some(Err(Error::Http(e))),
                Ok(chunk) => match self.parser.feed(&chunk) {
                    Err(e) => return Some(Err(Error::Stream(e.to_string()))),
                    Ok(messages) => {
                        self.queue.extend(messages.iter().map(decode_event));
                    }
                },
            }
        }
    }
}

enum Single {
    Start(Client, Vec<Topic>),
    Open(Conn),
    Done,
}

async fn single_step(state: Single) -> Option<(Result<Event>, Single)> {
    let mut conn = match state {
        Single::Done => return None,
        Single::Open(c) => c,
        Single::Start(client, topics) => match Conn::open(&client, &topics).await {
            Ok(c) => c,
            Err(e) => return Some((Err(e), Single::Done)),
        },
    };
    match conn.next().await? {
        Ok(ev) => Some((Ok(ev), Single::Open(conn))),
        Err(e) if e.is_decode() => Some((Err(e), Single::Open(conn))),
        Err(e) => Some((Err(e), Single::Done)),
    }
}

/// Backoff of [`Client::stream_reconnecting`].
#[derive(Clone, Debug, PartialEq)]
pub struct ReconnectPolicy {
    /// Wait before the first retry (default 500 ms).
    pub initial_delay: Duration,
    /// Longest wait (default 30 s).
    pub max_delay: Duration,
    /// Growth of the wait per consecutive failure (default 2.0).
    pub multiplier: f64,
    /// Consecutive failures after which the stream gives up (default: never).
    pub max_retries: Option<u32>,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(30),
            multiplier: 2.0,
            max_retries: None,
        }
    }
}

impl ReconnectPolicy {
    /// The wait before retry number `attempt` (1 is the first retry) after a
    /// failure. A server `Retry-After` raises it, up to five minutes.
    #[must_use]
    pub fn delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        let exp = i32::try_from(attempt.saturating_sub(1)).unwrap_or(i32::MAX);
        let factor = if self.multiplier.is_finite() && self.multiplier >= 1.0 {
            self.multiplier
        } else {
            1.0
        };
        let secs = self.initial_delay.as_secs_f64() * factor.powi(exp);
        let capped = if secs.is_finite() {
            Duration::from_secs_f64(secs.max(0.0).min(self.max_delay.as_secs_f64()))
        } else {
            self.max_delay
        };
        capped.max(retry_after.unwrap_or_default().min(MAX_RETRY_AFTER))
    }

    /// `d` reduced by up to a fifth, so many clients do not retry in step.
    fn jittered(d: Duration) -> Duration {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.subsec_nanos());
        let cut = f64::from(nanos % 1_000) / 5_000.0; // 0.0 .. 0.2
        d.mul_f64(1.0 - cut)
    }
}

/// True for errors that retrying cannot fix (bad topic, bad key, bad input).
fn is_fatal(e: &Error) -> bool {
    match e {
        Error::Api { status, .. } => matches!(status, 400 | 401 | 403 | 404 | 405),
        Error::InvalidInput(_) | Error::TooLarge { .. } => true,
        Error::Http(e) => e.is_builder(),
        Error::Decode { .. } | Error::Stream(_) => false,
    }
}

struct Reconnecting {
    client: Client,
    topics: Vec<Topic>,
    policy: ReconnectPolicy,
    conn: Option<Conn>,
    /// Consecutive failures since the last event.
    failures: u32,
    wait: Option<Duration>,
    done: bool,
}

impl Reconnecting {
    /// Records a failure; false when the policy says to stop.
    fn fail(&mut self, e: &Error) -> bool {
        self.conn = None;
        self.failures += 1;
        if is_fatal(e) || self.policy.max_retries.is_some_and(|m| self.failures > m) {
            self.done = true;
            return false;
        }
        self.wait = Some(ReconnectPolicy::jittered(
            self.policy.delay(self.failures, e.retry_after()),
        ));
        true
    }
}

async fn reconnect_step(mut st: Reconnecting) -> Option<(Result<Event>, Reconnecting)> {
    loop {
        if st.done {
            return None;
        }
        if let Some(d) = st.wait.take() {
            tokio::time::sleep(d).await;
        }
        if st.conn.is_none() {
            match Conn::open(&st.client, &st.topics).await {
                Ok(c) => st.conn = Some(c),
                Err(e) => {
                    st.fail(&e);
                    return Some((Err(e), st));
                }
            }
        }
        let Some(conn) = st.conn.as_mut() else {
            continue;
        };
        match conn.next().await {
            Some(Ok(ev)) => {
                st.failures = 0;
                return Some((Ok(ev), st));
            }
            Some(Err(e)) if e.is_decode() => return Some((Err(e), st)),
            Some(Err(e)) => {
                st.fail(&e);
                return Some((Err(e), st));
            }
            None => {
                // The server closed the stream, as it does on shutdown.
                st.fail(&Error::Stream("the server closed the stream".to_owned()));
            }
        }
    }
}

impl Client {
    /// `GET /api/stream?topics=...`: one connection as a stream of events.
    /// The connection opens on the first poll. The stream ends after the
    /// first transport error or when the server closes it; use
    /// [`stream_reconnecting`](Self::stream_reconnecting) to survive that.
    /// No topic means the server's default (`liquidations`, `whales`, `poly`).
    ///
    /// ```no_run
    /// use futures_util::StreamExt as _;
    /// use hldl_client::{Client, Topic};
    ///
    /// # async fn run() -> Result<(), hldl_client::Error> {
    /// let client = Client::new("http://127.0.0.1:8080", "key")?;
    /// let mut events = client.stream(&[Topic::Liquidations, Topic::Whales]);
    /// while let Some(event) = events.next().await {
    ///     println!("{:?}", event?);
    /// }
    /// # Ok(()) }
    /// ```
    pub fn stream(&self, topics: &[Topic]) -> EventStream {
        stream::unfold(Single::Start(self.clone(), topics.to_vec()), single_step).boxed()
    }

    /// Like [`stream`](Self::stream), but reconnects with capped exponential
    /// backoff when the connection fails or the server closes it. Each failed
    /// attempt is also yielded as an `Err` item so the caller can log it; the
    /// stream goes on unless the error is fatal (bad topic, bad key) or
    /// `policy.max_retries` is used up, in which case it ends. Events sent
    /// while disconnected are lost.
    pub fn stream_reconnecting(&self, topics: &[Topic], policy: ReconnectPolicy) -> EventStream {
        let state = Reconnecting {
            client: self.clone(),
            topics: topics.to_vec(),
            policy,
            conn: None,
            failures: 0,
            wait: None,
            done: false,
        };
        stream::unfold(state, reconnect_step).boxed()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn m(event: Option<&str>, data: &str) -> SseMessage {
        SseMessage {
            event: event.map(str::to_owned),
            data: data.to_owned(),
            ..SseMessage::default()
        }
    }

    #[test]
    fn decodes_every_documented_event() {
        let liq = r#"{"exchange":"binance","coin":"BTC","side":"short","px":100000.0,"sz":2.0,"notional":200000.0,"time":1765890000000}"#;
        let trade = r#"{"coin":"ETH","side":"buy","px":4000.0,"sz":10.0,"notional":40000.0,"time":1765890000100,"tid":987654321}"#;
        let poly = r#"{"wallet":"0xabc","market":"Will it rain?","outcome":"Yes","side":"buy","price":0.5,"size":10000.0,"usd":5000.0,"time":1,"tx":"0xtx"}"#;
        let change = r#"{"address":"0x0123456789abcdef0123456789abcdef01234567","coin":"ETH","kind":"closed","size_before":-100.0,"size_after":0.0,"delta_usd":400000.0,"px":4000.0,"time":1765890000000}"#;
        let flip = r#"{"time":1765880000000,"from_delta_usd":1200000.0,"to_delta_usd":-300000.0,"btc_px":100000.0,"eth_px":4000.0}"#;
        let mids = r#"{"time":1765890001000,"mids":{"BTC":100000.5,"ETH":4000.1}}"#;

        assert!(matches!(
            decode_event(&m(Some("liquidation"), liq)).unwrap(),
            Event::Liquidation(l) if &*l.coin == "BTC"
        ));
        assert!(matches!(
            decode_event(&m(Some("whale_trade"), trade)).unwrap(),
            Event::WhaleTrade(t) if t.tid == 987_654_321
        ));
        assert!(matches!(
            decode_event(&m(Some("large_trade"), trade)).unwrap(),
            Event::LargeTrade(_)
        ));
        assert!(matches!(
            decode_event(&m(Some("poly_whale"), poly)).unwrap(),
            Event::PolyWhale(p) if p.usd == 5000.0
        ));
        assert!(matches!(
            decode_event(&m(Some("position_change"), change)).unwrap(),
            Event::PositionChange(c) if c.delta_usd == 400_000.0
        ));
        assert!(matches!(
            decode_event(&m(Some("hlp_flip"), flip)).unwrap(),
            Event::HlpFlip(f) if f.btc_px == Some(100_000.0)
        ));
        let Event::Mids(b) = decode_event(&m(Some("mids"), mids)).unwrap() else {
            panic!("not mids");
        };
        assert_eq!(b.mids.keys().collect::<Vec<_>>(), ["BTC", "ETH"]);
        assert_eq!(
            decode_event(&m(Some("lagged"), r#"{"skipped":12}"#)).unwrap(),
            Event::Lagged { skipped: 12 }
        );
    }

    #[test]
    fn unknown_events_are_kept_raw() {
        let e = decode_event(&m(Some("future_thing"), "{}")).unwrap();
        assert_eq!(e.name(), "future_thing");
        let e = decode_event(&m(None, "hello")).unwrap();
        assert_eq!(
            e,
            Event::Unknown {
                name: "message".into(),
                data: "hello".into()
            }
        );
    }

    #[test]
    fn bad_data_is_a_decode_error() {
        let e = decode_event(&m(Some("liquidation"), r#"{"coin":"BTC"}"#)).unwrap_err();
        assert!(e.is_decode(), "{e}");
        assert!(e.to_string().contains("liquidation"));
        assert!(decode_event(&m(Some("lagged"), "nope")).is_err());
    }

    #[test]
    fn event_serializes_with_name_and_data() {
        let e = Event::Lagged { skipped: 3 };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"event":"lagged","data":{"skipped":3}}"#
        );
        assert_eq!(e.name(), "lagged");
    }

    #[test]
    fn backoff_grows_and_is_capped() {
        let p = ReconnectPolicy::default();
        let ms = |a| p.delay(a, None).as_millis();
        assert_eq!(ms(1), 500);
        assert_eq!(ms(2), 1_000);
        assert_eq!(ms(3), 2_000);
        assert_eq!(ms(7), 30_000);
        assert_eq!(ms(8), 30_000);
        assert_eq!(ms(10_000), 30_000);
        assert_eq!(ms(u32::MAX), 30_000);
    }

    #[test]
    fn retry_after_raises_the_delay_within_bounds() {
        let p = ReconnectPolicy::default();
        assert_eq!(
            p.delay(1, Some(Duration::from_secs(10))),
            Duration::from_secs(10)
        );
        assert_eq!(
            p.delay(1, Some(Duration::from_millis(100))),
            Duration::from_millis(500)
        );
        assert_eq!(
            p.delay(1, Some(Duration::from_secs(86_400))),
            MAX_RETRY_AFTER
        );
    }

    #[test]
    fn nonsense_multipliers_do_not_shrink_or_panic() {
        for mult in [0.0, -3.0, f64::NAN, f64::INFINITY] {
            let p = ReconnectPolicy {
                multiplier: mult,
                ..ReconnectPolicy::default()
            };
            let d = p.delay(5, None);
            assert!(d >= Duration::from_millis(500) && d <= Duration::from_secs(30));
        }
    }

    #[test]
    fn jitter_only_shortens() {
        let d = Duration::from_secs(10);
        for _ in 0..50 {
            let j = ReconnectPolicy::jittered(d);
            assert!(j <= d && j >= Duration::from_secs(8), "{j:?}");
        }
    }

    #[test]
    fn fatal_errors() {
        let api = |status| Error::Api {
            status,
            code: "x".into(),
            message: "x".into(),
            retry_after: None,
        };
        assert!(is_fatal(&api(401)));
        assert!(is_fatal(&api(400)));
        assert!(!is_fatal(&api(429)));
        assert!(!is_fatal(&api(503)));
        assert!(is_fatal(&Error::InvalidInput("x".into())));
        assert!(!is_fatal(&Error::Stream("x".into())));
    }
}
