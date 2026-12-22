//! What the code of `#[derive(Statuses)]` calls; not for use by hand.
//!
//! The macro sees a field's type as written, not whether it implements [`Statuses`]. Method lookup does: on a
//! `&mut Probe<T>` it finds [`Walked::walk`] first when `T` has it, and only then [`Other::walk`], a step of
//! auto-reference further.

use super::{Path, Status, Statuses};

/// A field whose type may implement [`Statuses`].
#[derive(Debug)]
pub struct Probe<'a, T: ?Sized>(pub &'a mut T);

/// The lookup's first find: the type implements [`Statuses`].
pub trait Walked {
    /// Walks the field.
    fn walk(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>));
}

impl<T: Statuses + ?Sized> Walked for Probe<'_, T> {
    fn walk(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {
        self.0.for_each_status(path, visit);
    }
}

/// The lookup's second find: any other type.
pub trait Other {
    /// Does nothing: the field has no status.
    fn walk(&mut self, path: &Path<'_>, visit: &mut dyn FnMut(&Path<'_>, &Status<'_>));
}

impl<T: ?Sized> Other for &mut Probe<'_, T> {
    fn walk(&mut self, _path: &Path<'_>, _visit: &mut dyn FnMut(&Path<'_>, &Status<'_>)) {}
}
