//! Edit locks: « Michel modifie cette série ».
//!
//! In memory, one lock per entry. Opening the form takes the lock; every
//! request on the entry extends it; it expires after 15 minutes without
//! activity; saving, publishing or cancelling releases it. An expired lock
//! is not handed over silently: another user sees who was editing and may
//! explicitly take over. Distinct from the Git mutex, which serialises
//! writes to the working copy.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use crate::clock::Clock;

/// Inactivity after which a lock may be taken over.
pub const LOCK_TTL: Duration = Duration::from_secs(15 * 60);
/// Locks are forgotten entirely after this long without activity.
const FORGET_AFTER: Duration = Duration::from_secs(24 * 3600);

/// Who holds a lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub user_id: String,
    pub user_name: String,
    /// When the holder took the lock.
    pub since: SystemTime,
    /// Last request of the holder on the entry.
    pub last_activity: SystemTime,
}

/// Result of trying to take a lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockState {
    /// The user holds the lock (newly taken or extended).
    Acquired,
    /// Someone else holds it; `expired` says whether it may be taken over.
    HeldByOther { holder: Holder, expired: bool },
}

/// All edit locks.
pub struct LockManager {
    clock: Arc<dyn Clock>,
    locks: Mutex<HashMap<String, Holder>>,
}

impl LockManager {
    pub fn new(clock: Arc<dyn Clock>) -> LockManager {
        LockManager {
            clock,
            locks: Mutex::new(HashMap::new()),
        }
    }

    fn map(&self) -> MutexGuard<'_, HashMap<String, Holder>> {
        self.locks.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn is_expired(&self, holder: &Holder, now: SystemTime) -> bool {
        now.duration_since(holder.last_activity).unwrap_or_default() >= LOCK_TTL
    }

    /// Takes the lock if it is free, extends it if the user holds it, and
    /// otherwise reports the holder.
    pub fn acquire(&self, key: &str, user_id: &str, user_name: &str) -> LockState {
        let now = self.clock.now();
        let mut map = self.map();
        map.retain(|_, h| now.duration_since(h.last_activity).unwrap_or_default() < FORGET_AFTER);
        match map.get_mut(key) {
            Some(h) if h.user_id == user_id => {
                h.last_activity = now;
                LockState::Acquired
            }
            Some(h) => LockState::HeldByOther {
                expired: self.is_expired(h, now),
                holder: h.clone(),
            },
            None => {
                map.insert(
                    key.to_string(),
                    Holder {
                        user_id: user_id.to_string(),
                        user_name: user_name.to_string(),
                        since: now,
                        last_activity: now,
                    },
                );
                LockState::Acquired
            }
        }
    }

    /// Takes over a lock that is free, expired, or already the user's.
    /// Returns the holder if the lock is still active for someone else.
    pub fn take_over(&self, key: &str, user_id: &str, user_name: &str) -> Result<(), Holder> {
        let now = self.clock.now();
        let mut map = self.map();
        if let Some(h) = map.get(key) {
            if h.user_id != user_id && !self.is_expired(h, now) {
                return Err(h.clone());
            }
        }
        map.insert(
            key.to_string(),
            Holder {
                user_id: user_id.to_string(),
                user_name: user_name.to_string(),
                since: now,
                last_activity: now,
            },
        );
        Ok(())
    }

    /// Whether the user may write the entry: the lock is free or theirs
    /// (even expired). A lock held by someone else, even expired, must be
    /// taken over explicitly first. Extends the user's lock.
    pub fn check_write(&self, key: &str, user_id: &str) -> Result<(), Holder> {
        let now = self.clock.now();
        let mut map = self.map();
        match map.get_mut(key) {
            Some(h) if h.user_id == user_id => {
                h.last_activity = now;
                Ok(())
            }
            Some(h) => Err(h.clone()),
            None => Ok(()),
        }
    }

    /// Releases the user's lock (no effect on someone else's).
    pub fn release(&self, key: &str, user_id: &str) {
        let mut map = self.map();
        if map.get(key).is_some_and(|h| h.user_id == user_id) {
            map.remove(key);
        }
    }

