//! A stream followed off the UI thread: the runtime drains it into a bounded queue, the UI takes what arrived.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use futures_core::Stream;

use crate::Full;
use crate::cancel::Cancel;
use crate::marks::CallSpan;
use crate::runtime::{Runtime, Ticket};
use crate::send::{BoxStream, MaybeSend, Open, held};
use crate::spec::Kind;
use crate::wake::Target;

/// Items one poll of the task takes from the stream at most, before it lets other tasks run.
const BATCH_MAX: usize = 256;

/// Why a followed stream gives no more items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowEnd {
    /// The stream ended.
    Ended,
    /// The task stopped without the stream's end: its runtime stopped or the stream panicked.
    Lost,
    /// The stream never opened: the runtime was full.
    Full(Full),
}

impl std::fmt::Display for FollowEnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ended => f.write_str("the stream ended"),
            Self::Lost => f.write_str("the stream stopped without its end"),
            Self::Full(full) => full.fmt(f),
        }
    }
}

impl std::error::Error for FollowEnd {}

/// A stream followed on a [`Runtime`]: each item wakes the UI, which takes what arrived without waiting.
///
/// The queue keeps [`crate::Settings::follow_queue_max`] items; more are dropped and counted ([`Follow::gap`]), so a
/// reader that falls behind reads the state anew. Dropping the handle stops the stream.
pub struct Follow<T> {
    name: &'static str,
    shared: Arc<Shared<T>>,
    runtime: Runtime,
    open: Arc<Mutex<Open<T>>>,
}

struct Shared<T> {
    queue: Mutex<VecDeque<T>>,
    max: usize,
    gap: AtomicU64,
    end: Mutex<Option<FollowEnd>>,
    cancel: Cancel,
    /// On the runtime's clock.
    started: Duration,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("a follow's lock is never poisoned: no code panics holding it")
}

impl<T: MaybeSend + 'static> Follow<T> {
    /// Follows the stream `open` makes, on `runtime`; `open` makes it again on [`restart`](Self::restart).
    pub fn spawn<O, S>(runtime: &Runtime, name: &'static str, mut open: O) -> Self
    where
        O: FnMut() -> S + MaybeSend + 'static,
        S: Stream<Item = T> + MaybeSend + 'static,
    {
        let open: Open<T> = held(Box::new(move || -> BoxStream<T> { Box::pin(open()) }));
        let mut follow = Self {
            name,
            shared: Shared::new(runtime),
            runtime: runtime.clone(),
            open: Arc::new(Mutex::new(open)),
        };
        follow.run();
        follow
    }

    fn run(&mut self) {
        let ticket = match self.runtime.enter(self.name, Kind::Follow) {
            Ok(ticket) => ticket,
            Err(full) => {
                *lock(&self.shared.end) = Some(FollowEnd::Full(full));
                return;
            }
        };
        let stream = {
            let mut open = lock(&self.open);
            open()
        };
        self.runtime.spawn(Box::pin(Drain {
            stream,
            shared: Arc::clone(&self.shared),
            wake: self.runtime.wake().target(),
            span: Some(CallSpan::open(self.name, Kind::Follow)),
            _ticket: ticket,
        }));
    }

    /// Stops the stream and opens it anew; what was queued is dropped.
    pub fn restart(&mut self) {
        self.shared.cancel.cancel();
        self.shared = Shared::new(&self.runtime);
        self.run();
    }
}

impl<T> Shared<T> {
    fn new(runtime: &Runtime) -> Arc<Self> {
        let max = usize::try_from(runtime.settings().follow_queue_max).unwrap_or(usize::MAX);
        Arc::new(Self {
            queue: Mutex::new(VecDeque::new()),
            max,
            gap: AtomicU64::new(0),
            end: Mutex::new(None),
            cancel: Cancel::default(),
            started: runtime.now(),
        })
    }
}

impl<T> Follow<T> {
    /// The stream's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Up to `max` items that arrived, oldest first; never waits.
    pub fn take(&mut self, max: usize) -> Vec<T> {
        let mut queue = lock(&self.shared.queue);
        let count = queue.len().min(max);
        queue.drain(..count).collect()
    }

    /// Whether items wait in the queue.
    pub fn has_items(&self) -> bool {
        !lock(&self.shared.queue).is_empty()
    }

    /// Items dropped for a full queue since the last call: the reader missed them and should read the state anew.
    pub fn gap(&mut self) -> Option<u64> {
        let gap = self.shared.gap.swap(0, Ordering::AcqRel);
        (gap > 0).then_some(gap)
    }

    /// Why the stream gives no more items, once it does not; items queued before can still be taken.
    pub fn ended(&self) -> Option<FollowEnd> {
        *lock(&self.shared.end)
    }

    /// Since the stream was opened.
    pub(crate) fn age(&self) -> Duration {
        self.runtime.now().saturating_sub(self.shared.started)
    }

    /// Items waiting in the queue.
    pub(crate) fn queued(&self) -> usize {
        lock(&self.shared.queue).len()
    }

    /// The gap so far, left for [`Self::gap`] to tell.
    pub(crate) fn missed(&self) -> u64 {
        self.shared.gap.load(Ordering::Acquire)
    }
}

impl<T> Drop for Follow<T> {
    fn drop(&mut self) {
        self.shared.cancel.cancel();
    }
}

impl<T> std::fmt::Debug for Follow<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Follow")
            .field("name", &self.name)
            .field("ended", &self.ended())
            .finish_non_exhaustive()
    }
}

/// The task: moves items from the stream to the queue.
struct Drain<T> {
    stream: BoxStream<T>,
    shared: Arc<Shared<T>>,
    wake: Target,
    span: Option<CallSpan>,
    _ticket: Ticket,
}

impl<T> Drain<T> {
    fn end(&mut self, end: FollowEnd, outcome: &str) {
        *lock(&self.shared.end) = Some(end);
        if let Some(span) = self.span.take() {
            span.end(outcome, 1);
        }
        self.wake.wake();
    }
}

impl<T> Future for Drain<T> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = &mut *self;
        if this.shared.cancel.is_cancelled(cx.waker()) {
            if let Some(span) = this.span.take() {
                span.end("cancelled", 1);
            }
            return Poll::Ready(());
        }
        let mut arrived = false;
        for _ in 0..BATCH_MAX {
            match this.stream.as_mut().poll_next(cx) {
                Poll::Ready(Some(item)) => {
                    arrived = true;
                    let mut queue = lock(&this.shared.queue);
                    if queue.len() < this.shared.max {
                        queue.push_back(item);
                    } else {
                        this.shared.gap.fetch_add(1, Ordering::AcqRel);
                    }
                }
                Poll::Ready(None) => {
                    this.end(FollowEnd::Ended, "ended");
                    return Poll::Ready(());
                }
                Poll::Pending => {
                    if arrived {
                        this.wake.wake();
                    }
                    return Poll::Pending;
                }
            }
        }
        this.wake.wake();
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

impl<T> Drop for Drain<T> {
    fn drop(&mut self) {
        if self.span.is_some() && !self.shared.cancel.was_cancelled() {
            self.end(FollowEnd::Lost, "lost");
        }
    }
}
