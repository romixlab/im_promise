//! The mark sink is the process's: these tests drain one at a time and read only the marks of their own calls, so
//! they pass whether tests share a process (cargo test) or not (nextest).

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use im_promise::{Promise, Settings, Spec};
use logweaver_marks::fakes::{Collect, Kept, Owned};
use logweaver_marks::{AsyncEnd, Drain, Filter, Level, set_filter};

use crate::{Bench, Oops};

/// Held while a test makes its calls and drains: a drain takes every thread's marks, another test's too.
static DRAINING: Mutex<()> = Mutex::new(());

fn draining() -> MutexGuard<'static, ()> {
    DRAINING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn drained() -> Collect {
    let mut sink = Collect::default();
    Drain::new().drain(&mut sink);
    sink
}

/// The marks of the callsite named `name` for the call named `call` (every callsite has the call's name first).
fn named<'a>(sink: &'a Collect, name: &str, call: &str) -> Vec<&'a Kept> {
    let ids: Vec<_> = sink
        .callsites
        .iter()
        .filter(|(_, callsite)| callsite.name() == name)
        .map(|(id, _)| *id)
        .collect();
    sink.marks
        .iter()
        .filter(|mark| ids.contains(&mark.callsite))
        .filter(|mark| mark.args.contains(&(0, text(call))))
        .collect()
}

fn text(value: &str) -> Owned {
    Owned::Str(value.to_owned())
}

#[test]
fn a_call_leaves_its_span_retries_and_slowness() {
    let _draining = draining();
    set_filter(Filter::up_to(Level::Trace));
    let bench = Bench::new(Settings {
        poll_slow: Duration::from_millis(1),
        ..Bench::default().runtime.settings().to_owned()
    });
    let mut tries = 0_u32;
    let mut read: Promise<(), Oops> =
        Promise::call(&bench.runtime, Spec::read("marks.retried"), move || {
            tries += 1;
            let failed = tries == 1;
            async move {
                if failed {
                    return Err(Oops { transient: true });
                }
                // Synchronous work inside the future: what the blocking detector is for.
                std::thread::sleep(Duration::from_millis(5));
                Ok(())
            }
        });
    bench.manual.advance(Duration::from_secs(2));
    assert!(read.is_ready());

    let sink = drained();
    let spans = named(&sink, "promise", "marks.retried");
    assert_eq!(spans.len(), 1, "one span per call: {spans:?}");
    let span = spans[0];
    assert_eq!(span.async_end, Some(AsyncEnd::Ended));
    assert!(span.args.contains(&(0, text("marks.retried"))));
    assert!(span.args.contains(&(1, text("read"))));
    assert!(span.args.contains(&(2, text("ok"))));
    assert!(span.args.contains(&(3, Owned::U64(2))));

    let retries = named(&sink, "promise.retry", "marks.retried");
    assert_eq!(retries.len(), 1);
    assert!(retries[0].args.contains(&(2, text("failed"))));

    if cfg!(debug_assertions) {
        assert_eq!(
            named(&sink, "promise.blocking", "marks.retried").len(),
            1,
            "the sleeping poll is flagged"
        );
    }
    assert!(
        named(&sink, "promise.slow", "marks.retried").is_empty(),
        "answered within slow_after"
    );
}

#[test]
fn a_slow_call_is_flagged_once_and_its_drop_is_a_cancel() {
    let _draining = draining();
    set_filter(Filter::up_to(Level::Trace));
    let bench = Bench::default();
    let read: Promise<(), Oops> = Promise::call(
        &bench.runtime,
        Spec::read("marks.slow"),
        std::future::pending,
    );
    bench.manual.advance(Duration::from_secs(5));
    drop(read);
    bench.manual.settle();
    let sink = drained();
    assert_eq!(
        named(&sink, "promise.slow", "marks.slow").len(),
        1,
        "running past slow_after is flagged once"
    );
    let spans = named(&sink, "promise", "marks.slow");
    assert_eq!(spans.len(), 1);
    assert!(spans[0].args.contains(&(2, text("cancelled"))));
}
