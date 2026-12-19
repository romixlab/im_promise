# Features

The status of every feature, known bug and plan of im_promise, by stable ID. IDs are never renumbered or reused.

Status: ✅ done, 🚧 in progress, 📋 planned, 🐛 bug.

## PROM: promises and follows

- **PROM-1 promise handle** ✅ `Promise<T, E>` read each frame without waiting: `state`, `ready`, `ready_if_unseen`,
  `take_ready`, `peek_done`; the runtime writes the answer, the UI thread never polls the future
  (`im_promise/src/promise/`).
- **PROM-2 retry policy** ✅ `Spec` per call: a read retries transient errors (`Transient`), a command runs once,
  `idempotent`, `retry_if`, a timeout per try, `Backoff` with jitter; `Promise::retry` and `restart` for a person's
  Retry (`im_promise/src/spec.rs`, `promise/run.rs`).
- **PROM-3 cancel and limits** ✅ Dropping a promise or follow cancels its work; a runtime holds at most
  `calls_max` calls and `follows_max` follows and refuses more at once (`Failure::Full`); a task lost with its
  runtime answers `Failure::Lost` (`runtime/mod.rs`, `cancel.rs`, `promise/slot.rs`).
- **PROM-4 followed streams** ✅ `Follow<T>`: a stream drained on the runtime into a bounded queue, gaps counted,
  its end told, `restart` (`im_promise/src/follow.rs`).
- **PROM-5 progress** ✅ `Promise::call_with` hands the call a `Progress`: done and total with a unit, a step's text;
  `Waiting` shows it with the try and the wait before the next one (`im_promise/src/progress.rs`).
- **PROM-6 backends** ✅ `Runtime::tokio` on a tokio handle, `Runtime::web` on wasm32 (spawn_local, gloo timers),
  `Runtime::manual` for tests with a clock moved by hand (`im_promise/src/runtime/`).
- **PROM-7 call log** ✅ With the feature `logweaver`: an async span per call (name, kind, outcome, tries) in the
  making thread's trace, instants for each retry, a call running past `slow_after`, and in debug builds a poll past
  `poll_slow` (`im_promise/src/marks.rs`).
- **PROM-8 frame wake** ✅ `Wake::egui`: an answer, a progress change or a followed item asks egui for a frame of the
  viewport that made the call; `Wake::from_fn` for other UIs (`im_promise/src/wake.rs`).

## Dropped and superseded

Nothing yet.
