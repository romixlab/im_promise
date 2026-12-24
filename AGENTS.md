# Working on im_promise

Guidance for AI agents and contributors. Read this before changing code.

im_promise runs async calls for immediate mode UIs (egui and others). A UI frame holds a `Promise<T, E>` and reads
it without waiting; the call's future runs on a runtime and its answer asks the UI for a frame. The UI thread never
polls a future, so a slow call cannot stall a frame.

## FEATURES.md and CHANGELOG.md

- [FEATURES.md](FEATURES.md) is the only status tracker: every feature, bug and plan with a stable ID (`PROM-3`).
  Update it in the same commit as the code. Never renumber or reuse an ID; obsolete items move to *Dropped and
  superseded*.
- [CHANGELOG.md](CHANGELOG.md) gets an entry under `## [Unreleased]` for every change a user of the crate would
  notice: one line, the feature ID in parentheses, **Breaking:** on an API break. Pure refactors need none.

## Layout

Cargo workspace, edition 2024, one shared version (`[workspace.package]`).

- `im_promise/src/promise/` — `Promise<T, E>`, `State`, `Waiting`, `Failure`, `Full` (`mod.rs`); the slot the
  runtime writes the answer into and the guard that answers `Lost` (`slot.rs`); the task: tries, timeout, backoff,
  the watch that cancels, flags slow and blocking polls and ends the span (`run.rs`).
- `spec.rs` — `Spec` (name, kind, retry test, timeout, backoff), `Kind`, `Backoff`, the `Transient` trait.
- `follow.rs` — `Follow<T>` and its drain task.
- `progress.rs` — `Progress`, `Report`, `Unit`.
- `runtime/` — `Runtime`, `Settings`, the in-flight list and its tickets (`mod.rs`); the backends: tokio
  (`on_tokio.rs`), web (`on_web.rs`, wasm32 only), manual (`manual.rs`, feature `test-support`).
- `wake.rs` — `Wake`: egui (feature `egui`), a function, or none.
- `marks.rs` — the logweaver callsites (feature `logweaver`), no-ops without it.
- `status/` — `Statuses`, `Status`, `Phase`, `Path` (`mod.rs`, `path.rs`), the words (`text.rs`), the egui squares
  (`draw.rs`), what the derive's code calls (`derive_support.rs`).
- `cancel.rs` — the cancel flag with its waker; `send.rs` — `MaybeSend` and the boxed types, `Send` only off wasm32.

`im_promise_derive/` — `#[derive(Statuses)]`, re-exported by the feature `derive`. `im_promise_compile_fail/` — trybuild
cases of the structs it refuses; a crate of its own so that no dev-dependency makes a cycle.

## Commands

```sh
just test            # nextest over all features, then the doctests
just test --changed  # only what changed against main
just lint            # spl check (rustfmt and clippy inside), then clippy for wasm32
cargo fmt --all
```

Before declaring a change done: `just lint` and `just test` pass.

## Design rules

- The UI thread never polls a future, never blocks and never waits on a lock held across work: the slot's lock is
  held only to move the answer in or out.
- Making a call never blocks either: a full runtime answers `Failure::Full` at once.
- Every limit is a field of `Settings` with its default there (calls, follows, queue length, slow thresholds,
  backoff).
- A test never uses real time: the manual runtime moves its clock by hand, tokio tests run on their own runtime and
  wait on a wake, not a sleep.
- The web build (`wasm32-unknown-unknown`) has no threads and its futures are not `Send`: `MaybeSend` is `Send`
  natively and nothing on wasm32. `Promise` and `Follow` are `Send` on both (PROM-11). Code shared by both uses the
  aliases in `send.rs`.

## Dependencies

Every dependency comes from `[workspace.dependencies]` with `default-features = false`. No C is built.
`wasm-bindgen-shared` (through `wasm-bindgen-futures`, the web backend's spawn) declares `links` without building C,
so spirit_level's `no-sys-crates` allows it. It allows two more, which only the image snapshots bring (`egui_kittest`,
a dev-dependency): `pkg-config` (`wayland-sys` under wgpu looks up a system library) and `rayon-core` (the image diff).

## Code conventions

- Public items have doc comments with a one-sentence first paragraph.
- No `unwrap` in library code; `expect` says why it cannot fail. A poisoned lock panics.
- A lint exception is `#[expect(lint, reason = "...")]`.
- No `unsafe` (the workspace forbids it).

## Tests

Unit tests beside the code for pure logic (backoff, progress). Behaviour in one integration-test binary,
`im_promise/tests/it/` with a module per area: calls, retry, follow, marks (logweaver's fake sink), the tokio
backend, the egui wake, the status walk and its squares. The image snapshots need a Vulkan driver (on CI mesa's
software one); `UPDATE_SNAPSHOTS=1` writes them anew. A bug fix starts with a test that fails without it.

## Commits

Conventional Commits with the crate or area as scope: `feat(promise): ...`, `fix(follow): ...`. Short imperative
subject, blank line, a body with what and why and a `Tested:` line. Feature IDs go last in the subject:
`feat(follow): count gaps (PROM-4)`.

## Versions

Session commits add CHANGELOG entries under `[Unreleased]` without a version bump. A release commit
(`release: x.y.z`) moves them under the new version's heading and bumps `[workspace.package] version`.
