use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use im_promise::{Failure, Promise, Spec, State};

use crate::{Bench, Oops};

/// A call failing `failures` times with `transient` errors, then answering its try number.
fn flaky(
    bench: &Bench,
    spec: Spec<Oops>,
    failures: usize,
    transient: bool,
) -> (Promise<usize, Oops>, Arc<AtomicUsize>) {
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&tries);
    let promise = Promise::call(&bench.runtime, spec, move || {
        let try_number = counted.fetch_add(1, Ordering::Relaxed) + 1;
        async move {
            if try_number <= failures {
                Err(Oops { transient })
            } else {
                Ok(try_number)
            }
        }
    });
    (promise, tries)
}

#[test]
fn a_read_retries_transient_errors_with_backoff() {
    let bench = Bench::default();
    let (mut read, tries) = flaky(&bench, Spec::read("read"), 2, true);
    bench.manual.settle();
    assert_eq!(tries.load(Ordering::Relaxed), 1);
    let State::Waiting(waiting) = read.state() else {
        panic!("the read waits to try again");
    };
    assert_eq!(waiting.attempt, 1);
    assert_eq!(waiting.next_try_in, Some(Duration::from_millis(250)));
    bench.manual.advance(Duration::from_millis(250));
    assert_eq!(tries.load(Ordering::Relaxed), 2);
    bench.manual.advance(Duration::from_millis(499));
    assert_eq!(
        tries.load(Ordering::Relaxed),
        2,
        "the second wait is twice the first"
    );
    bench.manual.advance(Duration::from_millis(1));
    assert_eq!(read.ready(), Some(&3));
}

#[test]
fn a_read_gives_up_after_its_tries() {
    let bench = Bench::default();
    let (mut read, tries) = flaky(&bench, Spec::read("read"), usize::MAX, true);
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 4);
    assert!(matches!(
        read.state(),
        State::Failed(Failure::Failed { attempts: 4, .. })
    ));
}

#[test]
fn an_error_that_is_not_transient_is_final() {
    let bench = Bench::default();
    let (mut read, tries) = flaky(&bench, Spec::read("read"), 1, false);
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 1);
    assert!(read.is_err());
}

#[test]
fn a_command_runs_once_and_the_person_retries() {
    let bench = Bench::default();
    let (mut command, tries) = flaky(&bench, Spec::command("save"), 1, true);
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 1);
    assert!(command.is_err());
    assert!(command.can_retry());
    assert!(command.retry());
    bench.manual.settle();
    assert_eq!(command.ready(), Some(&2));
}

#[test]
fn an_idempotent_command_retries_like_a_read() {
    let bench = Bench::default();
    let (mut write, tries) = flaky(&bench, Spec::command("write").idempotent(), 1, true);
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 2);
    assert_eq!(write.ready(), Some(&2));
}

#[test]
fn retry_if_overrides_transient() {
    let bench = Bench::default();
    let (mut read, tries) = flaky(&bench, Spec::read("read").retry_if(|_| true), 1, false);
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 2);
    assert!(read.is_ready());
}

#[test]
fn a_try_times_out_and_a_read_tries_again() {
    let bench = Bench::default();
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&tries);
    let mut read: Promise<(), Oops> = Promise::call(
        &bench.runtime,
        Spec::read("read").timeout(Duration::from_secs(1)),
        move || {
            counted.fetch_add(1, Ordering::Relaxed);
            pending()
        },
    );
    bench.manual.advance(Duration::from_secs(1));
    assert_eq!(tries.load(Ordering::Relaxed), 1);
    assert!(read.is_waiting(), "waiting for the next try");
    bench.manual.advance(Duration::from_secs(60));
    assert_eq!(tries.load(Ordering::Relaxed), 4);
    let State::Failed(Failure::TimedOut { after, attempts }) = read.state() else {
        panic!("the read timed out");
    };
    assert_eq!((*after, *attempts), (Duration::from_secs(1), 4));
}

#[test]
fn a_command_times_out_once() {
    let bench = Bench::default();
    let mut command: Promise<(), Oops> = Promise::call(
        &bench.runtime,
        Spec::command("save").timeout(Duration::from_secs(1)),
        pending,
    );
    bench.manual.advance(Duration::from_secs(1));
    assert!(matches!(
        command.state(),
        State::Failed(Failure::TimedOut { attempts: 1, .. })
    ));
}
