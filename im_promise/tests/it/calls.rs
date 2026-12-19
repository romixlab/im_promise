use std::future::pending;
use std::time::Duration;

use im_promise::{Failure, Kind, Promise, Settings, Spec, State, Unit};

use crate::{Bench, Counter, Oops};

#[test]
fn the_answer_comes_from_the_runtime_and_wakes() {
    let bench = Bench::default();
    let mut answer: Promise<u32, Oops> =
        Promise::call(&bench.runtime, Spec::read("answer"), || async { Ok(42) });
    assert!(
        matches!(answer.state(), State::Waiting(_)),
        "nothing runs before the runtime does"
    );
    assert_eq!(bench.wakes(), 0);
    bench.manual.settle();
    assert_eq!(bench.wakes(), 1, "the answer wakes once");
    assert_eq!(answer.ready(), Some(&42));
    assert_eq!(answer.take_ready(), Some(42));
    assert!(answer.is_empty());
}

#[test]
fn ready_if_unseen_answers_once() {
    let bench = Bench::default();
    let mut answer: Promise<u32, Oops> =
        Promise::call(&bench.runtime, Spec::read("answer"), || async { Ok(1) });
    bench.manual.settle();
    assert_eq!(answer.ready_if_unseen(), Some(&1));
    assert_eq!(answer.ready_if_unseen(), None);
    assert_eq!(answer.ready(), Some(&1));
}

#[test]
fn done_and_error_answer_at_once() {
    let mut done: Promise<u32, Oops> = Promise::done(7, "cached");
    assert_eq!(done.ready(), Some(&7));
    let mut failed: Promise<u32, Oops> = Promise::error(Oops { transient: false }, "refused");
    assert!(matches!(
        failed.state(),
        State::Failed(Failure::Failed { attempts: 0, .. })
    ));
    assert!(
        !failed.can_retry(),
        "an error made by hand has no call to run again"
    );
    let mut empty: Promise<u32, Oops> = Promise::empty("nothing");
    assert!(matches!(empty.state(), State::Empty));
}

#[test]
fn dropping_cancels_the_call() {
    let bench = Bench::default();
    let counter = Counter::default();
    let held = counter.clone();
    let call: Promise<u32, Oops> =
        Promise::call(&bench.runtime, Spec::command("forever"), move || {
            let guard = held.guard();
            async move {
                let _guard = guard;
                pending::<Result<u32, Oops>>().await
            }
        });
    bench.manual.settle();
    assert_eq!(counter.made(), 1);
    assert_eq!(bench.runtime.in_flight().len(), 1);
    drop(call);
    bench.manual.settle();
    assert_eq!(counter.dropped(), 1, "the future is dropped");
    assert_eq!(bench.manual.tasks(), 0);
    assert_eq!(bench.runtime.in_flight().len(), 0);
    assert_eq!(bench.wakes(), 0, "a cancelled call wakes nobody");
}

#[test]
fn a_full_runtime_refuses_at_once() {
    let bench = Bench::new(Settings {
        calls_max: 1,
        ..Settings::default()
    });
    let mut first: Promise<(), Oops> =
        Promise::call(&bench.runtime, Spec::command("first"), pending);
    let mut second: Promise<(), Oops> =
        Promise::call(&bench.runtime, Spec::command("second"), || async { Ok(()) });
    let State::Failed(Failure::Full(full)) = second.state() else {
        panic!("the second call is refused");
    };
    assert_eq!((full.max, full.kind), (1, Kind::Command));
    first.cancel();
    bench.manual.settle();
    assert!(second.retry(), "room again");
    bench.manual.settle();
    assert!(second.is_ready());
}

#[test]
fn spawn_runs_once() {
    let bench = Bench::default();
    let mut work: Promise<u32, Oops> = Promise::spawn(&bench.runtime, "work", async {
        Err(Oops { transient: true })
    });
    bench.manual.settle();
    assert!(matches!(
        work.state(),
        State::Failed(Failure::Failed { attempts: 1, .. })
    ));
    assert!(!work.can_retry());
    assert!(!work.retry());
}

#[test]
fn restart_drops_the_running_call() {
    let bench = Bench::default();
    let counter = Counter::default();
    let held = counter.clone();
    let mut tries = 0;
    let mut call: Promise<u32, Oops> =
        Promise::call(&bench.runtime, Spec::read("search"), move || {
            tries += 1;
            let guard = held.guard();
            let first = tries == 1;
            async move {
                let _guard = guard;
                if first {
                    pending::<()>().await;
                }
                Ok(2)
            }
        });
    bench.manual.settle();
    assert!(call.restart());
    bench.manual.settle();
    assert_eq!(
        counter.dropped(),
        2,
        "the first future is dropped, the second ended"
    );
    assert_eq!(call.ready(), Some(&2));
}

#[test]
fn progress_shows_while_waiting() {
    let bench = Bench::default();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let rx = std::sync::Mutex::new(rx);
    let mut call: Promise<(), Oops> =
        Promise::call_with(&bench.runtime, Spec::command("open"), move |progress| {
            let progress = progress.clone();
            progress.set(230, Some(744), Unit::Bytes);
            progress.step("tapes");
            let done = rx.lock().expect("one maker at a time").try_recv().is_ok();
            async move {
                if !done {
                    pending::<()>().await;
                }
                Ok(())
            }
        });
    drop(tx);
    bench.manual.advance(Duration::from_millis(300));
    let State::Waiting(waiting) = call.state() else {
        panic!("the call runs");
    };
    assert_eq!(waiting.since, Duration::from_millis(300));
    let report = waiting.progress.expect("the call told its progress");
    assert_eq!(
        (report.done, report.total, report.unit),
        (230, Some(744), Some(Unit::Bytes))
    );
    assert_eq!(report.step.as_deref(), Some("tapes"));
    assert!(bench.wakes() >= 2, "each progress change wakes");
}

#[test]
fn in_flight_lists_running_calls() {
    let bench = Bench::default();
    let _call: Promise<(), Oops> = Promise::call(&bench.runtime, Spec::read("slow read"), pending);
    bench.manual.advance(Duration::from_secs(2));
    let flight = bench.runtime.in_flight();
    assert_eq!(flight.len(), 1);
    assert_eq!(
        (flight[0].name, flight[0].kind, flight[0].attempt),
        ("slow read", Kind::Read, 1)
    );
    assert_eq!(flight[0].age, Duration::from_secs(2));
}
