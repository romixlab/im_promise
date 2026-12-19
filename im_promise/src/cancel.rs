//! The cancel flag between a handle and its task: the handle drops, the task stops at its next poll.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Waker;

/// Set by the handle, seen by the task, which it wakes.
#[derive(Default)]
pub(crate) struct Cancel {
    set: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

impl Cancel {
    /// Cancels and wakes the task.
    pub(crate) fn cancel(&self) {
        self.set.store(true, Ordering::Release);
        let waker = self.lock().take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Whether the handle cancelled; else `waker` is woken when it does.
    pub(crate) fn is_cancelled(&self, waker: &Waker) -> bool {
        if self.set.load(Ordering::Acquire) {
            return true;
        }
        {
            let mut stored = self.lock();
            if !stored
                .as_ref()
                .is_some_and(|stored| stored.will_wake(waker))
            {
                *stored = Some(waker.clone());
            }
        }
        // A cancel between the first load and the store found no waker: look again.
        self.set.load(Ordering::Acquire)
    }

    /// Whether the handle cancelled, without registering.
    pub(crate) fn was_cancelled(&self) -> bool {
        self.set.load(Ordering::Acquire)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Waker>> {
        self.waker
            .lock()
            .expect("a cancel lock is never poisoned: no code panics holding it")
    }
}
