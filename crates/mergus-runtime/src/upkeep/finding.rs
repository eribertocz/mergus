//! What the upkeep finds in a project.

use mergus_contracts::names::BINARY;

use super::UpkeepError;

/// One thing found in the files of a project, in its state or in a copy of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Its `MG-####` code.
    pub code: &'static str,
    /// Whether it is a warning, which stops nothing.
    pub warning: bool,
    /// What is found.
    pub message: String,
    /// The file and the line, from 1, it is at.
    pub location: Option<(String, usize)>,
    /// What to do, when it is more precise than the catalog of errors.
    pub hint: Option<String>,
}

impl Finding {
    /// The error `code`, which nothing locates.
    pub(super) fn error(code: &'static str, message: String) -> Self {
        Self {
            code,
            warning: false,
            message,
            location: None,
            hint: None,
        }
    }

    /// The warning `code` of a deprecated form at `line` of `file`, with what to do.
    pub(super) fn deprecated(
        code: &'static str,
        (file, line): (&str, usize),
        message: String,
        hint: String,
    ) -> Self {
        Self {
            code,
            warning: true,
            message,
            location: Some((file.to_owned(), line)),
            hint: Some(hint),
        }
    }
}

impl From<&UpkeepError> for Finding {
    fn from(error: &UpkeepError) -> Self {
        Self::error(error.code(), error.to_string())
    }
}

/// The hint that writes `form`, by hand or with the command that does it.
pub(super) fn write_or_migrate(form: &str) -> String {
    format!("Write `{form}`, or run `{}`.", migrate_command())
}

/// The command that rewrites every deprecated form (MG-REQ-1554).
pub(super) fn migrate_command() -> String {
    format!("{BINARY} migrate --project")
}
