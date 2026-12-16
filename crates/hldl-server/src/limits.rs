//! Rate limits, the failed-auth guard, stream slots and load shedding.

use std::{
    collections::HashMap,
    fmt,
    net::IpAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
};
use governor::{
    DefaultDirectRateLimiter, DefaultKeyedRateLimiter, Quota, RateLimiter, clock::Clock,
};
use parking_lot::Mutex;
use tokio::sync::Semaphore;

use crate::{
    app::AppState,
    auth::Identity,
    config::{RateConfig, ServerConfig},
    error::ApiError,
    net::limiter_ip,
};

fn quota(r: RateConfig) -> Quota {
    Quota::per_minute(r.per_min).allow_burst(r.burst)
}

fn check<K>(limiter: &DefaultKeyedRateLimiter<K>, key: &K) -> Result<(), Duration>
where
    K: std::hash::Hash + Eq + Clone,
{
    limiter
        .check_key(key)
        .map_err(|nu| nu.wait_time_from(limiter.clock().now()))
}

pub struct Limits {
    identity: DefaultKeyedRateLimiter<Identity>,
    public: DefaultKeyedRateLimiter<IpAddr>,
    api_ip: DefaultKeyedRateLimiter<IpAddr>,
    auth_fail: DefaultKeyedRateLimiter<IpAddr>,
    auth_fail_global: DefaultDirectRateLimiter,
    pub upstream: UpstreamQuota,
    pub streams: Arc<StreamSlots>,
    pub concurrency: Arc<Semaphore>,
}

impl fmt::Debug for Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Limits")
            .field("identity_keys", &self.identity.len())
            .field("public_keys", &self.public.len())
            .field("api_ip_keys", &self.api_ip.len())
            .field("auth_fail_keys", &self.auth_fail.len())
            .finish_non_exhaustive()
    }
}

impl Limits {
    /// `proxy_weight_per_min` is the upstream budget of the proxy client.
    #[must_use]
    pub fn new(cfg: &ServerConfig, proxy_weight_per_min: u32) -> Self {
        Self {
            identity: RateLimiter::keyed(quota(cfg.rate)),
            public: RateLimiter::keyed(quota(cfg.public_rate)),
            api_ip: RateLimiter::keyed(quota(cfg.api_ip_rate)),
            auth_fail: RateLimiter::keyed(Quota::per_minute(cfg.auth_fail_per_min)),
            auth_fail_global: RateLimiter::direct(Quota::per_minute(cfg.auth_fail_global_per_min)),
            upstream: UpstreamQuota::new(
                f64::from(proxy_weight_per_min) * cfg.upstream_share_per_key,
            ),
            streams: Arc::new(StreamSlots::new(cfg.max_streams_per_key, cfg.max_streams)),
            concurrency: Arc::new(Semaphore::new(cfg.max_concurrency)),
        }
    }

    pub fn check_identity(&self, id: &Identity) -> Result<(), Duration> {
        check(&self.identity, id)
    }

    pub fn check_public(&self, ip: IpAddr) -> Result<(), Duration> {
        check(&self.public, &limiter_ip(ip))
    }

    pub fn check_api_ip(&self, ip: IpAddr) -> Result<(), Duration> {
        check(&self.api_ip, &limiter_ip(ip))
    }

    /// Counts a failed authentication against the client's budget and the
    /// global ceiling. `Err` means the attempt must get 429.
    pub fn record_auth_failure(&self, ip: IpAddr) -> Result<(), Duration> {
        let ip = limiter_ip(ip);
        check(&self.auth_fail, &ip).inspect_err(|_| {
            tracing::warn!(client_ip = %ip, "failed-auth limit reached");
        })?;
        self.auth_fail_global
            .check()
            .map_err(|nu| nu.wait_time_from(self.auth_fail_global.clock().now()))
            .inspect_err(|_| tracing::warn!("global failed-auth ceiling reached"))
    }

    /// Drops idle limiter state. Call periodically.
    pub fn housekeeping(&self) {
        for l in [&self.public, &self.api_ip, &self.auth_fail] {
            l.retain_recent();
            l.shrink_to_fit();
        }
        self.identity.retain_recent();
        self.identity.shrink_to_fit();
        self.upstream.housekeeping();
    }
}

