//! Where the promises and follows of a value are: one of them, a collection, or a struct that derives [`Statuses`].

#[cfg(feature = "derive")]
#[doc(hidden)]
pub mod derive_support;
#[cfg(feature = "egui")]
mod draw;
mod path;
mod text;

use std::collections::{BTreeMap, HashMap};
use std::error::Error;
use std::fmt::Display;
use std::time::Duration;

#[cfg(feature = "egui")]
pub use draw::{StatusColors, StatusStyle};
pub use path::Path;

use crate::follow::{Follow, FollowEnd};
use crate::promise::{Failure, Promise, State, Waiting};

/// How long an ended call took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    /// From its start to its answer, the waits between tries included.
    pub took: Duration,
    /// Tries made.
    pub attempts: u8,
}

/// Where one promise or follow is, borrowed from it.
#[derive(Clone, Debug)]
pub struct Status<'a> {
    /// The call's name.
    pub name: &'static str,
    /// Where it is.
    pub phase: Phase<'a>,
}

/// Where a call or a followed stream is; displayed as one line of words.
#[derive(Clone, Debug)]
pub enum Phase<'a> {
    /// No call was made, or its answer was taken.
    Idle,
    /// The call runs.
    Waiting(Waiting),
    /// The call answered with a value; the run is `None` for a value given without a call.
    Done(Option<Run>),
    /// The call has no value, or the stream stopped before its end.
    Failed {
        /// What went wrong, with its sources.
        error: &'a (dyn Error + 'static),
        /// The run, `None` when the call never started and for streams.
        run: Option<Run>,
    },
    /// The stream is followed.
    Open {
        /// Since it was opened.
        since: Duration,
        /// Items waiting to be taken.
        queued: usize,
        /// Items dropped for a full queue and not yet told by [`Follow::gap`].
        missed: u64,
    },
    /// The stream ended.
    Ended,
}

/// Has promises and follows whose status can be shown: one, a collection of them, or a struct that derives this.
///
/// Reading a status takes an arrived answer in, as [`Promise::poll`] does, and changes nothing else: a value not seen
/// yet stays unseen. An error type must be a [`std::error::Error`].
///
/// With the `egui` feature, `status_ui` draws a coloured square for each, its details on hover:
///
/// ```
/// # #[cfg(feature = "egui")]
/// # fn show(ui: &mut egui::Ui) {
/// use im_promise::{Promise, Statuses};
///
/// let mut save: Promise<(), std::io::Error> = Promise::empty("save");
/// ui.horizontal(|ui| {
///     if ui.button("Save").clicked() { /* save = client.save(); */ }
///     save.status_ui(ui);
/// });
/// # }
/// ```
///
/// With the `derive` feature a struct gets it from its fields, see the derive macro of the same name.
#[diagnostic::on_unimplemented(
    message = "the status of `{Self}` cannot be shown",
    note = "a promise's error type must implement `std::error::Error`, a map's key `Display` and `Ord`",
    note = "under `#[derive(Statuses)]`, `#[status(skip)]` leaves a field out"
)]
pub trait Statuses {
    /// Calls `visit` with the path and status of each promise and follow, always in the same order; `path` is where
    /// `self` sits, [`Path::ROOT`] at the top.
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>));

    /// Draws a square per promise and follow, coloured by its state, in a row that wraps; one handle alone is a bare
    /// square. Details on hover.
    #[cfg(feature = "egui")]
    fn status_ui(&mut self, ui: &mut egui::Ui) -> egui::Response {
        self.status_ui_with(ui, &StatusStyle::default())
    }

    /// As [`status_ui`](Self::status_ui), in `style`.
    #[cfg(feature = "egui")]
    fn status_ui_with(&mut self, ui: &mut egui::Ui, style: &StatusStyle) -> egui::Response {
        draw::row(ui, self, style)
    }

    /// Draws a line per promise and follow: its square, its path and its state in words.
    #[cfg(feature = "egui")]
    fn status_grid(&mut self, ui: &mut egui::Ui) -> egui::Response {
        self.status_grid_with(ui, &StatusStyle::default())
    }

    /// As [`status_grid`](Self::status_grid), in `style`.
    #[cfg(feature = "egui")]
    fn status_grid_with(&mut self, ui: &mut egui::Ui, style: &StatusStyle) -> egui::Response {
        draw::grid(ui, self, style)
    }
}

