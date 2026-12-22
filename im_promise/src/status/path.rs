//! Where a promise sits in the value walked.

use std::fmt;

/// Where a promise sits in the value walked, displayed as `jobs[3].read`; the root displays as nothing.
///
/// A path borrows its parent and formats only when displayed, so a walk allocates nothing for it.
#[derive(Clone, Copy)]
pub struct Path<'a>(Step<'a>);

#[derive(Clone, Copy)]
enum Step<'a> {
    Root,
    Field(&'a Path<'a>, &'a str),
    Item(&'a Path<'a>, &'a dyn fmt::Display),
}

impl Path<'static> {
    /// The value walked itself.
    pub const ROOT: Self = Self(Step::Root);
}

impl Path<'_> {
    /// The path of the field `name` of what is here.
    pub fn field<'b>(&'b self, name: &'b str) -> Path<'b> {
        Path(Step::Field(self, name))
    }

    /// The path of the item at `key` of the collection here.
    pub fn item<'b>(&'b self, key: &'b dyn fmt::Display) -> Path<'b> {
        Path(Step::Item(self, key))
    }

    /// Whether this is the value walked itself.
    pub fn is_root(&self) -> bool {
        matches!(self.0, Step::Root)
    }
}

impl fmt::Display for Path<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Step::Root => Ok(()),
            Step::Field(parent, name) if parent.is_root() => f.write_str(name),
            Step::Field(parent, name) => write!(f, "{parent}.{name}"),
            Step::Item(parent, key) => write!(f, "{parent}[{key}]"),
        }
    }
}

impl fmt::Debug for Path<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Path({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_reads_as_the_code_that_reaches_it() {
        let root = Path::ROOT;
        assert_eq!(root.to_string(), "");
        let jobs = root.field("jobs");
        let third = jobs.item(&3);
        assert_eq!(third.field("read").to_string(), "jobs[3].read");
        assert_eq!(root.item(&"core-1").to_string(), "[core-1]");
    }
}
