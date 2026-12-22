//! Async calls for immediate mode UIs.
//!
//! A [`Promise`] is the handle of one call: the UI keeps it in its state and reads it each frame, and reading never
//! waits and never runs the call. The call runs on a [`Runtime`] (tokio, the browser's event loop, or a test's hand)
//! and its answer wakes the UI ([`Wake`]): with the `egui` feature, a frame of the viewport that made the call.
//!
//! - Sending never blocks: a runtime with [`Settings::calls_max`] calls running refuses the next one at once
//!   ([`Failure::Full`]).
//! - Dropping a promise cancels its call.
//! - A read retries with backoff on transient errors ([`Transient`], [`Spec::retry_if`]); a command runs once unless
//!   marked idempotent. The person can always run a failed call again ([`Promise::retry`]).
//! - With the `logweaver` feature each call is a span (`promise`) with its name, kind, outcome and tries; retries,
//!   slow calls and, in debug builds, polls that block are instants.
//! - A stream is followed the same way ([`Follow`]), into a bounded queue.
//! - [`Statuses`] tells where each promise and follow of a value is; with the `egui` feature it draws them as coloured
//!   squares, with the `derive` feature a struct gets it from its fields.
//!
//! API clients hold a [`Runtime`], set once, and return promises from their methods:
//!
//! ```
//! use im_promise::{Promise, Runtime, Settings, Spec, Wake};
//!
//! struct Client {
//!     runtime: Runtime,
//! }
//!
//! impl Client {
//!     fn temperature(&self) -> Promise<f32, std::io::Error> {
//!         Promise::call(&self.runtime, Spec::read("temperature"), || async { Ok(21.5) })
//!     }
//! }
//!
//! let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
//! let client = Client { runtime };
//! let mut temperature = client.temperature();
//! manual.settle();
//! assert_eq!(temperature.ready(), Some(&21.5));
//! ```

mod cancel;
mod follow;
mod marks;
mod progress;
mod promise;
mod runtime;
mod send;
mod spec;
mod status;
mod wake;

#[cfg(feature = "derive")]
pub use im_promise_derive::Statuses;

pub use follow::{Follow, FollowEnd};
pub use progress::{Progress, Report, STEP_MAX, Unit};
pub use promise::{Failure, Full, Promise, State, Waiting};
#[cfg(feature = "test-support")]
pub use runtime::Manual;
pub use runtime::{InFlight, Runtime, Settings};
pub use send::MaybeSend;
pub use spec::{Backoff, Kind, Spec, Transient};
#[cfg(feature = "derive")]
#[doc(hidden)]
pub use status::derive_support;
pub use status::{Path, Phase, Run, Status, Statuses};
#[cfg(feature = "egui")]
pub use status::{StatusColors, StatusStyle};
pub use wake::Wake;
