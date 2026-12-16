//! Short-lived caches. They protect the shared Hyperliquid request budget
//! and the in-memory store: concurrent identical requests coalesce into one
//! computation or upstream call (`try_get_with`), repeated requests inside
//! the TTL cost nothing, and upstream failures are remembered for 1 s so
//! retries do not hammer the upstream. Keys are built only from validated
//! parameters, and never from free-form numbers such as `min_usd` or `limit`
//! (those are applied after the cache).

use std::{fmt, future::Future, sync::Arc, time::Duration};

use bytes::Bytes;
use hldl_core::{Liquidation, PolyTrade, Position, Trade};
use hldl_sources::UserFill;
use moka::future::Cache;

use crate::{
    auth::Identity,
    error::{ApiError, ApiResult},
    limits::UpstreamQuota,
};

const MIB: u64 = 1024 * 1024;

/// Fills of one wallet from a start time, oldest first, de-duplicated.
#[derive(Debug, Default)]
pub struct FillSet {
    pub fills: Vec<UserFill>,
}

pub struct Caches {
    /// Fixed-key computed views (stats, totals, flow, prices), 1 s.
    pub views: Cache<String, Bytes>,
    /// Liquidations of one scope, window and coin, newest first, 1 s.
    pub liquidations: Cache<String, Arc<Vec<Liquidation>>>,
    /// Newest trades of one ring and coin (at most 5000), 1 s.
    pub trades: Cache<String, Arc<Vec<Trade>>>,
    /// Polymarket whale fills, newest first, 1 s.
    pub poly: Cache<String, Arc<Vec<PolyTrade>>>,
    /// Position lists (top per side, nearest to liquidation), 1 s.
    pub positions: Cache<String, Arc<Vec<Position>>>,
    /// `l2Book`, 1 s.
    pub orderbook: Cache<String, Bytes>,
    /// Clearinghouse state, open orders and parsed account snapshots, 2 s.
    pub account: Cache<String, Bytes>,
    /// Paged fills keyed by wallet and window start, 2 s.
    pub fills: Cache<String, Arc<FillSet>>,
    /// `candleSnapshot`, 10 s.
    pub candles: Cache<String, Bytes>,
    /// Upstream failures by proxy cache key, 1 s.
    pub negative: Cache<String, ApiError>,
}

impl fmt::Debug for Caches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Caches")
            .field("views", &self.views.entry_count())
            .field("liquidations", &self.liquidations.entry_count())
            .field("orderbook", &self.orderbook.entry_count())
            .field("account", &self.account.entry_count())
            .field("fills", &self.fills.entry_count())
            .field("candles", &self.candles.entry_count())
            .field("negative", &self.negative.entry_count())
            .finish_non_exhaustive()
    }
}

fn weigh(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX).max(1)
}

fn bytes_cache(ttl_ms: u64, max_bytes: u64) -> Cache<String, Bytes> {
    Cache::builder()
        .time_to_live(Duration::from_millis(ttl_ms))
        .max_capacity(max_bytes)
        .weigher(|k: &String, v: &Bytes| weigh(k.len() + v.len()))
        .build()
}

/// A cache of lists weighed by an estimated item size in bytes.
fn list_cache<T: Send + Sync + 'static>(
    max_bytes: u64,
    item_bytes: usize,
) -> Cache<String, Arc<Vec<T>>> {
    Cache::builder()
        .time_to_live(Duration::from_secs(1))
        .max_capacity(max_bytes)
        .weigher(move |k: &String, v: &Arc<Vec<T>>| {
            weigh(k.len() + v.len().saturating_mul(item_bytes))
        })
        .build()
}

impl Default for Caches {
    fn default() -> Self {
        Self::new()
    }
}

impl Caches {
    #[must_use]
    pub fn new() -> Self {
        Self {
            views: bytes_cache(1_000, 64 * MIB),
            liquidations: list_cache(256 * MIB, 160),
            trades: list_cache(64 * MIB, 200),
            poly: list_cache(64 * MIB, 300),
            positions: list_cache(32 * MIB, 200),
            orderbook: bytes_cache(1_000, 32 * MIB),
            account: bytes_cache(2_000, 64 * MIB),
            fills: Cache::builder()
                .time_to_live(Duration::from_secs(2))
                .max_capacity(128 * MIB)
                // Rough in-memory size of one parsed fill.
                .weigher(|k: &String, v: &Arc<FillSet>| {
                    weigh(k.len() + v.fills.len().saturating_mul(192))
                })
                .build(),
            candles: bytes_cache(10_000, 64 * MIB),
            negative: Cache::builder()
                .time_to_live(Duration::from_secs(1))
                .max_capacity(100_000)
                .build(),
        }
    }
}

