# Changelog

Every change a user of the crate would notice, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- `Promise<T, E>`: a call's handle read each frame, its future run on a runtime (PROM-1).
- Retry per call: reads retry transient errors with backoff, commands run once, a person's Retry (PROM-2).
- Dropping a handle cancels its work; a full runtime refuses at once (PROM-3).
- `Follow<T>`: a stream drained into a bounded queue, gaps counted (PROM-4).
- Progress of a call: done, total, unit and step (PROM-5).
- Backends: tokio, the web (wasm32) and a manual one for tests (PROM-6).
- A logweaver span per call; retries, slow calls and blocking polls flagged (PROM-7).
- An answer asks egui for a frame of the viewport that made the call (PROM-8).
- `Statuses`: a coloured square or a grid line per promise in egui, details on hover (PROM-9).
- `#[derive(Statuses)]` shows every promise and follow of a struct at once (PROM-10).
- `Promise` and `Follow` are `Send` on the web too; use on another thread panics there (PROM-11).
- `Display` for `Report` and `FollowEnd`; `FollowEnd` is an `Error` (PROM-9).

### Changed

- **Breaking:** egui 0.38.1 instead of 0.36; an app moves its own egui with it (PROM-8, PROM-9).