    /// Removes a lock whoever holds it (entry deleted).
    pub fn forget(&self, key: &str) {
        self.map().remove(key);
    }

    /// Holder of a lock, even expired, if any.
    pub fn holder(&self, key: &str) -> Option<Holder> {
        self.map().get(key).cloned()
    }

    /// Active (non-expired) holder of a lock, if any.
    pub fn active_holder(&self, key: &str) -> Option<Holder> {
        let now = self.clock.now();
        self.map()
            .get(key)
            .filter(|h| !self.is_expired(h, now))
            .cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::ManualClock;

    fn setup() -> (Arc<ManualClock>, LockManager) {
        let clock = Arc::new(ManualClock::default());
        let locks = LockManager::new(clock.clone());
        (clock, locks)
    }

    #[test]
    fn take_and_extend() {
        let (clock, locks) = setup();
        assert_eq!(
            locks.acquire("serie/a", "michel", "Michel"),
            LockState::Acquired
        );
        clock.advance(Duration::from_secs(10 * 60));
        // Extended by Michel's activity…
        assert_eq!(
            locks.acquire("serie/a", "michel", "Michel"),
            LockState::Acquired
        );
        clock.advance(Duration::from_secs(10 * 60));
        // …so 20 minutes after taking it, it is still active for Victor.
        match locks.acquire("serie/a", "victor", "Victor") {
            LockState::HeldByOther { holder, expired } => {
                assert_eq!(holder.user_name, "Michel");
                assert!(!expired);
            }
            other => panic!("{other:?}"),
        }
        // Other entries are free.
        assert_eq!(
            locks.acquire("serie/b", "victor", "Victor"),
            LockState::Acquired
        );
    }

    #[test]
    fn expiry_and_take_over() {
        let (clock, locks) = setup();
        locks.acquire("serie/a", "michel", "Michel");
        assert!(locks.take_over("serie/a", "victor", "Victor").is_err());
        assert!(locks.check_write("serie/a", "victor").is_err());
        clock.advance(LOCK_TTL);
        // Expired: shown as such, not handed over silently.
        assert!(matches!(
            locks.acquire("serie/a", "victor", "Victor"),
            LockState::HeldByOther { expired: true, .. }
        ));
        assert!(locks.active_holder("serie/a").is_none());
        assert!(locks.check_write("serie/a", "victor").is_err());
        locks.take_over("serie/a", "victor", "Victor").unwrap();
        assert_eq!(locks.active_holder("serie/a").unwrap().user_id, "victor");
        // Michel's old lock is gone: he can no longer write.
        assert!(locks.check_write("serie/a", "michel").is_err());
        assert!(locks.check_write("serie/a", "victor").is_ok());
    }

    #[test]
    fn release_only_by_holder() {
        let (_clock, locks) = setup();
        locks.acquire("serie/a", "michel", "Michel");
        locks.release("serie/a", "victor");
        assert!(locks.active_holder("serie/a").is_some());
        locks.release("serie/a", "michel");
        assert!(locks.active_holder("serie/a").is_none());
        assert_eq!(
            locks.acquire("serie/a", "victor", "Victor"),
            LockState::Acquired
        );
        locks.forget("serie/a");
        assert!(locks.active_holder("serie/a").is_none());
    }

    #[test]
    fn own_expired_lock_still_allows_writing() {
        let (clock, locks) = setup();
        locks.acquire("serie/a", "michel", "Michel");
        clock.advance(LOCK_TTL * 2);
        assert!(locks.check_write("serie/a", "michel").is_ok());
        // …and writing renews it.
        assert!(locks.active_holder("serie/a").is_some());
    }

    #[test]
    fn very_old_locks_are_forgotten() {
        let (clock, locks) = setup();
        locks.acquire("serie/a", "michel", "Michel");
        clock.advance(FORGET_AFTER);
        assert_eq!(
            locks.acquire("serie/a", "victor", "Victor"),
            LockState::Acquired
        );
    }
}
