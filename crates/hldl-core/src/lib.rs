//! Core domain model for HL-DL-API.
//!
//! Pure data structures with no network IO. Feeds write through [`Store`];
//! the HTTP layer reads from it. Every collection is bounded by time and count.

pub mod flow;
pub mod positions;
pub mod series;
pub mod store;
pub mod types;

pub use flow::{CoinFlow, CvdPoint, FlowBuckets, FlowSummary};
pub use positions::{PositionBook, WhaleInfo, WhaleRegistry};
pub use series::{RingWindow, Timestamped};
pub use store::{FeedHealth, FeedStatusBoard, Store, StoreConfig, StreamEvent};
pub use types::*;

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

/// Current wall-clock time in epoch milliseconds.
#[must_use]
pub fn now_ms() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| {
            Millis::try_from(d.as_millis()).unwrap_or(Millis::MAX)
        })
}
