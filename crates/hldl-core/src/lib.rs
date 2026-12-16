//! Core domain model for HL-DL-API: bounded in-memory state, no network IO.

pub mod buckets;
pub mod flow;
pub mod hlp;
pub mod market;
pub mod news;
pub mod positions;
pub mod series;
pub mod smart;
pub mod state;
pub mod store;
pub mod types;

pub use buckets::{PriceBucketLimits, PriceBuckets, Profile, ProfileRow};
pub use flow::{CoinFlow, CoinFlowBuckets, CvdPoint, FlowBucketRecord, FlowBuckets, FlowSummary};
pub use hlp::{HlpDeltaPoint, HlpFlip, HlpNet, HlpSentiment, HlpState, HlpStrategy, HlpSummary};
pub use market::{
    Bar, BarRecord, BarStore, CoinBars, CoinOiHistory, FundingVenue, OiChange, OiHistory, OiPoint,
    PredictedFunding,
};
pub use news::{NewsCategory, NewsItem, NewsSource, NewsStore, XFeed, XPost, XReason, XSort};
pub use positions::{
    ChangeKind, LiqLevel, NearLiqSnapshot, PositionBook, PositionChange, Tags, WhaleInfo,
    WhaleRegistry,
};
pub use series::{RingWindow, Timestamped};
pub use smart::{
    CohortNet, SmartMoney, SmartRankings, SmartSampleRecord, SmartSignal, TraderStats,
};
pub use state::{ImportReport, StateV1};
pub use store::{FeedHealth, FeedStatusBoard, Store, StoreConfig, StreamEvent};
pub use types::*;

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

#[must_use]
pub fn now_ms() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| {
            Millis::try_from(d.as_millis()).unwrap_or(Millis::MAX)
        })
}
