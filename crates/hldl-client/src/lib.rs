//! Typed async client for the HL-DL-API HTTP API and its live stream.
//!
//! ```no_run
//! use hldl_client::{Client, LiquidationQuery, Window};
//!
//! # async fn run() -> Result<(), hldl_client::Error> {
//! let client = Client::new("http://127.0.0.1:8080", std::env::var("HLDL_KEY").unwrap_or_default())?;
//! let liqs = client
//!     .all_liquidations(Window::H1, &LiquidationQuery::default().min_usd(50_000.0))
//!     .await?;
//! println!("{} liquidations, {:.0} USD", liqs.count, liqs.total_usd);
//! # Ok(()) }
//! ```
//!
//! Every endpoint of `docs/API.md` has one method on [`Client`]. Responses are
//! typed structs in [`types`]; domain objects the server serializes directly
//! are the `hldl-core` types. Parameters are small builder structs in
//! [`params`] that validate before a request is sent. The live stream is
//! [`Client::stream`] and [`Client::stream_reconnecting`].

pub mod params;
pub mod sse;
pub mod types;

mod client;
mod endpoints;
mod error;
mod ordered;
mod stream;

pub use client::{
    ApiKey, Client, ClientBuilder, DEFAULT_MAX_RESPONSE_BYTES, DEFAULT_STREAM_IDLE_TIMEOUT,
    DEFAULT_TIMEOUT,
};
pub use error::{Error, Result};
pub use hldl_core::{ChangeKind, Exchange, Side, Window};
pub use ordered::OrderedMap;
pub use params::{
    BarQuery, BuyersQuery, CandleQuery, ChangesQuery, FillsQuery, FlowQuery, FundingHistoryQuery,
    FundingSort, LevelsQuery, LiquidationQuery, LiquidationScope, Market, MoverBy, MoversQuery,
    NearLiquidationQuery, OiChangesQuery, PolyQuery, PositionsQuery, SignalWindow, SnapshotsQuery,
    Tag, Topic, TradeQuery,
};
pub use stream::{Event, EventStream, ReconnectPolicy, decode_event};
