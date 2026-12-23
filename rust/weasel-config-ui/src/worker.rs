//! Configuration workers must always report completion to the UI, even if
//! a Rust operation unwinds. The configuration layer owns native cleanup.
use std::{
    fmt,
    panic::{AssertUnwindSafe, catch_unwind},
};
use weasel_config::{Error, Result};

#[derive(Debug)]
pub(crate) enum WorkerError {
    Operation(Error),
    Panicked,
}

impl fmt::Display for WorkerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operation(error) => error.fmt(f),
            Self::Panicked => {
                f.write_str("configuration operation panicked; refresh before retrying")
            }
        }
    }
}

pub(crate) fn run<T>(operation: impl FnOnce() -> Result<T>) -> std::result::Result<T, WorkerError> {
    // The worker takes ownership of its operation and never borrows UI state.
    // Unwinding first drops the config transaction and native handles. Report
    // an unknown outcome instead of leaving the window permanently busy.
    catch_unwind(AssertUnwindSafe(operation))
        .map_err(|_| WorkerError::Panicked)?
        .map_err(WorkerError::Operation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn worker_reports_native_errors_and_drops_guards_on_unwind() {
        struct Guard<'a>(&'a Cell<bool>);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let dropped = Cell::new(false);
        assert!(matches!(
            run::<()>(|| {
                let _guard = Guard(&dropped);
                panic!("isolated worker fixture");
            }),
            Err(WorkerError::Panicked)
        ));
        assert!(dropped.get());
        assert!(matches!(
            run::<()>(|| Err(Error::MaintenanceBusy)),
            Err(WorkerError::Operation(Error::MaintenanceBusy))
        ));
        assert_eq!(run(|| Ok(42)).unwrap(), 42);
    }
}
