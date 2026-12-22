//! The integration tests: promises and follows on the manual runtime, the tokio backend, the egui wake, statuses
//! walked and drawn.

mod calls;
mod egui_wake;
mod follow;
mod marks;
mod on_tokio;
mod retry;
mod status;
mod status_ui;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use im_promise::{Manual, Runtime, Settings, Transient, Wake};

/// An error that says whether it is transient.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Oops {
    pub(crate) transient: bool,
}

impl Transient for Oops {
    fn is_transient(&self) -> bool {
        self.transient
    }
}

impl std::fmt::Display for Oops {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.transient { "busy" } else { "refused" })
    }
}

/// A manual runtime whose wakes are counted.
pub(crate) struct Bench {
    pub(crate) runtime: Runtime,
    pub(crate) manual: Manual,
    pub(crate) wakes: Arc<AtomicUsize>,
}

impl Bench {
    pub(crate) fn new(settings: Settings) -> Self {
        let wakes = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&wakes);
        let wake = Wake::from_fn(move || {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        let (runtime, manual) = Runtime::manual(wake, settings);
        Self {
            runtime,
            manual,
            wakes,
        }
    }

    pub(crate) fn wakes(&self) -> usize {
        self.wakes.load(Ordering::Relaxed)
    }
}

impl Default for Bench {
    fn default() -> Self {
        Self::new(Settings {
            backoff: im_promise::Backoff {
                jitter: false,
                ..im_promise::Backoff::default()
            },
            ..Settings::default()
        })
    }
}

/// Counts how often it was made and dropped: a call's future.
#[derive(Clone, Default)]
pub(crate) struct Counter {
    made: Arc<AtomicUsize>,
    dropped: Arc<AtomicUsize>,
}

impl Counter {
    pub(crate) fn made(&self) -> usize {
        self.made.load(Ordering::Relaxed)
    }

    pub(crate) fn dropped(&self) -> usize {
        self.dropped.load(Ordering::Relaxed)
    }

    /// A guard to hold in a future: counted made now, dropped with the future.
    pub(crate) fn guard(&self) -> CounterGuard {
        self.made.fetch_add(1, Ordering::Relaxed);
        CounterGuard(Arc::clone(&self.dropped))
    }
}

pub(crate) struct CounterGuard(Arc<AtomicUsize>);

impl Drop for CounterGuard {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}
