//! Reconnect/retry delays: exponential from 1 s, capped at 60 s, plus up to
//! 25 % random jitter. A connection that stayed healthy for 60 s resets the
//! schedule.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(crate) const BASE: Duration = Duration::from_secs(1);
pub(crate) const MAX: Duration = Duration::from_secs(60);
pub(crate) const HEALTHY_AFTER: Duration = Duration::from_secs(60);
const JITTER: f64 = 0.25;

#[derive(Debug, Default)]
pub(crate) struct Backoff {
    attempt: u32,
}

impl Backoff {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn reset(&mut self) {
        self.attempt = 0;
    }

    /// Delay before the next attempt. `healthy_for` is how long the last
    /// connection (or run of successful polls) lasted.
    pub(crate) fn next_delay(&mut self, healthy_for: Duration) -> Duration {
        if healthy_for >= HEALTHY_AFTER {
            self.attempt = 0;
        }
        let base = Self::base_delay(self.attempt);
        self.attempt = self.attempt.saturating_add(1);
        base.mul_f64(1.0 + JITTER * unit_random())
    }

    /// Delay without jitter for attempt `n` (0-based).
    pub(crate) fn base_delay(n: u32) -> Duration {
        let factor = 1u64.checked_shl(n.min(16)).unwrap_or(u64::MAX);
        let secs = BASE.as_secs().saturating_mul(factor);
        Duration::from_secs(secs).min(MAX)
    }
}

/// Uniform-ish value in `[0, 1)`. Not cryptographic; only spreads reconnects.
pub(crate) fn unit_random() -> f64 {
    static STATE: AtomicU64 = AtomicU64::new(0);
    let mut x = STATE.load(Ordering::Relaxed);
    if x == 0 {
        x = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0x9E37_79B9_7F4A_7C15, |d| {
                u64::from(d.subsec_nanos()) ^ d.as_secs().rotate_left(32)
            })
            | 1;
    }
    // xorshift64
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    STATE.store(x, Ordering::Relaxed);
    #[allow(clippy::cast_precision_loss)]
    let v = (x >> 11) as f64 / (1u64 << 53) as f64;
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_doubles_and_caps() {
        let expect = [1, 2, 4, 8, 16, 32, 60, 60, 60];
        for (n, secs) in expect.iter().enumerate() {
            let n = u32::try_from(n).expect("small");
            assert_eq!(Backoff::base_delay(n), Duration::from_secs(*secs));
        }
        assert_eq!(Backoff::base_delay(u32::MAX), MAX);
    }

    #[test]
    fn delays_stay_within_bounds() {
        let mut b = Backoff::new();
        for n in 0..50u32 {
            let d = b.next_delay(Duration::ZERO);
            let base = Backoff::base_delay(n);
            assert!(d >= base, "attempt {n}: {d:?} < {base:?}");
            assert!(d <= base.mul_f64(1.0 + JITTER), "attempt {n}: {d:?}");
            assert!(d >= BASE && d <= MAX.mul_f64(1.0 + JITTER));
        }
    }

    #[test]
    fn healthy_period_resets() {
        let mut b = Backoff::new();
        for _ in 0..10 {
            b.next_delay(Duration::ZERO);
        }
        let d = b.next_delay(HEALTHY_AFTER);
        assert!(d < Duration::from_secs(2));
        b.next_delay(Duration::ZERO);
        b.reset();
        assert!(b.next_delay(Duration::ZERO) < Duration::from_secs(2));
    }

    #[test]
    fn random_is_in_unit_interval() {
        for _ in 0..10_000 {
            let v = unit_random();
            assert!((0.0..1.0).contains(&v));
        }
    }
}
