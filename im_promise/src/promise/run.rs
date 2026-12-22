//! The task of one call, on the runtime: tries with backoff and timeout, watches for cancel and slowness, logs,
//! answers.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use super::Failure;
use super::slot::{Answer, Slot};
use crate::marks::{self, CallSpan};
use crate::runtime::{Runtime, Ticket};
use crate::send::{BoxFuture, Make, MaybeSend};
use crate::spec::Spec;
use crate::wake::Target;

/// What a task needs besides its slot.
pub(crate) struct Start<T, E> {
    pub(crate) runtime: Runtime,
    pub(crate) spec: Spec<E>,
    pub(crate) make: Arc<Mutex<Make<T, E>>>,
    pub(crate) wake: Target,
    pub(crate) ticket: Ticket,
    pub(crate) span: CallSpan,
}

/// The task of one call.
pub(crate) fn task<T, E>(slot: Arc<Slot<T, E>>, start: Start<T, E>) -> BoxFuture<()>
where
    T: MaybeSend + 'static,
    E: MaybeSend + 'static,
{
    let Start {
        runtime,
        spec,
        make,
        wake,
        ticket,
        span,
    } = start;
    let settings = *runtime.settings();
    let name = spec.name;
    let answer = Answer::new(Arc::clone(&slot), wake.clone(), runtime.clone());
    let tries = Box::pin(tries(
        Arc::clone(&slot),
        spec,
        make,
        runtime.clone(),
        wake,
        ticket,
    ));
    Box::pin(Watch {
        tries,
        slot,
        name,
        slow: Some(runtime.sleep(settings.slow_after)),
        slow_after: settings.slow_after,
        #[cfg(debug_assertions)]
        poll_slow: settings.poll_slow,
        open: Some((answer, span)),
    })
}

/// Tries the call until it succeeds, fails for good or runs out of tries.
async fn tries<T, E>(
    slot: Arc<Slot<T, E>>,
    spec: Spec<E>,
    make: Arc<Mutex<Make<T, E>>>,
    runtime: Runtime,
    wake: Target,
    ticket: Ticket,
) -> (Result<T, Failure<E>>, u8) {
    let backoff = spec.backoff.unwrap_or(runtime.settings().backoff);
    let mut attempt: u8 = 1;
    loop {
        slot.set_attempt(attempt);
        ticket.set_attempt(attempt);
        let work = {
            let mut make = make
                .lock()
                .expect("a promise's maker lock is never poisoned: no code panics holding it");
            make(&slot.progress)
        };
        let ended = match spec.timeout {
            Some(after) => race(work, runtime.sleep(after)).await,
            None => Some(work.await),
        };
        let retry = match &ended {
            Some(Ok(_)) => false,
            Some(Err(error)) => spec.retry.is_some_and(|transient| transient(error)),
            None => spec.retry.is_some(),
        };
        if !retry || attempt >= backoff.tries_max.get() {
            let result = match ended {
                Some(Ok(value)) => Ok(value),
                Some(Err(error)) => Err(Failure::Failed {
                    error,
                    attempts: attempt,
                }),
                None => Err(Failure::TimedOut {
                    after: spec.timeout.unwrap_or_default(),
                    attempts: attempt,
                }),
            };
            return (result, attempt);
        }
        let wait = backoff.delay(attempt, ticket.id());
        let why = if ended.is_some() {
            "failed"
        } else {
            "timed out"
        };
        marks::retry(spec.name, attempt, why, wait);
        slot.set_next_try_at(Some(runtime.now() + wait));
        wake.wake();
        runtime.sleep(wait).await;
        slot.set_next_try_at(None);
        slot.progress.clear();
        attempt = attempt.saturating_add(1);
    }
}

/// `work`'s output, or `None` when `timer` is ready first.
async fn race<O>(work: BoxFuture<O>, timer: BoxFuture<()>) -> Option<O> {
    let mut work = work;
    let mut timer = timer;
    std::future::poll_fn(move |cx| {
        if let Poll::Ready(output) = work.as_mut().poll(cx) {
            return Poll::Ready(Some(output));
        }
        if timer.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    })
    .await
}

/// Runs the tries; stops them when the handle cancels, logs a slow call and, in debug builds, a blocking poll.
struct Watch<T, E> {
    tries: BoxFuture<(Result<T, Failure<E>>, u8)>,
    slot: Arc<Slot<T, E>>,
    name: &'static str,
    slow: Option<BoxFuture<()>>,
    slow_after: Duration,
    #[cfg(debug_assertions)]
    poll_slow: Duration,
    /// The answer and the span, until the end.
    open: Option<(Answer<T, E>, CallSpan)>,
}

impl<T, E> Future for Watch<T, E> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let this = &mut *self;
        if this.slot.cancel.is_cancelled(cx.waker()) {
            if let Some((answer, span)) = this.open.take() {
                answer.cancelled();
                span.end("cancelled", this.slot.attempt());
            }
            return Poll::Ready(());
        }
        #[cfg(debug_assertions)]
        let polled = web_time::Instant::now();
        let tries = this.tries.as_mut().poll(cx);
        #[cfg(debug_assertions)]
        {
            let took = polled.elapsed();
            if took > this.poll_slow {
                marks::blocking(this.name, took);
            }
        }
        if let Poll::Ready((result, attempts)) = tries {
            if let Some((answer, span)) = this.open.take() {
                span.end(outcome(&result), attempts);
                answer.send(result);
            }
            return Poll::Ready(());
        }
        if let Some(slow) = &mut this.slow
            && slow.as_mut().poll(cx).is_ready()
        {
            this.slow = None;
            marks::slow(this.name, this.slow_after);
        }
        Poll::Pending
    }
}

fn outcome<T, E>(result: &Result<T, Failure<E>>) -> &'static str {
    match result {
        Ok(_) => "ok",
        Err(Failure::Failed { .. }) => "failed",
        Err(Failure::TimedOut { .. }) => "timed-out",
        Err(Failure::Full(_)) => "refused",
        Err(Failure::Lost) => "lost",
    }
}
