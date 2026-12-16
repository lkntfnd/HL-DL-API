//! Typed async client for the HL-DL-API HTTP API and its live stream.
//! One method per endpoint on `Client`; parameters are validating builders in `params`.
//! Usage: see the crate README and `examples/`.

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