/// Per-identity share of the proxy upstream budget, in request weight.
///
/// A request may start while the identity's balance covers its first call;
/// what it actually spent is deducted afterwards, so an identity exceeds its
/// share by at most one request and then waits until the debt is repaid.
#[derive(Debug)]
pub struct UpstreamQuota {
    capacity: f64,
    per_ms: f64,
    balances: Mutex<HashMap<Identity, (f64, Instant)>>,
}

impl UpstreamQuota {
    /// `per_min` weight per identity per minute; also the burst size.
    #[must_use]
    pub fn new(per_min: f64) -> Self {
        let per_min = if per_min.is_finite() {
            per_min.max(0.0)
        } else {
            0.0
        };
        Self {
            capacity: per_min,
            per_ms: per_min / 60_000.0,
            balances: Mutex::new(HashMap::new()),
        }
    }

    fn refilled(&self, entry: Option<&(f64, Instant)>, now: Instant) -> f64 {
        entry.map_or(self.capacity, |(tokens, last)| {
            let ms = now.saturating_duration_since(*last).as_secs_f64() * 1_000.0;
            (tokens + ms * self.per_ms).min(self.capacity)
        })
    }

    /// `Err(wait)` if `id` cannot afford `need` weight now. `need` is capped
    /// at the burst size so a large request is possible with a full balance.
    pub fn check(&self, id: &Identity, need: u32) -> Result<(), Duration> {
        let now = Instant::now();
        let need = f64::from(need).min(self.capacity);
        let balances = self.balances.lock();
        let tokens = self.refilled(balances.get(id), now);
        if self.capacity > 0.0 && tokens >= need {
            return Ok(());
        }
        if self.per_ms <= 0.0 {
            return Err(Duration::from_secs(60));
        }
        let ms = ((need - tokens) / self.per_ms).ceil().max(1.0);
        Err(Duration::from_secs_f64(ms / 1_000.0))
    }

    /// Deducts weight actually spent upstream by `id`.
    pub fn charge(&self, id: &Identity, weight: u32) {
        if weight == 0 {
            return;
        }
        let now = Instant::now();
        let mut balances = self.balances.lock();
        let tokens = self.refilled(balances.get(id), now);
        balances.insert(*id, (tokens - f64::from(weight), now));
    }

    /// Forgets identities whose balance is full again.
    pub fn housekeeping(&self) {
        let now = Instant::now();
        let mut balances = self.balances.lock();
        let full: Vec<Identity> = balances
            .iter()
            .filter(|(_, e)| self.refilled(Some(e), now) >= self.capacity)
            .map(|(k, _)| *k)
            .collect();
        for k in full {
            balances.remove(&k);
        }
    }
}

/// Per-identity rate limit for authenticated routes (runs after auth).
pub async fn identity_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let Some(id) = req.extensions().get::<Identity>().copied() else {
        return ApiError::internal().into_response();
    };
    match state.limits.check_identity(&id) {
        Ok(()) => next.run(req).await,
        Err(wait) => rate_limited(wait),
    }
}

/// Generous per-IP limit in front of authentication on API routes.
pub async fn api_ip_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let ip = state.client_ip(&req);
    match state.limits.check_api_ip(ip) {
        Ok(()) => next.run(req).await,
        Err(wait) => rate_limited(wait),
    }
}

/// Per-IP rate limit for public routes and unknown paths.
pub async fn public_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let ip = state.client_ip(&req);
    match state.limits.check_public(ip) {
        Ok(()) => next.run(req).await,
        Err(wait) => rate_limited(wait),
    }
}

pub fn rate_limited(wait: Duration) -> Response {
    ApiError::too_many("rate_limited", "rate limit exceeded; retry later", wait).into_response()
}

/// Fails fast with 503 when too many requests are in flight.
pub async fn load_shed(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let Ok(_permit) = state.limits.concurrency.clone().try_acquire_owned() else {
        return ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "overloaded",
            "server is at capacity; retry shortly",
        )
        .with_retry_after(Duration::from_secs(1))
        .into_response();
    };
    next.run(req).await
}

