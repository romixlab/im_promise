//! How far a call is, told by its future and read by the UI.

use std::fmt;
use std::sync::{Arc, Mutex};

use crate::wake::Target;

/// Longest step text kept, in characters.
pub const STEP_MAX: usize = 64;

/// What a progress count counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    /// Things: files, records, chunks.
    Items,
    /// Bytes: the UI shows them as KB, MB, GB.
    Bytes,
}

/// How far a call is: a count of a total and the step it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Done so far, in [`Self::unit`].
    pub done: u64,
    /// The whole, when known.
    pub total: Option<u64>,
    /// What `done` and `total` count; `None` until a count is set.
    pub unit: Option<Unit>,
    /// The step the call is on, at most [`STEP_MAX`] characters.
    pub step: Option<String>,
}

impl Report {
    /// The part done, from 0 to 1, when the total is known.
    pub fn fraction(&self) -> Option<f32> {
        let total = self.total.filter(|total| *total > 0)?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a fraction for a bar, not a count"
        )]
        Some((self.done.min(total) as f32) / (total as f32))
    }
}

/// `3 of 12, parsing`, `1.5 MB of 20 MB`: what is known of the count, then the step.
impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(unit) = self.unit {
            unit.amount(f, self.done)?;
            if let Some(total) = self.total {
                f.write_str(" of ")?;
                unit.amount(f, total)?;
            }
        }
        match &self.step {
            Some(step) if self.unit.is_some() => write!(f, ", {step}"),
            Some(step) => f.write_str(step),
            None => Ok(()),
        }
    }
}

impl Unit {
    /// Writes `count` in this unit: things as they are, bytes in B, KB, MB or GB (1024 each).
    fn amount(self, f: &mut fmt::Formatter<'_>, count: u64) -> fmt::Result {
        const STEPS: [&str; 3] = ["KB", "MB", "GB"];
        if self == Self::Items || count < 1024 {
            write!(f, "{count}")?;
            return match self {
                Self::Items => Ok(()),
                Self::Bytes => f.write_str(" B"),
            };
        }
        #[expect(clippy::cast_precision_loss, reason = "a size to read, not a count")]
        let mut value = count as f64 / 1024.0;
        let mut step = 0;
        while value >= 1024.0 && step + 1 < STEPS.len() {
            value /= 1024.0;
            step += 1;
        }
        let decimals = usize::from(value < 10.0);
        write!(f, "{value:.decimals$} {}", STEPS[step])
    }
}

/// Given to a call's future to tell how far it is; each change wakes the UI.
#[derive(Clone)]
pub struct Progress {
    report: Arc<Mutex<Option<Report>>>,
    wake: Target,
}

impl Progress {
    pub(crate) fn new(wake: Target) -> Self {
        Self {
            report: Arc::new(Mutex::new(None)),
            wake,
        }
    }

    /// Sets the count: `done` of `total` in `unit`.
    pub fn set(&self, done: u64, total: Option<u64>, unit: Unit) {
        self.change(|report| {
            report.done = done;
            report.total = total;
            report.unit = Some(unit);
        });
    }

    /// Sets the step text, cut at [`STEP_MAX`] characters.
    pub fn step(&self, text: &str) {
        let step: String = text.chars().take(STEP_MAX).collect();
        self.change(|report| report.step = Some(step));
    }

    fn change(&self, change: impl FnOnce(&mut Report)) {
        {
            let mut report = self
                .report
                .lock()
                .expect("a progress lock is never poisoned: no code panics holding it");
            change(report.get_or_insert_with(Report::default));
        }
        self.wake.wake();
    }

    /// The report so far, `None` while the future told nothing.
    pub(crate) fn report(&self) -> Option<Report> {
        self.report
            .lock()
            .expect("a progress lock is never poisoned: no code panics holding it")
            .clone()
    }

    /// Forgets the report: a new try starts from nothing.
    pub(crate) fn clear(&self) {
        *self
            .report
            .lock()
            .expect("a progress lock is never poisoned: no code panics holding it") = None;
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Progress").field(&self.report()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_needs_a_total() {
        let mut report = Report {
            done: 3,
            ..Report::default()
        };
        assert_eq!(report.fraction(), None);
        report.total = Some(4);
        assert_eq!(report.fraction(), Some(0.75));
        report.done = 9;
        assert_eq!(report.fraction(), Some(1.0));
    }

    #[test]
    fn a_report_reads_as_words() {
        let mut report = Report {
            done: 3,
            total: Some(12),
            unit: Some(Unit::Items),
            step: Some("parsing".to_owned()),
        };
        assert_eq!(report.to_string(), "3 of 12, parsing");
        report.unit = None;
        assert_eq!(report.to_string(), "parsing");
        report = Report {
            done: 1_572_864,
            total: Some(20 << 20),
            unit: Some(Unit::Bytes),
            step: None,
        };
        assert_eq!(report.to_string(), "1.5 MB of 20 MB");
        report.total = None;
        report.done = 5000 << 30;
        assert_eq!(report.to_string(), "5000 GB");
    }

    #[test]
    fn step_is_cut() {
        let progress = Progress::new(Target::None);
        progress.step(&"x".repeat(STEP_MAX * 2));
        let step = progress
            .report()
            .and_then(|report| report.step)
            .expect("a step was set");
        assert_eq!(step.chars().count(), STEP_MAX);
    }
}
