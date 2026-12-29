//! Desktop-owned feedback for a manually initiated WinSparkle check.
use std::time::{Duration, Instant};

pub(super) const SLOW_AFTER: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum UpdateFeedback {
    #[default]
    Idle,
    Checking(Instant),
    Slow,
    Dismissed,
    Failed,
}

impl UpdateFeedback {
    pub(super) fn busy(self) -> bool {
        matches!(self, Self::Checking(_) | Self::Slow | Self::Dismissed)
    }

    pub(super) fn show_releases(self) -> bool {
        matches!(self, Self::Slow | Self::Dismissed | Self::Failed)
    }

    pub(super) fn begin(&mut self, now: Instant) -> bool {
        if self.busy() {
            return false;
        }
        *self = Self::Checking(now);
        true
    }

    pub(super) fn tick(&mut self, now: Instant) -> bool {
        if matches!(*self, Self::Checking(started) if now.saturating_duration_since(started) >= SLOW_AFTER)
        {
            *self = Self::Slow;
            true
        } else {
            false
        }
    }

    pub(super) fn dismiss(&mut self) -> bool {
        if matches!(*self, Self::Checking(_) | Self::Slow) {
            *self = Self::Dismissed;
            true
        } else {
            false
        }
    }

    pub(super) fn complete(&mut self, failed: bool) -> bool {
        if !self.busy() {
            return false;
        }
        *self = if failed { Self::Failed } else { Self::Idle };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_checks_and_late_timers_do_not_restart_or_fail_an_active_check() {
        let now = Instant::now();
        let mut state = UpdateFeedback::default();
        assert!(!state.complete(false)); // automatic callback while idle
        assert!(state.begin(now));
        assert!(!state.begin(now));
        assert!(!state.tick(now + SLOW_AFTER - Duration::from_millis(1)));
        assert!(state.tick(now + SLOW_AFTER));
        assert!(state.show_releases());
        assert!(!state.tick(now + SLOW_AFTER * 2));
        assert!(!state.begin(now + SLOW_AFTER * 2));
        assert!(state.complete(false));
        assert_eq!(state, UpdateFeedback::Idle);
        assert!(state.begin(now + SLOW_AFTER * 2));
        assert!(!state.tick(now + SLOW_AFTER));
    }

    #[test]
    fn dismissing_progress_keeps_the_worker_guard_without_another_warning() {
        let now = Instant::now();
        let mut state = UpdateFeedback::default();
        assert!(state.begin(now));
        assert!(state.dismiss());
        assert!(state.show_releases());
        assert!(!state.tick(now + SLOW_AFTER));
        assert!(!state.begin(now));
        assert!(state.complete(false));
        assert_eq!(state, UpdateFeedback::Idle);
    }

    #[test]
    fn failure_enables_retry_and_release_page_without_retaining_busy_state() {
        let mut state = UpdateFeedback::default();
        let now = Instant::now();
        assert!(state.begin(now));
        assert!(state.complete(true));
        assert!(!state.busy());
        assert!(state.show_releases());
        assert!(!state.complete(false));
        assert!(state.begin(now));
        assert!(state.complete(false));
        assert!(!state.show_releases());
    }
}
