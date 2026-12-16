//! Local request-weight budget (token bucket).
//!
//! The bucket refills continuously at `per_min / 60` weight per second and
//! holds at most half a minute of weight. With that burst size, any 60 s
//! window spends at most 1.5 x `per_min`; the default total of 800/min then
//! stays within Hyperliquid's 1200/min per IP even when every budget bursts.
//! Weight that is only known after the response (items returned) is charged
//! afterwards and may push the bucket into debt, which delays later requests.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Debug)]
pub(crate) struct TokenBucket {
    per_min: u32,
    capacity: f64,
    per_ms: f64,
    state: Mutex<State>,
}

#[derive(Debug)]
struct State {
    tokens: f64,
    last: Instant,
}

impl TokenBucket {
    pub(crate) fn new(per_min: u32) -> Self {
        Self::new_at(per_min, Instant::now())
    }

    pub(crate) fn new_at(per_min: u32, now: Instant) -> Self {
        let pm = f64::from(per_min);
        // Enough room for the heaviest single request (60) unless the whole
        // budget is smaller than that.
        let capacity = (pm / 2.0).max(pm.min(60.0));
        Self {
            per_min,
            capacity,
            per_ms: pm / 60_000.0,
            state: Mutex::new(State {
                tokens: capacity,
                last: now,
            }),
        }
    }

    pub(crate) fn per_min(&self) -> u32 {
        self.per_min
    }

    fn with_state<R>(&self, now: Instant, f: impl FnOnce(&mut State, f64) -> R) -> R {
        let mut st = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let elapsed = now.saturating_duration_since(st.last);
        st.last = st.last.max(now);
        st.tokens = elapsed_refill(st.tokens, elapsed, self.per_ms, self.capacity);
        f(&mut st, self.capacity)
    }

    pub(crate) fn try_acquire(&self, weight: u32) -> bool {
        self.try_acquire_at(weight, Instant::now())
    }

    pub(crate) fn try_acquire_at(&self, weight: u32, now: Instant) -> bool {
        let w = f64::from(weight);
        self.with_state(now, |st, _| {
            if st.tokens >= w {
                st.tokens -= w;
                true
            } else {
                false
            }
        })
    }

    /// Most tokens the bucket holds; debt is bounded by the same amount.
    pub(crate) fn capacity(&self) -> f64 {
        self.capacity
    }

    /// Take `weight` for a request whose total cost is estimated up front.
    /// The bucket may go into debt down to `-capacity`; `Err` carries the
    /// wait until the reservation would fit, or `None` if it never can.
    pub(crate) fn try_reserve(&self, weight: u32) -> Result<(), Option<Duration>> {
        self.try_reserve_at(weight, Instant::now())
    }

    pub(crate) fn try_reserve_at(&self, weight: u32, now: Instant) -> Result<(), Option<Duration>> {
        let w = f64::from(weight);
        let per_ms = self.per_ms;
        self.with_state(now, |st, cap| {
            if w > 2.0 * cap || per_ms <= 0.0 {
                return Err(None);
            }
            let floor = w - cap;
            if st.tokens >= floor {
                st.tokens -= w;
                Ok(())
            } else {
                let ms = ((floor - st.tokens) / per_ms).ceil();
                Err(Some(Duration::from_secs_f64(ms / 1000.0)))
            }
        })
    }

    /// Return unused reserved weight.
    pub(crate) fn refund(&self, weight: u32) {
        self.refund_at(weight, Instant::now());
    }

    pub(crate) fn refund_at(&self, weight: u32, now: Instant) {
        let w = f64::from(weight);
        self.with_state(now, |st, cap| {
            st.tokens = (st.tokens + w).min(cap);
        });
    }

    /// Charge weight that was only known after the request.
    pub(crate) fn charge(&self, weight: u32) {
        self.charge_at(weight, Instant::now());
    }

    pub(crate) fn charge_at(&self, weight: u32, now: Instant) {
        let w = f64::from(weight);
        self.with_state(now, |st, cap| {
            st.tokens = (st.tokens - w).max(-cap);
        });
    }

    pub(crate) fn remaining(&self) -> u32 {
        self.remaining_at(Instant::now())
    }

    pub(crate) fn remaining_at(&self, now: Instant) -> u32 {
        self.with_state(now, |st, _| {
            let t = st.tokens.max(0.0).floor();
            // Bounded by capacity, which came from a u32.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let r = t as u32;
            r
        })
    }
}

fn elapsed_refill(tokens: f64, elapsed: Duration, per_ms: f64, capacity: f64) -> f64 {
    let ms = elapsed.as_secs_f64() * 1000.0;
    (tokens + ms * per_ms).min(capacity)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_half_minute_burst() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(800, t0);
        assert_eq!(b.remaining_at(t0), 400);
        assert_eq!(b.per_min(), 800);
    }

    #[test]
    fn small_budget_still_fits_one_heavy_request() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(80, t0);
        assert_eq!(b.remaining_at(t0), 60);
        let tiny = TokenBucket::new_at(10, t0);
        assert_eq!(tiny.remaining_at(t0), 10);
        assert!(!tiny.try_acquire_at(20, t0));
    }

    #[test]
    fn acquire_spends_and_refills_over_time() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(600, t0); // 10 per second, capacity 300
        for _ in 0..15 {
            assert!(b.try_acquire_at(20, t0));
        }
        assert_eq!(b.remaining_at(t0), 0);
        assert!(!b.try_acquire_at(2, t0));
        let t1 = t0 + Duration::from_secs(2);
        assert_eq!(b.remaining_at(t1), 20);
        assert!(b.try_acquire_at(20, t1));
        assert!(!b.try_acquire_at(1, t1));
        // Never exceeds capacity.
        let t2 = t1 + Duration::from_secs(3600);
        assert_eq!(b.remaining_at(t2), 300);
    }

    #[test]
    fn post_hoc_charge_creates_debt() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(600, t0);
        b.charge_at(400, t0); // 300 - 400 = -100
        assert_eq!(b.remaining_at(t0), 0);
        assert!(!b.try_acquire_at(2, t0 + Duration::from_secs(10)));
        // -100 + 10/s * 12 s = 20
        assert!(b.try_acquire_at(20, t0 + Duration::from_secs(12)));
        // Debt is bounded at -capacity.
        b.charge_at(100_000, t0 + Duration::from_secs(12));
        assert_eq!(b.remaining_at(t0 + Duration::from_secs(72)), 300);
    }

    #[test]
    fn reservations_may_borrow_up_to_capacity() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(600, t0); // capacity 300, 10 per second
        assert_eq!(b.try_reserve_at(601, t0), Err(None));
        assert!(b.try_reserve_at(500, t0).is_ok()); // 300 - 500 = -200
        // A further 200 needs tokens >= -100: 10 s away.
        let wait = b
            .try_reserve_at(200, t0)
            .expect_err("refused")
            .expect("finite wait");
        assert_eq!(wait.as_secs(), 10);
        b.refund_at(450, t0); // -200 + 450 = 250
        assert_eq!(b.remaining_at(t0), 250);
        b.refund_at(1_000, t0);
        assert_eq!(b.remaining_at(t0), 300);
        assert_eq!(TokenBucket::new_at(0, t0).try_reserve_at(1, t0), Err(None));
    }

    #[test]
    fn zero_budget_never_admits() {
        let t0 = Instant::now();
        let b = TokenBucket::new_at(0, t0);
        assert!(!b.try_acquire_at(1, t0 + Duration::from_secs(600)));
        assert_eq!(b.remaining_at(t0), 0);
    }
}
