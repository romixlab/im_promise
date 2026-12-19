//! What calls leave in the log: a span per call, instants for retries, slow calls and blocking polls. Without the
//! `logweaver` feature every function here does nothing.

use std::time::Duration;

#[cfg(not(feature = "logweaver"))]
use crate::spec::Kind;

#[cfg(feature = "logweaver")]
mod on {
    use std::time::Duration;

    use logweaver_marks::{ArgKind, AsyncSpan, Callsite, Field, Level, kind};

    use crate::spec::Kind;

    /// A call from its start to its answer, its cancel or its refusal. Never its arguments.
    static CALL: Callsite = Callsite::span("promise")
        .with_fields(&[
            Field::new("name", ArgKind::Str),
            Field::new("kind", ArgKind::Str),
            Field::new("outcome", ArgKind::Str),
            Field::new("attempts", ArgKind::U64),
        ])
        .at(module_path!(), file!(), line!());

    /// A failed try that runs again.
    static RETRY: Callsite = Callsite::instant("promise.retry")
        .with_fields(&[
            Field::new("name", ArgKind::Str),
            Field::new("attempt", ArgKind::U64),
            Field::new("why", ArgKind::Str),
            Field::new("wait_us", ArgKind::U64),
        ])
        .at(module_path!(), file!(), line!());

    /// A call still running at the runtime's `slow_after`.
    static SLOW: Callsite = Callsite::instant("promise.slow")
        .with_level(Level::Warn)
        .with_fields(&[
            Field::new("name", ArgKind::Str),
            Field::new("running_us", ArgKind::U64),
        ])
        .at(module_path!(), file!(), line!());

    /// One poll of a call's future that took long: synchronous work inside an `async fn`.
    static BLOCKING: Callsite = Callsite::instant("promise.blocking")
        .with_level(Level::Warn)
        .with_fields(&[
            Field::new("name", ArgKind::Str),
            Field::new("poll_us", ArgKind::U64),
        ])
        .at(module_path!(), file!(), line!());

    // spirit-level: allow(C0033) a logweaver field carries a u64; the field's name (`_us`) gives the unit
    fn micros(duration: Duration) -> u64 {
        u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
    }

    /// The span of one call, opened on the thread that made it so it joins that thread's trace.
    pub(crate) struct CallSpan(AsyncSpan);

    impl CallSpan {
        pub(crate) fn open(name: &str, kind: Kind) -> Self {
            let mut span = logweaver_marks::async_span_with(&CALL, |call| {
                call.str(0, name);
                call.str(1, kind.as_str());
            });
            span.trace_parent(logweaver_marks::trace::current().as_ref());
            Self(span)
        }

        pub(crate) fn end(mut self, outcome: &str, attempts: u8) {
            self.0.field::<kind::Str, _>("outcome", outcome);
            self.0
                .field::<kind::U64, _>("attempts", &u64::from(attempts));
            self.0.end();
        }
    }

    pub(crate) fn retry(name: &str, attempt: u8, why: &str, wait: Duration) {
        let mut mark = logweaver_marks::instant(&RETRY);
        mark.str(0, name)
            .u64(1, u64::from(attempt))
            .str(2, why)
            .u64(3, micros(wait));
    }

    pub(crate) fn slow(name: &str, running: Duration) {
        let mut mark = logweaver_marks::instant(&SLOW);
        mark.str(0, name).u64(1, micros(running));
    }

    pub(crate) fn blocking(name: &str, poll: Duration) {
        let mut mark = logweaver_marks::instant(&BLOCKING);
        mark.str(0, name).u64(1, micros(poll));
    }
}

#[cfg(feature = "logweaver")]
pub(crate) use on::CallSpan;

#[cfg(not(feature = "logweaver"))]
pub(crate) struct CallSpan;

#[cfg(not(feature = "logweaver"))]
impl CallSpan {
    pub(crate) fn open(_name: &str, _kind: Kind) -> Self {
        Self
    }

    #[expect(
        clippy::unused_self,
        reason = "the same call as the logweaver span's, which ends the span it takes"
    )]
    pub(crate) fn end(self, _outcome: &str, _attempts: u8) {}
}

pub(crate) fn retry(name: &str, attempt: u8, why: &str, wait: Duration) {
    #[cfg(feature = "logweaver")]
    on::retry(name, attempt, why, wait);
    #[cfg(not(feature = "logweaver"))]
    let _ = (name, attempt, why, wait);
}

pub(crate) fn slow(name: &str, running: Duration) {
    #[cfg(feature = "logweaver")]
    on::slow(name, running);
    #[cfg(not(feature = "logweaver"))]
    let _ = (name, running);
}

pub(crate) fn blocking(name: &str, poll: Duration) {
    #[cfg(feature = "logweaver")]
    on::blocking(name, poll);
    #[cfg(not(feature = "logweaver"))]
    let _ = (name, poll);
}