/// Counts open SSE streams per identity and globally.
#[derive(Debug)]
pub struct StreamSlots {
    per_key_max: usize,
    global_max: usize,
    global: AtomicUsize,
    per_key: Mutex<HashMap<Identity, usize>>,
}

impl StreamSlots {
    #[must_use]
    pub fn new(per_key_max: usize, global_max: usize) -> Self {
        Self {
            per_key_max,
            global_max,
            global: AtomicUsize::new(0),
            per_key: Mutex::new(HashMap::new()),
        }
    }

    /// Takes a slot, or `None` when either cap is reached.
    #[must_use]
    pub fn acquire(self: &Arc<Self>, id: Identity) -> Option<StreamPermit> {
        let mut per_key = self.per_key.lock();
        if self.global.load(Ordering::Acquire) >= self.global_max {
            return None;
        }
        let n = per_key.entry(id).or_insert(0);
        if *n >= self.per_key_max {
            return None;
        }
        *n += 1;
        self.global.fetch_add(1, Ordering::AcqRel);
        Some(StreamPermit {
            slots: Arc::clone(self),
            id,
        })
    }

    #[must_use]
    pub fn open(&self) -> usize {
        self.global.load(Ordering::Acquire)
    }
}

/// Releases its stream slot on drop.
#[derive(Debug)]
pub struct StreamPermit {
    slots: Arc<StreamSlots>,
    id: Identity,
}

impl Drop for StreamPermit {
    fn drop(&mut self) {
        let mut per_key = self.slots.per_key.lock();
        if let Some(n) = per_key.get_mut(&self.id) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                per_key.remove(&self.id);
            }
        }
        self.slots.global.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::auth::KeyHash;

    #[test]
    fn stream_slots_cap_and_release() {
        let slots = Arc::new(StreamSlots::new(2, 3));
        let a = Identity::Key(KeyHash([1; 32]));
        let b = Identity::Key(KeyHash([2; 32]));
        let p1 = slots.acquire(a).unwrap();
        let _p2 = slots.acquire(a).unwrap();
        assert!(slots.acquire(a).is_none(), "per-key cap");
        let _p3 = slots.acquire(b).unwrap();
        assert!(slots.acquire(b).is_none(), "global cap");
        drop(p1);
        assert_eq!(slots.open(), 2);
        assert!(slots.acquire(a).is_some());
    }

    #[test]
    fn auth_failures_per_ip_and_global() {
        let cfg = ServerConfig {
            auth_fail_per_min: std::num::NonZeroU32::new(2).unwrap(),
            auth_fail_global_per_min: std::num::NonZeroU32::new(3).unwrap(),
            ..ServerConfig::default()
        };
        let limits = Limits::new(&cfg, 200);
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        assert!(limits.record_auth_failure(ip).is_ok());
        assert!(limits.record_auth_failure(ip).is_ok());
        assert!(limits.record_auth_failure(ip).is_err(), "per-IP");
        let other: IpAddr = "192.0.2.2".parse().unwrap();
        assert!(limits.record_auth_failure(other).is_ok());
        let third: IpAddr = "192.0.2.3".parse().unwrap();
        assert!(limits.record_auth_failure(third).is_err(), "global ceiling");
    }

    #[test]
    fn upstream_quota_allows_one_overdraft_then_waits() {
        let q = UpstreamQuota::new(60.0); // 1 weight per second
        let a = Identity::Key(KeyHash([1; 32]));
        let b = Identity::Key(KeyHash([2; 32]));
        assert!(q.check(&a, 20).is_ok());
        q.charge(&a, 120); // 60 - 120 = -60
        let wait = q.check(&a, 2).unwrap_err();
        assert!((61..=63).contains(&wait.as_secs()), "{wait:?}");
        assert!(q.check(&b, 20).is_ok(), "other identities are unaffected");
        // Needs above the burst size are capped to it.
        assert!(q.check(&b, 10_000).is_ok());
        q.housekeeping();
        assert_eq!(q.balances.lock().len(), 1);
        assert!(UpstreamQuota::new(0.0).check(&a, 1).is_err());
    }
}
