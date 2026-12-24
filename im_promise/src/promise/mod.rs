//! The handle of one call: held by the UI, read each frame without waiting.

mod run;
mod slot;

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slot::Slot;

use crate::marks::CallSpan;
use crate::progress::{Progress, Report};
use crate::runtime::Runtime;
use crate::send::{Make, MaybeSend, boxed, held};
use crate::spec::{Kind, Spec};
use crate::status::Run;

/// A call refused for room: its runtime already runs as many as its settings allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full {
    /// The limit reached.
    pub max: u16,
    /// The kind refused: calls and followed streams have limits of their own.
    pub kind: Kind,
}

impl fmt::Display for Full {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            Kind::Follow => write!(f, "{} streams are already followed", self.max),
            Kind::Read | Kind::Command | Kind::Spawn => {
                write!(f, "{} calls are already running", self.max)
            }
        }
    }
}

impl std::error::Error for Full {}

/// Why a call has no value.
#[derive(Debug)]
pub enum Failure<E> {
    /// The call answered with an error, after `attempts` tries (0: an error made by [`Promise::error`]).
    Failed {
        /// The last try's error.
        error: E,
        /// Tries made.
        attempts: u8,
    },
    /// The last try took longer than its timeout.
    TimedOut {
        /// The timeout of one try.
        after: Duration,
        /// Tries made.
        attempts: u8,
    },
    /// The call never started: the runtime was full.
    Full(Full),
    /// The call ended without an answer: its runtime stopped or its future panicked.
    Lost,
}

impl<E> Failure<E> {
    /// The call's own error, when it answered with one.
    pub fn error(&self) -> Option<&E> {
        match self {
            Self::Failed { error, .. } => Some(error),
            Self::TimedOut { .. } | Self::Full(_) | Self::Lost => None,
        }
    }

    /// Tries made.
    pub fn attempts(&self) -> u8 {
        match self {
            Self::Failed { attempts, .. } | Self::TimedOut { attempts, .. } => *attempts,
            Self::Full(_) | Self::Lost => 0,
        }
    }
}

impl<E: fmt::Display> fmt::Display for Failure<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed { error, .. } => error.fmt(f),
            Self::TimedOut { after, .. } => write!(f, "no answer within {after:?}"),
            Self::Full(full) => full.fmt(f),
            Self::Lost => f.write_str("the call ended without an answer"),
        }
    }
}

impl<E: std::error::Error + 'static> std::error::Error for Failure<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Failed { error, .. } => Some(error),
            Self::Full(full) => Some(full),
            Self::TimedOut { .. } | Self::Lost => None,
        }
    }
}

/// A call still running, as the UI shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Waiting {
    /// Since the call started.
    pub since: Duration,
    /// The try running or next, from 1.
    pub attempt: u8,
    /// While waiting to try again: how long until then.
    pub next_try_in: Option<Duration>,
    /// What the call told of its progress.
    pub progress: Option<Report>,
}

