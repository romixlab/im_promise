//! A status in words.

use std::error::Error;
use std::fmt;
use std::time::Duration;

use super::{Path, Phase, Run, Status};
use crate::Waiting;

impl fmt::Display for Phase<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Idle => f.write_str("idle"),
            Self::Waiting(waiting) => runs(f, waiting),
            Self::Done(run) => {
                f.write_str("done")?;
                ran(f, "in", run.as_ref())
            }
            Self::Failed { error, run } => {
                f.write_str("failed")?;
                ran(f, "after", run.as_ref())?;
                write!(f, ": {error}")
            }
            Self::Open {
                since,
                queued,
                missed,
            } => {
                write!(f, "open {}", Time(*since))?;
                if *queued > 0 {
                    write!(f, ", {queued} queued")?;
                }
                if *missed > 0 {
                    write!(f, ", {missed} dropped")?;
                }
                Ok(())
            }
            Self::Ended => f.write_str("ended"),
        }
    }
}

fn runs(f: &mut fmt::Formatter<'_>, waiting: &Waiting) -> fmt::Result {
    write!(f, "waiting {}", Time(waiting.since))?;
    if waiting.attempt > 1 || waiting.next_try_in.is_some() {
        write!(f, ", try {}", waiting.attempt)?;
    }
    if let Some(next) = waiting.next_try_in {
        write!(f, " failed, next in {}", Time(next))?;
    }
    match &waiting.progress {
        Some(report) => write!(f, ", {report}"),
        None => Ok(()),
    }
}

fn ran(f: &mut fmt::Formatter<'_>, word: &str, run: Option<&Run>) -> fmt::Result {
    let Some(run) = run else {
        return Ok(());
    };
    write!(f, " {word} {}", Time(run.took))?;
    if run.attempts > 1 {
        write!(f, ", {} tries", run.attempts)?;
    }
    Ok(())
}

impl Status<'_> {
    /// All there is to say, a line each: `path` and the call's name, the state, the error's sources.
    pub fn details(&self, path: &Path<'_>) -> String {
        let mut text = if path.is_root() {
            self.name.to_owned()
        } else {
            let path = path.to_string();
            if self.name.is_empty() || self.name == path {
                path
            } else {
                format!("{path} ({})", self.name)
            }
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text += &self.phase.to_string();
        if let Phase::Failed { error, .. } = &self.phase {
            let mut source = error.source();
            while let Some(error) = source {
                text.push_str("\nCaused by: ");
                text.push_str(&error.to_string());
                source = error.source();
            }
        }
        text
    }
}

/// A time to read: `250 ms`, `3.2 s`, `2 min 5 s`, `1 h 3 min`.
struct Time(Duration);

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.0.as_secs();
        match seconds {
            0 => write!(f, "{} ms", self.0.as_millis()),
            1..10 => write!(f, "{seconds}.{} s", self.0.subsec_millis() / 100),
            10..60 => write!(f, "{seconds} s"),
            60..3600 => write!(f, "{} min {} s", seconds / 60, seconds % 60),
            _ => write!(f, "{} h {} min", seconds / 3600, seconds / 60 % 60),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Report, Unit};

    #[test]
    fn times_read_in_their_own_scale() {
        let shown = |millis| Time(Duration::from_millis(millis)).to_string();
        assert_eq!(shown(250), "250 ms");
        assert_eq!(shown(3_290), "3.2 s");
        assert_eq!(shown(59_999), "59 s");
        assert_eq!(shown(125_000), "2 min 5 s");
        assert_eq!(shown(3_780_000), "1 h 3 min");
    }

    #[test]
    fn a_waiting_call_tells_its_try_and_progress() {
        let mut waiting = Waiting {
            since: Duration::from_secs(12),
            attempt: 1,
            next_try_in: None,
            progress: None,
        };
        assert_eq!(Phase::Waiting(waiting.clone()).to_string(), "waiting 12 s");
        waiting.next_try_in = Some(Duration::from_millis(500));
        assert_eq!(
            Phase::Waiting(waiting.clone()).to_string(),
            "waiting 12 s, try 1 failed, next in 500 ms"
        );
        waiting.attempt = 2;
        waiting.next_try_in = None;
        waiting.progress = Some(Report {
            done: 512,
            total: Some(1536),
            unit: Some(Unit::Bytes),
            step: Some("reading".to_owned()),
        });
        assert_eq!(
            Phase::Waiting(waiting).to_string(),
            "waiting 12 s, try 2, 512 B of 1.5 KB, reading"
        );
    }
}
