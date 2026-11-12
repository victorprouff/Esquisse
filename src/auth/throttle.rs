//! Login throttling: after 5 failures for a login or an IP address, every
//! new attempt must wait a growing delay. State is kept in memory.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::clock::Clock;

/// Failures allowed before delays start.
pub const FREE_ATTEMPTS: u32 = 5;
/// First delay; doubled after each further failure.
pub const BASE_DELAY: Duration = Duration::from_secs(5);
/// Longest delay.
pub const MAX_DELAY: Duration = Duration::from_secs(15 * 60);
/// Failures are forgotten after this long without new failure.
const FORGET_AFTER: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy)]
struct Failures {
    count: u32,
    last: SystemTime,
}

/// In-memory failure counters keyed by `login:<id>` and `ip:<addr>`.
pub struct Throttle {
    clock: Arc<dyn Clock>,
    state: Mutex<HashMap<String, Failures>>,
}

/// Delay required after `count` failures.
pub fn delay_for(count: u32) -> Duration {
    if count < FREE_ATTEMPTS {
        return Duration::ZERO;
    }
    let exp = (count - FREE_ATTEMPTS).min(16);
    BASE_DELAY.saturating_mul(1 << exp).min(MAX_DELAY)
}

impl Throttle {
    pub fn new(clock: Arc<dyn Clock>) -> Throttle {
        Throttle {
            clock,
            state: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Failures>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Err(wait)` if any key must still wait before a new attempt.
    pub fn check(&self, keys: &[String]) -> Result<(), Duration> {
        let now = self.clock.now();
        let state = self.lock();
        let mut wait = Duration::ZERO;
        for key in keys {
            if let Some(f) = state.get(key) {
                let until = f.last + delay_for(f.count);
                if let Ok(remaining) = until.duration_since(now) {
                    wait = wait.max(remaining);
                }
            }
        }
        if wait.is_zero() { Ok(()) } else { Err(wait) }
    }

    /// Records a failed attempt for every key.
    pub fn failure(&self, keys: &[String]) {
        let now = self.clock.now();
        let mut state = self.lock();
        state.retain(|_, f| f.last + FORGET_AFTER > now);
        for key in keys {
            let entry = state.entry(key.clone()).or_insert(Failures {
                count: 0,
                last: now,
            });
            entry.count = entry.count.saturating_add(1);
            entry.last = now;
        }
    }

    /// Forgets the failures of every key after a successful login.
    pub fn success(&self, keys: &[String]) {
        let mut state = self.lock();
        for key in keys {
            state.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    #[test]
    fn delays_grow_after_five_failures() {
        assert_eq!(delay_for(4), Duration::ZERO);
        assert_eq!(delay_for(5), Duration::from_secs(5));
        assert_eq!(delay_for(6), Duration::from_secs(10));
        assert_eq!(delay_for(100), MAX_DELAY);
    }

    #[test]
    fn blocks_then_releases() {
        let clock = Arc::new(ManualClock::default());
        let t = Throttle::new(clock.clone());
        let keys = vec!["login:michel".to_string()];
        for _ in 0..4 {
            t.failure(&keys);
            assert!(t.check(&keys).is_ok());
        }
        t.failure(&keys);
        assert_eq!(t.check(&keys), Err(Duration::from_secs(5)));
        clock.advance(Duration::from_secs(5));
        assert!(t.check(&keys).is_ok());
        t.failure(&keys);
        assert_eq!(t.check(&keys), Err(Duration::from_secs(10)));
        t.success(&keys);
        assert!(t.check(&keys).is_ok());
    }
}
