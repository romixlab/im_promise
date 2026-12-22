//! Where a call's task leaves its answer for the handle.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use super::Failure;
use crate::cancel::Cancel;
use crate::progress::Progress;
use crate::runtime::Runtime;
use crate::status::Run;
use crate::wake::Target;

/// Shared by a handle and its task: the answer, the try, the next try's time, progress, cancel.
pub(crate) struct Slot<T, E> {
    answered: AtomicBool,
    answer: Mutex<Option<Result<T, Failure<E>>>>,
    attempt: AtomicU8,
    next_try_at: Mutex<Option<Duration>>,
    /// When the answer was written, on the runtime's clock.
    ended: Mutex<Duration>,
    pub(crate) started: Duration,
    pub(crate) progress: Progress,
    pub(crate) cancel: Cancel,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .expect("a promise slot's lock is never poisoned: no code panics holding it")
}

impl<T, E> Slot<T, E> {
    pub(crate) fn new(started: Duration, wake: Target) -> Self {
        Self {
            answered: AtomicBool::new(false),
            answer: Mutex::new(None),
            attempt: AtomicU8::new(1),
            next_try_at: Mutex::new(None),
            ended: Mutex::new(started),
            started,
            progress: Progress::new(wake),
            cancel: Cancel::default(),
        }
    }

    pub(crate) fn is_answered(&self) -> bool {
        self.answered.load(Ordering::Acquire)
    }

    /// The answer, once: after this the slot is spent.
    pub(crate) fn take(&self) -> Option<Result<T, Failure<E>>> {
        if !self.is_answered() {
            return None;
        }
        lock(&self.answer).take()
    }

    /// How long an answered call took.
    pub(crate) fn run(&self) -> Run {
        Run {
            took: lock(&self.ended).saturating_sub(self.started),
            attempts: self.attempt(),
        }
    }

    pub(crate) fn attempt(&self) -> u8 {
        self.attempt.load(Ordering::Relaxed)
    }

    pub(crate) fn next_try_at(&self) -> Option<Duration> {
        *lock(&self.next_try_at)
    }

    pub(crate) fn set_attempt(&self, attempt: u8) {
        self.attempt.store(attempt, Ordering::Relaxed);
    }

    pub(crate) fn set_next_try_at(&self, at: Option<Duration>) {
        *lock(&self.next_try_at) = at;
    }
}

/// The task's side: writes the answer once and wakes the UI. Dropped unanswered (the runtime stopped, the future
/// panicked), it leaves [`Failure::Lost`], unless the handle cancelled.
pub(crate) struct Answer<T, E> {
    slot: std::sync::Arc<Slot<T, E>>,
    wake: Target,
    runtime: Runtime,
    sent: bool,
}

impl<T, E> Answer<T, E> {
    pub(crate) fn new(slot: std::sync::Arc<Slot<T, E>>, wake: Target, runtime: Runtime) -> Self {
        Self {
            slot,
            wake,
            runtime,
            sent: false,
        }
    }

    pub(crate) fn send(mut self, answer: Result<T, Failure<E>>) {
        self.write(answer);
    }

    /// The handle cancelled: nobody reads an answer.
    pub(crate) fn cancelled(mut self) {
        self.sent = true;
    }

    fn write(&mut self, answer: Result<T, Failure<E>>) {
        self.sent = true;
        *lock(&self.slot.ended) = self.runtime.now();
        *lock(&self.slot.answer) = Some(answer);
        self.slot.answered.store(true, Ordering::Release);
        self.wake.wake();
    }
}

impl<T, E> Drop for Answer<T, E> {
    fn drop(&mut self) {
        if !self.sent && !self.slot.cancel.was_cancelled() {
            self.write(Err(Failure::Lost));
        }
    }
}
