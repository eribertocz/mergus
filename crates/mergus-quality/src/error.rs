//! The validation errors of tests, in both forms (MG-REQ-0801, MG-REQ-0804, MG-REQ-0806,
//! MG-REQ-0807).

use std::fmt;

use mergus_project::{Origin, ProjectError};

/// Why a test is refused. Its entry is the TOML of an item of the tables alone, or the entry
/// of the list.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckError {
    /// `MG-0801`: the test is not one of `quality/tests.md`.
    #[error("MG-0801: unknown test `{test}` in check `{entry}`{}", closest_suffix(*.closest))]
    UnknownTest {
        /// The entry, as written.
        entry: String,
        /// The test name, as written.
        test: String,
        /// The closest test by MG-REQ-0359, when one is close enough.
        closest: Option<&'static str>,
    },
    /// `MG-0802`: the entry does not parse as `[block|warn] <test>(<arguments>)`.
    #[error("MG-0802: malformed check `{entry}`: {reason}; expected `{expected}`")]
    Malformed {
        /// The entry, as written.
        entry: String,
        /// What is wrong (MG-REQ-0801.6).
        reason: String,
        /// The form expected: the usage of the closest test, or the general form.
        expected: &'static str,
        /// The closest test, when the entry names one.
        closest: Option<&'static str>,
    },
    /// `MG-0803`: the entry uses a non-deterministic function.
    #[error(
        "MG-0803: check `{entry}` uses `{function}`, which is not deterministic: use a run \
         parameter such as `$run_date`"
    )]
    NonDeterministic {
        /// The entry, as written.
        entry: String,
        /// The function, as written.
        function: String,
    },
    /// `MG-0806`: the SQL of the entry reads outside the row it tests.
    #[error(
        "MG-0806: check `{entry}` reads outside its row through {construct}: an expression \
         reads only the columns of the row it tests"
    )]
    OutsideRow {
        /// The entry, as written.
        entry: String,
        /// The rejected construct, such as `a subquery` or ``the function `getenv` ``.
        construct: String,
    },
}

impl CheckError {
    /// Returns the `MG-####` code of the error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownTest { .. } => "MG-0801",
            Self::Malformed { .. } => "MG-0802",
            Self::NonDeterministic { .. } => "MG-0803",
            Self::OutsideRow { .. } => "MG-0806",
        }
    }

    /// Returns the closest test, when the error has one.
    #[must_use]
    pub fn closest(&self) -> Option<&'static str> {
        match self {
            Self::UnknownTest { closest, .. } | Self::Malformed { closest, .. } => *closest,
            Self::NonDeterministic { .. } | Self::OutsideRow { .. } => None,
        }
    }
}

fn closest_suffix(closest: Option<&str>) -> String {
    closest.map_or_else(String::new, |test| format!("; did you mean `{test}`?"))
}

/// A [`CheckError`] with the place of its entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocatedError {
    /// Where the entry is written.
    pub origin: Origin,
    /// The error.
    pub error: CheckError,
}

impl fmt::Display for LocatedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.origin {
            Origin::File { path, line } => write!(formatter, "{path}:{line}: {}", self.error),
            Origin::Convention | Origin::Default => write!(formatter, "{}", self.error),
        }
    }
}

impl std::error::Error for LocatedError {}

impl From<LocatedError> for ProjectError {
    /// The problem of the project the error is (MG-REQ-0806.7), whose message does not repeat
    /// its code.
    fn from(located: LocatedError) -> Self {
        let code = located.error.code();
        let message = located.error.to_string();
        let message = message
            .strip_prefix(code)
            .and_then(|rest| rest.strip_prefix(": "))
            .unwrap_or(&message)
            .to_owned();
        let (path, line) = match located.origin {
            Origin::File { path, line } => (path, line),
            Origin::Convention | Origin::Default => (String::new(), 1),
        };
        Self::InvalidTest {
            path,
            line,
            code,
            message,
        }
    }
}
