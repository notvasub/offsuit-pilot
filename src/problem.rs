//! Something the user can fix. Shown as plain text.

use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct Problem(pub String);

pub type Res<T> = Result<T, Problem>;

pub fn problem(text: impl Into<String>) -> Problem {
    Problem(text.into())
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Problem {}

impl From<std::io::Error> for Problem {
    fn from(e: std::io::Error) -> Self {
        Problem(format!("A file could not be read or written: {e}"))
    }
}