impl<T, E: Error + 'static> Promise<T, E> {
    fn with_status<R>(&mut self, read: impl FnOnce(&Status<'_>) -> R) -> R {
        let name = self.name();
        self.poll();
        let run = self.last_run();
        let phase = match self.state() {
            State::Empty => Phase::Idle,
            State::Waiting(waiting) => Phase::Waiting(waiting),
            State::Done(_) => Phase::Done(run),
            State::Failed(failure) => Phase::Failed {
                error: match failure {
                    Failure::Failed { error, .. } => error,
                    Failure::Full(full) => full,
                    Failure::TimedOut { .. } | Failure::Lost => failure,
                },
                run,
            },
        };
        read(&Status { name, phase })
    }
}

impl<T, E: Error + 'static> Statuses for Promise<T, E> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        self.with_status(|status| visit(path, status));
    }

    #[cfg(feature = "egui")]
    fn status_ui_with(&mut self, ui: &mut egui::Ui, style: &StatusStyle) -> egui::Response {
        self.with_status(|status| draw::square(ui, &Path::ROOT, status, style))
    }
}

impl<T> Follow<T> {
    fn with_status<R>(&mut self, read: impl FnOnce(&Status<'_>) -> R) -> R {
        let end = self.ended();
        let phase = match &end {
            None => Phase::Open {
                since: self.age(),
                queued: self.queued(),
                missed: self.missed(),
            },
            Some(FollowEnd::Ended) => Phase::Ended,
            Some(FollowEnd::Full(full)) => Phase::Failed {
                error: full,
                run: None,
            },
            Some(lost @ FollowEnd::Lost) => Phase::Failed {
                error: lost,
                run: None,
            },
        };
        read(&Status {
            name: self.name(),
            phase,
        })
    }
}

impl<T> Statuses for Follow<T> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        self.with_status(|status| visit(path, status));
    }

    #[cfg(feature = "egui")]
    fn status_ui_with(&mut self, ui: &mut egui::Ui, style: &StatusStyle) -> egui::Response {
        self.with_status(|status| draw::square(ui, &Path::ROOT, status, style))
    }
}

impl<S: Statuses> Statuses for [S] {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        for (index, item) in self.iter_mut().enumerate() {
            item.for_each_status(&path.item(&index), visit);
        }
    }
}

impl<S: Statuses, const N: usize> Statuses for [S; N] {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        self.as_mut_slice().for_each_status(path, visit);
    }
}

impl<S: Statuses> Statuses for Vec<S> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        self.as_mut_slice().for_each_status(path, visit);
    }
}

impl<S: Statuses> Statuses for Option<S> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        if let Some(item) = self {
            item.for_each_status(path, visit);
        }
    }
}

impl<S: Statuses + ?Sized> Statuses for Box<S> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        (**self).for_each_status(path, visit);
    }
}

impl<K: Display + Ord, S: Statuses> Statuses for BTreeMap<K, S> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        for (key, item) in self {
            item.for_each_status(&path.item(key), visit);
        }
    }
}

/// Visited in the order of the keys, so a square keeps its place.
impl<K: Display + Ord, V: Statuses, S> Statuses for HashMap<K, V, S> {
    fn for_each_status(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        let mut items: Vec<(&K, &mut V)> = self.iter_mut().collect();
        items.sort_unstable_by_key(|(key, _)| *key);
        for (key, item) in items {
            item.for_each_status(&path.item(key), visit);
        }
    }
}
