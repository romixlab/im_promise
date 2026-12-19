//! What a call is: its name, whether it reads or changes, how it retries and how long it may take.

use std::fmt;
use std::num::NonZeroU8;
use std::time::Duration;

/// What kind of work a call is: it decides whether the call retries by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Reads state: runs again after a transient error.
    Read,
    /// Changes state: runs once, unless marked idempotent.
    Command,
    /// Ad-hoc work from [`crate::Promise::spawn`]: runs once.
    Spawn,
    /// A followed stream ([`crate::Follow`]).
    Follow,
}

impl Kind {
    /// The kind as one word, for logs and debug views.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Command => "command",
            Self::Spawn => "spawn",
            Self::Follow => "follow",
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether an error is worth another try: a lost link or a busy device is, a refused argument is not.
pub trait Transient {
    /// True when the same call may succeed if made again.
    fn is_transient(&self) -> bool;
}

impl Transient for std::io::Error {
    fn is_transient(&self) -> bool {
        use std::io::ErrorKind;
        matches!(
            self.kind(),
            ErrorKind::TimedOut
                | ErrorKind::Interrupted
                | ErrorKind::WouldBlock
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::NotConnected
                | ErrorKind::BrokenPipe
        )
    }
}

impl Transient for std::convert::Infallible {
    fn is_transient(&self) -> bool {
        match *self {}
    }
}

/// How a call waits between tries: `first`, then times `factor` each try, at most `delay_max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backoff {
    /// Tries in all, the first one included.
    pub tries_max: NonZeroU8,
    /// The wait after the first failure.
    pub first: Duration,
    /// Each wait is the one before times this.
    pub factor: u32,
    /// The longest wait.
    pub delay_max: Duration,
    /// Each wait is drawn between half of it and all of it, so calls failing together do not retry together.
    pub jitter: bool,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            tries_max: NonZeroU8::new(4).expect("4 is not zero"),
            first: Duration::from_millis(250),
            factor: 2,
            delay_max: Duration::from_secs(5),
            jitter: true,
        }
    }
}

impl Backoff {
    /// The wait after the `failed`-th failure (from 1); `seed` draws the jitter.
    pub fn delay(&self, failed: u8, seed: u64) -> Duration {
        let mut delay = self.first;
        for _ in 1..failed {
            delay = delay.saturating_mul(self.factor);
            if delay >= self.delay_max {
                break;
            }
        }
        let delay = delay.min(self.delay_max);
        if !self.jitter {
            return delay;
        }
        let half = delay / 2;
        let span = u64::try_from(half.as_nanos()).unwrap_or(u64::MAX);
        if span == 0 {
            return delay;
        }
        half + Duration::from_nanos(mix(seed ^ u64::from(failed)) % span)
    }
}

/// splitmix64: spreads a seed over all bits.
fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// What a call is: its name in the log and the UI, its kind, how it retries and how long one try may take.
///
/// A read retries by itself on the errors its [`Transient`] marks; a command never does, unless marked
/// [`idempotent`](Self::idempotent) or given [`retry_if`](Self::retry_if). The person can always run a failed call
/// again ([`crate::Promise::retry`]).
pub struct Spec<E> {
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    pub(crate) retry: Option<fn(&E) -> bool>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) backoff: Option<Backoff>,
}

impl<E> Clone for Spec<E> {
    fn clone(&self) -> Self {
        Self {
            name: self.name,
            kind: self.kind,
            retry: self.retry,
            timeout: self.timeout,
            backoff: self.backoff,
        }
    }
}

impl<E> fmt::Debug for Spec<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spec")
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("retries", &self.retry.is_some())
            .field("timeout", &self.timeout)
            .field("backoff", &self.backoff)
            .finish()
    }
}

impl<E: Transient> Spec<E> {
    /// A read named `name`: retries with backoff on transient errors and timeouts.
    pub fn read(name: &'static str) -> Self {
        Self {
            retry: Some(E::is_transient),
            ..Self::command(name).with_kind(Kind::Read)
        }
    }

    /// Marks a command that may run twice with the same effect: it retries like a read.
    #[must_use]
    pub fn idempotent(mut self) -> Self {
        self.retry = Some(E::is_transient);
        self
    }
}

impl<E> Spec<E> {
    /// A command named `name`: runs once.
    pub fn command(name: &'static str) -> Self {
        Self {
            name,
            kind: Kind::Command,
            retry: None,
            timeout: None,
            backoff: None,
        }
    }

    /// Ad-hoc work named `name`: runs once.
    pub(crate) fn spawn(name: &'static str) -> Self {
        Self::command(name).with_kind(Kind::Spawn)
    }

    fn with_kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    /// Retries on the errors `transient` accepts and on timeouts, whatever the kind.
    #[must_use]
    pub fn retry_if(mut self, transient: fn(&E) -> bool) -> Self {
        self.retry = Some(transient);
        self
    }

    /// Never retries by itself.
    #[must_use]
    pub fn no_retry(mut self) -> Self {
        self.retry = None;
        self
    }

    /// One try may take `after` at most; then it counts as failed ([`crate::Failure::TimedOut`]).
    #[must_use]
    pub fn timeout(mut self, after: Duration) -> Self {
        self.timeout = Some(after);
        self
    }

    /// Waits between tries as `backoff` says instead of the runtime's [`crate::Settings::backoff`].
    #[must_use]
    pub fn backoff(mut self, backoff: Backoff) -> Self {
        self.backoff = Some(backoff);
        self
    }

    /// The call's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// The call's kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether the call retries by itself.
    pub fn retries(&self) -> bool {
        self.retry.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_to_the_cap() {
        let backoff = Backoff {
            jitter: false,
            ..Backoff::default()
        };
        let delays: Vec<_> = (1..=6).map(|n| backoff.delay(n, 0)).collect();
        assert_eq!(
            delays,
            [250, 500, 1000, 2000, 4000, 5000].map(Duration::from_millis)
        );
    }

    #[test]
    fn jitter_stays_between_half_and_all() {
        let backoff = Backoff::default();
        for seed in 0..200 {
            let delay = backoff.delay(3, seed);
            assert!(delay >= Duration::from_millis(500), "{delay:?} under half");
            assert!(
                delay <= Duration::from_millis(1000),
                "{delay:?} over the delay"
            );
        }
    }

    #[test]
    fn a_huge_factor_saturates() {
        let backoff = Backoff {
            factor: u32::MAX,
            jitter: false,
            ..Backoff::default()
        };
        assert_eq!(backoff.delay(200, 0), backoff.delay_max);
    }
}
