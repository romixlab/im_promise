//! A runtime the test steps by hand: tasks run only in [`Manual::settle`], time moves only in [`Manual::advance`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Wake as TaskWake, Waker};
use std::time::Duration;

use super::{Backend, Runtime, Settings};
use crate::send::BoxFuture;
use crate::wake::Wake;

/// Polls of one task in one [`Manual::settle`] at most: past this a task wakes itself forever.
const POLLS_MAX: usize = 10_000;

/// The hand of a manual runtime: runs what is ready, moves its clock.
#[derive(Clone)]
pub struct Manual {
    inner: Arc<Inner>,
}

#[derive(Default)]
struct Inner {
    /// Spawned and not yet taken into `tasks`: a task may spawn while `settle` polls.
    incoming: Mutex<Vec<BoxFuture<()>>>,
    tasks: Mutex<Vec<Task>>,
    now: Mutex<Duration>,
    timers: Mutex<Vec<(Duration, Waker)>>,
}

struct Task {
    future: BoxFuture<()>,
    woken: Arc<Woken>,
}

struct Woken(AtomicBool);

impl TaskWake for Woken {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("a manual runtime's lock is never poisoned: no code panics holding it")
}

impl Manual {
    /// Polls every woken task until none is woken: what is ready is done.
    ///
    /// # Panics
    ///
    /// When one task wakes itself more than 10 000 times in one call.
    pub fn settle(&self) {
        let mut polls = 0;
        loop {
            let incoming = std::mem::take(&mut *lock(&self.inner.incoming));
            let mut tasks = std::mem::take(&mut *lock(&self.inner.tasks));
            tasks.extend(incoming.into_iter().map(|future| Task {
                future,
                woken: Arc::new(Woken(AtomicBool::new(true))),
            }));
            let mut polled = false;
            tasks.retain_mut(|task| {
                if !task.woken.0.swap(false, Ordering::AcqRel) {
                    return true;
                }
                polled = true;
                let waker = Waker::from(Arc::clone(&task.woken));
                task.future
                    .as_mut()
                    .poll(&mut Context::from_waker(&waker))
                    .is_pending()
            });
            lock(&self.inner.tasks).extend(tasks);
            if !polled && lock(&self.inner.incoming).is_empty() {
                return;
            }
            polls += 1;
            assert!(
                polls < POLLS_MAX,
                "a task of the manual runtime keeps waking itself"
            );
        }
    }

    /// Moves the clock by `by` timer by timer: at each deadline on the way it wakes the timers due and settles, so a
    /// timer set on the way fires on time too.
    pub fn advance(&self, by: Duration) {
        self.settle();
        let target = *lock(&self.inner.now) + by;
        loop {
            let next = lock(&self.inner.timers)
                .iter()
                .map(|(at, _)| *at)
                .filter(|at| *at <= target)
                .min();
            let now = next.unwrap_or(target);
            *lock(&self.inner.now) = now;
            let due: Vec<Waker> = {
                let mut timers = lock(&self.inner.timers);
                let (due, later) = std::mem::take(&mut *timers)
                    .into_iter()
                    .partition(|(at, _)| *at <= now);
                *timers = later;
                due.into_iter().map(|(_, waker)| waker).collect()
            };
            due.into_iter().for_each(Waker::wake);
            self.settle();
            if next.is_none() {
                return;
            }
        }
    }

    /// Tasks not yet ended.
    pub fn tasks(&self) -> usize {
        lock(&self.inner.tasks).len() + lock(&self.inner.incoming).len()
    }
}

struct Hand(Arc<Inner>);

impl Backend for Hand {
    fn spawn(&self, task: BoxFuture<()>) {
        lock(&self.0.incoming).push(task);
    }

    fn sleep(&self, after: Duration) -> BoxFuture<()> {
        let inner = Arc::clone(&self.0);
        let mut deadline = None;
        Box::pin(std::future::poll_fn(move |cx| {
            let now = *lock(&inner.now);
            let at = *deadline.get_or_insert(now + after);
            if now >= at {
                return Poll::Ready(());
            }
            lock(&inner.timers).push((at, cx.waker().clone()));
            Poll::Pending
        }))
    }

    fn now(&self) -> Duration {
        *lock(&self.0.now)
    }
}

impl Runtime {
    /// A runtime stepped by hand, for tests: nothing runs until [`Manual::settle`] or [`Manual::advance`].
    pub fn manual(wake: Wake, settings: Settings) -> (Self, Manual) {
        let inner = Arc::new(Inner::default());
        let runtime = Self::new(Hand(Arc::clone(&inner)), wake, settings);
        (runtime, Manual { inner })
    }
}

impl std::fmt::Debug for Manual {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Manual")
            .field("tasks", &self.tasks())
            .finish()
    }
}