/// Returns the cached value or runs `init` once for all concurrent callers.
pub async fn get_or_fetch<K, V, F>(cache: &Cache<K, V>, key: K, init: F) -> ApiResult<V>
where
    K: std::hash::Hash + Eq + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
    F: Future<Output = ApiResult<V>>,
{
    cache
        .try_get_with(key, init)
        .await
        .map_err(|e: Arc<ApiError>| ApiError::clone(&e))
}

/// An upstream call through `cache`.
///
/// Order: cached value, then a remembered failure (1 s), then the caller's
/// upstream quota (`need` is the weight of its first upstream call), then
/// one coalesced fetch. `fetch` returns its result and the weight it spent,
/// which is charged to the identity whose fetch ran. Keys must carry a
/// kind prefix because the failure cache is shared.
pub async fn proxied<V, F, Fut>(
    caches: &Caches,
    quota: &UpstreamQuota,
    id: Identity,
    cache: &Cache<String, V>,
    key: String,
    need: u32,
    fetch: F,
) -> ApiResult<V>
where
    V: Clone + Send + Sync + 'static,
    F: FnOnce() -> Fut,
    Fut: Future<Output = (ApiResult<V>, u32)>,
{
    if let Some(v) = cache.get(&key).await {
        return Ok(v);
    }
    if let Some(e) = caches.negative.get(&key).await {
        return Err(e);
    }
    quota.check(&id, need).map_err(|wait| {
        ApiError::too_many(
            "key_upstream_quota",
            "this API key has used its share of the upstream request budget; retry later",
            wait,
        )
    })?;
    let negative = caches.negative.clone();
    let failure_key = key.clone();
    get_or_fetch(cache, key, async move {
        let (result, spent) = fetch().await;
        quota.charge(&id, spent);
        if let Err(e) = &result {
            negative.insert(failure_key, e.clone()).await;
        }
        result
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[tokio::test]
    async fn concurrent_requests_coalesce_and_errors_are_not_cached() {
        let caches = Arc::new(Caches::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..16 {
            let caches = Arc::clone(&caches);
            let calls = Arc::clone(&calls);
            tasks.push(tokio::spawn(async move {
                get_or_fetch(&caches.orderbook, "BTC".to_owned(), async {
                    calls.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Ok(Bytes::from_static(b"{}"))
                })
                .await
            }));
        }
        for t in tasks {
            assert_eq!(t.await.unwrap().unwrap(), Bytes::from_static(b"{}"));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let err = get_or_fetch(&caches.orderbook, "ETH".to_owned(), async {
            Err::<Bytes, _>(ApiError::internal())
        })
        .await;
        assert!(err.is_err());
        let ok = get_or_fetch(&caches.orderbook, "ETH".to_owned(), async {
            Ok(Bytes::from_static(b"[]"))
        })
        .await;
        assert_eq!(ok.unwrap(), Bytes::from_static(b"[]"));
    }

    #[tokio::test]
    async fn proxied_remembers_failures_and_enforces_quota() {
        use crate::auth::KeyHash;

        let caches = Caches::new();
        let quota = UpstreamQuota::new(30.0);
        let a = Identity::Key(KeyHash([1; 32]));
        let b = Identity::Key(KeyHash([2; 32]));
        let calls = AtomicUsize::new(0);
        let fail = || async {
            calls.fetch_add(1, Ordering::SeqCst);
            (Err::<Bytes, _>(ApiError::internal()), 20)
        };
        for _ in 0..3 {
            let r = proxied(
                &caches,
                &quota,
                a,
                &caches.orderbook,
                "ob|BTC".into(),
                2,
                fail,
            )
            .await;
            assert_eq!(r.unwrap_err().code, "internal_error");
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1, "failure remembered");

        // `a` spent 20 of 30; a call needing 20 must wait, `b` is unaffected.
        let ok = || async { (Ok(Bytes::from_static(b"{}")), 20) };
        let r = proxied(
            &caches,
            &quota,
            a,
            &caches.orderbook,
            "ob|ETH".into(),
            20,
            ok,
        )
        .await;
        let e = r.unwrap_err();
        assert_eq!(e.code, "key_upstream_quota");
        assert!(e.retry_after.is_some());
        let r = proxied(
            &caches,
            &quota,
            b,
            &caches.orderbook,
            "ob|ETH".into(),
            20,
            ok,
        )
        .await;
        assert!(r.is_ok());
        // Cached now: `a` gets it without spending quota.
        let r = proxied(
            &caches,
            &quota,
            a,
            &caches.orderbook,
            "ob|ETH".into(),
            20,
            ok,
        )
        .await;
        assert!(r.is_ok());
    }
}
