//! Where calls run: a backend (tokio, the browser, a test's hand), the wake, the limits and the calls in flight.

#[cfg(feature = "test-support")]
mod manual;
#[cfg(feature = "tokio")]
mod on_tokio;
#[cfg(target_arch = "wasm32")]
mod on_web;

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(feature = "test-support")]
pub use manual::Manual;

use crate::send::BoxFuture;
use crate::spec::{Backoff, Kind};
use crate::wake::Wake;

/// Runs tasks and keeps time: the part of a [`Runtime`] that differs per platform.
pub(crate) trait Backend: Send + Sync {
    /// Runs `task` to its end, never on the calling thread and never waiting for room.
    fn spawn(&self, task: BoxFuture<()>);
    /// A future ready `after` from its first poll.
    fn sleep(&self, after: Duration) -> BoxFuture<()>;
    /// Time since the backend was made.
    fn now(&self) -> Duration;
}

/// The limits and timings of a [`Runtime`], each with its default; an app may expose them as settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Calls in flight at most; one more fails at once with [`crate::Full`].
    pub calls_max: u16,
    /// Followed streams at most.
    pub follows_max: u16,
    /// Items a [`crate::Follow`] keeps for the UI; more are dropped and counted as a gap.
    pub follow_queue_max: u32,
    /// A call still running after this is logged as slow (`promise.slow`).
    pub slow_after: Duration,
    /// In debug builds, one poll of a call's future longer than this is logged as blocking (`promise.blocking`).
    pub poll_slow: Duration,
    /// How reads and idempotent commands wait between tries.
    pub backoff: Backoff,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            calls_max: 64,
            follows_max: 32,
            follow_queue_max: 1024,
            slow_after: Duration::from_secs(1),
            poll_slow: Duration::from_millis(20),
            backoff: Backoff::default(),
        }
    }
}

/// A call in flight, for a debug view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InFlight {
    /// The call's name.
    pub name: &'static str,
    /// Its kind.
    pub kind: Kind,
    /// Since it started.
    pub age: Duration,
    /// Its try, from 1.
    pub attempt: u8,
}

/// Where promises run and whom they wake: an executor, the wake, the limits. Set once on an API client; cheap to
/// clone.
#[derive(Clone)]
pub struct Runtime {
    shared: Arc<Shared>,
    wake: Wake,
}

struct Shared {
    backend: Box<dyn Backend>,
    settings: Settings,
    flight: Flight,
}

impl Runtime {
    #[cfg_attr(
        not(any(feature = "tokio", feature = "test-support", target_arch = "wasm32")),
        expect(dead_code, reason = "without a backend feature no runtime can be made")
    )]
    pub(crate) fn new(backend: impl Backend + 'static, wake: Wake, settings: Settings) -> Self {
        Self {
            shared: Arc::new(Shared {
                backend: Box::new(backend),
                settings,
                flight: Flight::default(),
            }),
            wake,
        }
    }

    /// The same executor, limits and calls in flight with another wake: a second window of the app.
    #[must_use]
    pub fn with_wake(&self, wake: Wake) -> Self {
        Self {
            shared: Arc::clone(&self.shared),
            wake,
        }
    }

    /// The limits and timings.
    pub fn settings(&self) -> &Settings {
        &self.shared.settings
    }

    /// The wake.
    pub fn wake(&self) -> &Wake {
        &self.wake
    }

    /// The calls and streams in flight now, oldest first.
    pub fn in_flight(&self) -> Vec<InFlight> {
        let now = self.now();
        self.shared
            .flight
            .lock()
            .iter()
            .map(|tracked| InFlight {
                name: tracked.name,
                kind: tracked.kind,
                age: now.saturating_sub(tracked.started),
                attempt: tracked.attempt.load(Ordering::Relaxed),
            })
            .collect()
    }

    /// Time on the runtime's clock.
    pub(crate) fn now(&self) -> Duration {
        self.shared.backend.now()
    }

    pub(crate) fn spawn(&self, task: BoxFuture<()>) {
        self.shared.backend.spawn(task);
    }

    pub(crate) fn sleep(&self, after: Duration) -> BoxFuture<()> {
        self.shared.backend.sleep(after)
    }

    /// Counts a call in, or refuses it when its kind's limit is reached.
    pub(crate) fn enter(&self, name: &'static str, kind: Kind) -> Result<Ticket, crate::Full> {
        let max = match kind {
            Kind::Follow => self.settings().follows_max,
            Kind::Read | Kind::Command | Kind::Spawn => self.settings().calls_max,
        };
        let started = self.now();
        let flight = &self.shared.flight;
        let mut list = flight.lock();
        let counted = list
            .iter()
            .filter(|tracked| (tracked.kind == Kind::Follow) == (kind == Kind::Follow))
            .count();
        if counted >= usize::from(max) {
            return Err(crate::Full { max, kind });
        }
        let tracked = Arc::new(Tracked {
            id: flight.next.fetch_add(1, Ordering::Relaxed),
            name,
            kind,
            started,
            attempt: AtomicU8::new(1),
        });
        list.push(Arc::clone(&tracked));
        Ok(Ticket {
            shared: Arc::clone(&self.shared),
            tracked,
        })
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("settings", &self.shared.settings)
            .field("wake", &self.wake)
            .finish_non_exhaustive()
    }
}

/// The calls in flight.
#[derive(Default)]
struct Flight {
    list: Mutex<Vec<Arc<Tracked>>>,
    next: AtomicU64,
}

impl Flight {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Arc<Tracked>>> {
        self.list
            .lock()
            .expect("the in-flight lock is never poisoned: no code panics holding it")
    }
}

struct Tracked {
    id: u64,
    name: &'static str,
    kind: Kind,
    started: Duration,
    attempt: AtomicU8,
}

/// A call counted in flight until the ticket drops.
pub(crate) struct Ticket {
    shared: Arc<Shared>,
    tracked: Arc<Tracked>,
}

impl Ticket {
    /// The call's number on its runtime, unique while the runtime lives.
    pub(crate) fn id(&self) -> u64 {
        self.tracked.id
    }

    pub(crate) fn set_attempt(&self, attempt: u8) {
        self.tracked.attempt.store(attempt, Ordering::Relaxed);
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let id = self.tracked.id;
        self.shared.flight.lock().retain(|tracked| tracked.id != id);
    }
}
