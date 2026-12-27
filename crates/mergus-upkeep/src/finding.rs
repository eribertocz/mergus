//! What the upkeep finds in a project.

use mergus_contracts::names::BINARY;
use mergus_contracts::{Diagnostic, Location, Text, Told, text};

use crate::UpkeepError;

/// The warning `code` of a deprecated form at `line` of `file`, with what to do.
pub(crate) fn deprecated_form(
    code: &'static str,
    (file, line): (&str, usize),
    message: Text,
    hint: Text,
) -> Diagnostic {
    Diagnostic {
        location: Some(Location::at(file, Some(line))),
        hint: Some(hint),
        ..Diagnostic::warning_of_code(code, message)
    }
}

impl From<&UpkeepError> for Diagnostic {
    fn from(error: &UpkeepError) -> Self {
        Self::of_code(error.code(), error.text())
    }
}

/// The hint that writes `form`, by hand or with the command that does it.
pub(crate) fn write_or_migrate(form: &str) -> Text {
    text!("upkeep-write-or-migrate", form, command = migrate_command())
}

/// The command that rewrites every deprecated form (MG-REQ-1554).
pub(crate) fn migrate_command() -> String {
    format!("{BINARY} migrate --project")
}
