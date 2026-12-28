//! The validation errors of tests, in both forms (MG-REQ-0801, MG-REQ-0804, MG-REQ-0806,
//! MG-REQ-0807).

use mergus_contracts::{Text, Told, text};
use std::fmt;

use mergus_project::{Origin, ProjectError};

/// Why a test is refused. Its entry is the TOML of an item of the tables alone, or the entry
/// of the list.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CheckError {
    /// `MG-0801`: the test is not one of `quality/tests.md`.
    UnknownTest {
        /// The entry, as written.
        entry: String,
        /// The test name, as written.
        test: String,
        /// The closest test by MG-REQ-0359, when one is close enough.
        closest: Option<&'static str>,
    },
    /// `MG-0802`: the entry does not parse as `[block|warn] <test>(<arguments>)`.
    Malformed {
        /// The entry, as written.
        entry: String,
        /// What is wrong (MG-REQ-0801.6).
        reason: Text,
        /// The form expected: the usage of the closest test, or the general form.
        expected: &'static str,
        /// The closest test, when the entry names one.
        closest: Option<&'static str>,
    },
    /// `MG-0803`: the entry uses a non-deterministic function.
    NonDeterministic {
        /// The entry, as written.
        entry: String,
        /// The function, as written.
        function: String,
    },
    /// `MG-0806`: the SQL of the entry reads outside the row it tests.
    OutsideRow {
        /// The entry, as written.
        entry: String,
        /// The rejected construct, such as `a subquery` or ``the function `getenv` ``.
        construct: Text,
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

impl Told for CheckError {
    fn text(&self) -> Text {
        match self {
            Self::UnknownTest {
                entry,
                test,
                closest,
            } => text!("quality-unknown-test", test, entry).suggesting(*closest),
            Self::Malformed {
                entry,
                reason,
                expected,
                ..
            } => text!("quality-malformed", entry, reason, expected),
            Self::NonDeterministic { entry, function } => {
                text!("quality-non-deterministic", entry, function)
            }
            Self::OutsideRow { entry, construct } => text!("quality-outside-row", entry, construct),
        }
    }
}

/// The error with its code, in English.
impl fmt::Display for CheckError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code(), self.text())
    }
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
        let message = located.error.text();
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