/// Where a promise is.
#[derive(Debug)]
pub enum State<'a, T, E> {
    /// No call: made by [`Promise::empty`], or its value was taken.
    Empty,
    /// The call runs.
    Waiting(Waiting),
    /// The call answered with a value.
    Done(&'a T),
    /// The call has no value.
    Failed(&'a Failure<E>),
}

/// Where a promise came from, to run it again.
struct Origin<T, E> {
    runtime: Runtime,
    spec: Spec<E>,
    make: Arc<Mutex<Make<T, E>>>,
    /// False for [`Promise::spawn`]: its future runs once.
    again: bool,
}

/// A call on its way, held by the UI and read each frame; reading never waits and never runs the call.
///
/// The call runs on its [`Runtime`], never on the thread that reads the promise; its answer wakes the UI. Dropping the
/// promise cancels the call: its future is dropped at its next poll.
///
/// ```
/// # use im_promise::{Promise, Runtime, Settings, Spec, State, Wake};
/// let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
/// let mut answer: Promise<u32, std::io::Error> =
///     Promise::call(&runtime, Spec::read("answer"), || async { Ok(42) });
/// assert!(matches!(answer.state(), State::Waiting(_)));
/// manual.settle();
/// assert_eq!(answer.ready(), Some(&42));
/// ```
pub struct Promise<T, E> {
    name: &'static str,
    running: Option<Arc<Slot<T, E>>>,
    answer: Option<Result<T, Failure<E>>>,
    seen: bool,
    /// The run that gave `answer`; `None` for an answer without a call.
    ran: Option<Run>,
    origin: Option<Origin<T, E>>,
}

impl<T, E> Promise<T, E>
where
    T: MaybeSend + 'static,
    E: MaybeSend + 'static,
{
    /// Runs `future` on `runtime`: ad-hoc work, never retried.
    #[expect(
        clippy::missing_panics_doc,
        reason = "the expect sits in the maker, which runs once: retry and restart refuse a spawned promise"
    )]
    pub fn spawn<F>(runtime: &Runtime, name: &'static str, future: F) -> Self
    where
        F: Future<Output = Result<T, E>> + MaybeSend + 'static,
    {
        let mut future = Some(boxed(future));
        let make: Make<T, E> = held(Box::new(move |_progress: &Progress| {
            future
                .take()
                .expect("a spawned future is made once: retry refuses a spawned promise")
        }));
        Self::start(Origin {
            runtime: runtime.clone(),
            spec: Spec::spawn(name),
            make: Arc::new(Mutex::new(make)),
            again: false,
        })
    }

    /// Runs the call `make` builds on `runtime`, as `spec` says; `make` builds it again for each try.
    pub fn call<M, F>(runtime: &Runtime, spec: Spec<E>, mut make: M) -> Self
    where
        M: FnMut() -> F + MaybeSend + 'static,
        F: Future<Output = Result<T, E>> + MaybeSend + 'static,
    {
        Self::call_with(runtime, spec, move |_progress| make())
    }

    /// As [`call`](Self::call), and `make` gets a [`Progress`] to tell how far the call is.
    pub fn call_with<M, F>(runtime: &Runtime, spec: Spec<E>, mut make: M) -> Self
    where
        M: FnMut(&Progress) -> F + MaybeSend + 'static,
        F: Future<Output = Result<T, E>> + MaybeSend + 'static,
    {
        let make: Make<T, E> = held(Box::new(move |progress: &Progress| boxed(make(progress))));
        Self::start(Origin {
            runtime: runtime.clone(),
            spec,
            make: Arc::new(Mutex::new(make)),
            again: true,
        })
    }

    fn start(origin: Origin<T, E>) -> Self {
        let mut promise = Self {
            name: origin.spec.name,
            running: None,
            answer: None,
            seen: false,
            ran: None,
            origin: Some(origin),
        };
        promise.run();
        promise
    }

    /// Starts the origin's call: counted in, or failed at once when its runtime is full.
    fn run(&mut self) {
        let Some(origin) = &self.origin else {
            return;
        };
        self.seen = false;
        self.ran = None;
        let runtime = &origin.runtime;
        let ticket = match runtime.enter(origin.spec.name, origin.spec.kind) {
            Ok(ticket) => ticket,
            Err(full) => {
                self.answer = Some(Err(Failure::Full(full)));
                return;
            }
        };
        let wake = runtime.wake().target();
        let slot = Arc::new(Slot::new(runtime.now(), wake.clone()));
        let span = CallSpan::open(origin.spec.name, origin.spec.kind);
        runtime.spawn(run::task(
            Arc::clone(&slot),
            run::Start {
                runtime: runtime.clone(),
                spec: origin.spec.clone(),
                make: Arc::clone(&origin.make),
                wake,
                ticket,
                span,
            },
        ));
        self.answer = None;
        self.running = Some(slot);
    }

    /// Runs the call again after it failed: the person asked, so also a command. Returns whether it started: not
    /// while it runs, not for a spawned promise.
    pub fn retry(&mut self) -> bool {
        self.poll();
        if self.running.is_some() || !self.can_retry() {
            return false;
        }
        self.run();
        true
    }

    /// Cancels the running call and starts it anew, so the answer is never a stale one. Returns whether it started.
    pub fn restart(&mut self) -> bool {
        if !self.origin.as_ref().is_some_and(|origin| origin.again) {
            return false;
        }
        self.cancel();
        self.run();
        true
    }
}

impl<T, E> Promise<T, E> {
    /// A promise without a call.
    pub fn empty(name: &'static str) -> Self {
        Self {
            name,
            running: None,
            answer: None,
            seen: false,
            ran: None,
            origin: None,
        }
    }

    /// A promise answered with `value` already: a cached read.
    pub fn done(value: T, name: &'static str) -> Self {
        let mut promise = Self::empty(name);
        promise.answer = Some(Ok(value));
        promise
    }

    /// A promise answered with `error` already: a call that could not be made.
    pub fn error(error: E, name: &'static str) -> Self {
        let mut promise = Self::empty(name);
        promise.answer = Some(Err(Failure::Failed { error, attempts: 0 }));
        promise
    }

    /// The call's name, for logs and the UI.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Takes the answer in when it has arrived; every other reading method does this first.
    pub fn poll(&mut self) {
        if let Some(slot) = &self.running
            && let Some(answer) = slot.take()
        {
            self.ran = Some(slot.run());
            self.answer = Some(answer);
            self.running = None;
        }
    }

