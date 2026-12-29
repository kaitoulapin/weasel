//! An exclusive request gate whose maintenance state is observable while
//! the engine is busy. The mutex protects only the gate state, never a
//! native call; waiters can be woken when maintenance begins.
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    active: bool,
    transitions: usize,
    suspended: bool,
}

#[derive(Default)]
pub(super) struct Gate {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Clone, Copy)]
pub(super) enum Access {
    Control,
    WhileSuspended,
    Input,
}

pub(super) struct Exclusive<'a>(&'a Gate);
pub(super) struct Maintenance<'a>(&'a Gate);

impl Gate {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn acquire(&self, access: Access) -> Option<Exclusive<'_>> {
        self.acquire_until(access, None)
    }

    pub(super) fn acquire_for(&self, access: Access, limit: Duration) -> Option<Exclusive<'_>> {
        self.acquire_until(access, Some(Instant::now() + limit))
    }

    fn acquire_until(&self, access: Access, deadline: Option<Instant>) -> Option<Exclusive<'_>> {
        let mut state = self.state();
        loop {
            if !matches!(access, Access::Control)
                && (state.transitions != 0 || (state.suspended && matches!(access, Access::Input)))
            {
                return None;
            }
            if !state.active {
                state.active = true;
                return Some(Exclusive(self));
            }
            if let Some(deadline) = deadline {
                let remaining = deadline.checked_duration_since(Instant::now())?;
                let (next, wait) = self
                    .changed
                    .wait_timeout(state, remaining)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if wait.timed_out() {
                    return None;
                }
                state = next;
            } else {
                state = self
                    .changed
                    .wait(state)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
        }
    }

    // A live session may be busy executing an ordinary command. The
    // probe must not queue behind that command or touch the engine.
    pub(super) fn sessions_available(&self) -> bool {
        let state = self.state();
        !state.suspended && state.transitions == 0
    }

    pub(super) fn try_acquire(&self) -> Option<Exclusive<'_>> {
        let mut state = match self.state.try_lock() {
            Ok(state) => state,
            Err(std::sync::TryLockError::WouldBlock) => return None,
            Err(std::sync::TryLockError::Poisoned(error)) => error.into_inner(),
        };
        if state.active || state.transitions != 0 {
            return None;
        }
        state.active = true;
        Some(Exclusive(self))
    }

    pub(super) fn maintenance(&self) -> Maintenance<'_> {
        self.state().transitions += 1;
        self.changed.notify_all();
        Maintenance(self)
    }

    #[cfg(any(
        test,
        all(windows, any(feature = "native-engine", feature = "desktop-host"))
    ))]
    pub(super) fn set_suspended(&self, suspended: bool) {
        self.state().suspended = suspended;
        self.changed.notify_all();
    }
}

impl Drop for Exclusive<'_> {
    fn drop(&mut self) {
        self.0.state().active = false;
        self.0.changed.notify_all();
    }
}

impl Drop for Maintenance<'_> {
    fn drop(&mut self) {
        self.0.state().transitions -= 1;
        self.0.changed.notify_all();
    }
}
