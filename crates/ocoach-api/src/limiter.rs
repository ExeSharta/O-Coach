//! One shared token bucket for every API call O!Coach makes.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::{ApiError, Result};

pub const PER_MINUTE: u32 = 60;
pub const MIN_SPACING: Duration = Duration::from_millis(1000);
pub const REST_AFTER_429: Duration = Duration::from_secs(60);

#[derive(Debug)]
struct State {
    /// Send times in the last minute.
    sent: Vec<Instant>,
    resting_until: Option<Instant>,
}

#[derive(Debug)]
pub struct RateLimiter {
    state: Mutex<State>,
    per_minute: u32,
    spacing: Duration,
}

#[derive(Clone, Debug, Serialize, ts_rs::TS, serde::Deserialize)]
pub struct Budget {
    pub used_last_minute: u32,
    pub limit_per_minute: u32,
    /// Milliseconds until requests are allowed again, if resting after a 429.
    #[ts(type = "number | null")]
    pub resting_ms: Option<u64>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(PER_MINUTE, MIN_SPACING)
    }
}

impl RateLimiter {
    pub fn new(per_minute: u32, spacing: Duration) -> Self {
        Self { state: Mutex::new(State { sent: Vec::new(), resting_until: None }), per_minute, spacing }
    }

    /// Time to wait before the next request may go out, or `Err` while resting.
    fn reserve(&self, now: Instant) -> Result<Option<Duration>> {
        let mut s = self.state.lock().expect("limiter lock");
        if let Some(until) = s.resting_until {
            if now < until {
                return Err(ApiError::RateLimited);
            }
            s.resting_until = None;
        }
        s.sent.retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        let mut wait = Duration::ZERO;
        if let Some(last) = s.sent.last() {
            wait = (*last + self.spacing).saturating_duration_since(now);
        }
        if s.sent.len() as u32 >= self.per_minute {
            let oldest = s.sent[s.sent.len() - self.per_minute as usize];
            let free_at = oldest + Duration::from_secs(60);
            wait = wait.max(free_at.saturating_duration_since(now));
        }
        // Reserve the slot now so concurrent callers queue behind it.
        s.sent.push(now + wait);
        s.sent.sort();
        Ok(if wait.is_zero() { None } else { Some(wait) })
    }

    pub async fn acquire(&self) -> Result<()> {
        if let Some(wait) = self.reserve(Instant::now())? {
            tokio::time::sleep(wait).await;
        }
        Ok(())
    }

    pub fn rest_after_429(&self) {
        let mut s = self.state.lock().expect("limiter lock");
        s.resting_until = Some(Instant::now() + REST_AFTER_429);
    }

    pub fn budget(&self) -> Budget {
        let now = Instant::now();
        let s = self.state.lock().expect("limiter lock");
        Budget {
            used_last_minute: s.sent.iter().filter(|t| **t <= now && now.duration_since(**t) < Duration::from_secs(60)).count() as u32,
            limit_per_minute: self.per_minute,
            resting_ms: s.resting_until.filter(|u| *u > now).map(|u| (u - now).as_millis() as u64),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_and_caps_requests() {
        let l = RateLimiter::new(3, Duration::from_millis(100));
        let t0 = Instant::now();
        assert_eq!(l.reserve(t0).unwrap(), None);
        // second request right away must wait the spacing
        assert_eq!(l.reserve(t0).unwrap(), Some(Duration::from_millis(100)));
        let w3 = l.reserve(t0).unwrap().unwrap();
        assert_eq!(w3, Duration::from_millis(200));
        // fourth: bucket of 3 full -> waits until the first is a minute old
        let w4 = l.reserve(t0).unwrap().unwrap();
        assert!(w4 >= Duration::from_secs(60), "{w4:?}");
    }

    #[test]
    fn rests_after_429() {
        let l = RateLimiter::default();
        l.rest_after_429();
        assert!(matches!(l.reserve(Instant::now()), Err(ApiError::RateLimited)));
        assert!(l.budget().resting_ms.unwrap() > 50_000);
    }

    #[tokio::test(start_paused = true)]
    async fn sixty_one_requests_take_a_minute() {
        let l = RateLimiter::default();
        let start = tokio::time::Instant::now();
        for _ in 0..61 {
            l.acquire().await.unwrap();
        }
        // 60 requests spaced 1 s apart, the 61st waits for the first to age out
        assert!(start.elapsed() >= Duration::from_secs(60));
    }
}