    /// The run that gave the answer as of the last [`poll`](Self::poll).
    pub(crate) fn last_run(&self) -> Option<Run> {
        self.ran
    }

    /// Where the call is.
    pub fn state(&mut self) -> State<'_, T, E> {
        self.poll();
        if let Some(slot) = &self.running {
            let now = self
                .origin
                .as_ref()
                .map(|origin| origin.runtime.now())
                .unwrap_or_default();
            return State::Waiting(Waiting {
                since: now.saturating_sub(slot.started),
                attempt: slot.attempt(),
                next_try_in: slot.next_try_at().map(|at| at.saturating_sub(now)),
                progress: slot.progress.report(),
            });
        }
        match &self.answer {
            None => State::Empty,
            Some(Ok(value)) => State::Done(value),
            Some(Err(failure)) => State::Failed(failure),
        }
    }

    /// The value, once the call answered with one.
    pub fn ready(&mut self) -> Option<&T> {
        self.poll();
        self.peek_done()
    }

    /// The value to change in place, once the call answered with one.
    pub fn ready_mut(&mut self) -> Option<&mut T> {
        self.poll();
        match &mut self.answer {
            Some(Ok(value)) => Some(value),
            _ => None,
        }
    }

    /// The value the first time it is asked for after the call answered, `None` after that.
    pub fn ready_if_unseen(&mut self) -> Option<&T> {
        self.poll();
        if self.seen {
            return None;
        }
        let Some(Ok(value)) = &self.answer else {
            return None;
        };
        self.seen = true;
        Some(value)
    }

    /// Takes the value out; the promise is then empty.
    pub fn take_ready(&mut self) -> Option<T> {
        self.poll();
        match self.answer.take() {
            Some(Ok(value)) => Some(value),
            other => {
                self.answer = other;
                None
            }
        }
    }

    /// Takes the answer out, value or failure; the promise is then empty.
    pub fn take(&mut self) -> Option<Result<T, Failure<E>>> {
        self.poll();
        self.answer.take()
    }

    /// The value as of the last [`poll`](Self::poll), without taking a new answer in.
    pub fn peek_done(&self) -> Option<&T> {
        match &self.answer {
            Some(Ok(value)) => Some(value),
            _ => None,
        }
    }

    /// The failure as of the last [`poll`](Self::poll), without taking a new answer in.
    pub fn peek_error(&self) -> Option<&Failure<E>> {
        match &self.answer {
            Some(Err(failure)) => Some(failure),
            _ => None,
        }
    }

    /// Whether the call runs.
    pub fn is_waiting(&mut self) -> bool {
        self.poll();
        self.running.is_some()
    }

    /// Whether there is no call and no answer.
    pub fn is_empty(&mut self) -> bool {
        self.poll();
        self.running.is_none() && self.answer.is_none()
    }

    /// Whether the call answered with a value.
    pub fn is_ready(&mut self) -> bool {
        self.poll();
        matches!(self.answer, Some(Ok(_)))
    }

    /// Whether the call has no value.
    pub fn is_err(&mut self) -> bool {
        self.poll();
        matches!(self.answer, Some(Err(_)))
    }

    /// Whether [`retry`](Self::retry) can run the call again: it came from [`call`](Self::call) and is not running.
    pub fn can_retry(&self) -> bool {
        self.running.is_none() && self.origin.as_ref().is_some_and(|origin| origin.again)
    }

    /// Cancels the running call, keeping the last answer.
    pub fn cancel(&mut self) {
        if let Some(slot) = self.running.take() {
            slot.cancel.cancel();
        }
    }
}

impl<T, E> Default for Promise<T, E> {
    fn default() -> Self {
        Self::empty("")
    }
}

impl<T, E> Drop for Promise<T, E> {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl<T, E> fmt::Debug for Promise<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = match (&self.running, &self.answer) {
            (Some(_), _) => "waiting",
            (None, None) => "empty",
            (None, Some(Ok(_))) => "done",
            (None, Some(Err(_))) => "failed",
        };
        f.debug_struct("Promise")
            .field("name", &self.name)
            .field("state", &state)
            .finish_non_exhaustive()
    }
}

impl<T, E: fmt::Display> fmt::Display for Promise<T, E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.running, &self.answer) {
            (Some(_), _) => write!(f, "{}: waiting", self.name),
            (None, None) => write!(f, "{}: empty", self.name),
            (None, Some(Ok(_))) => write!(f, "{}: done", self.name),
            (None, Some(Err(failure))) => write!(f, "{}: {failure}", self.name),
        }
    }
}
