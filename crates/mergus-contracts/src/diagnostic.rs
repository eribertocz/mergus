//! What a command tells about an error or a warning it found.

use crate::Text;

/// Where the cause of a diagnostic is: a file relative to the project root, with `/`, then a
/// line and a column from 1 when they are known (MG-REQ-0296.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    /// The file.
    pub file: String,
    /// Its line.
    pub line: Option<usize>,
    /// The column of the line.
    pub column: Option<usize>,
}

/// One error or warning found in a project, in its state or in what it reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    /// Its `MG-####` code.
    pub code: &'static str,
    /// The rule of Pauta that it breaks, such as `T203` (MG-REQ-0600.4).
    pub rule: Option<String>,
    /// Whether it is a warning, which does not fail the command (MG-REQ-0416).
    pub warning: bool,
    /// What was found.
    pub message: Text,
    /// Where its cause is.
    pub location: Option<Location>,
    /// What to do, when it is more precise than the catalog of errors.
    pub hint: Option<Text>,
    /// The commands that fix it.
    pub next: Vec<Vec<String>>,
    /// The text of the line of the location, when the file could be read (MG-REQ-1346.1).
    pub source: Option<String>,
}

impl Location {
    /// The line `line` of `file`, or the whole file.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::Location;
    ///
    /// let place = Location::at("code/models/gold/orders.sql", Some(3));
    /// assert_eq!((place.line, place.column), (Some(3), None));
    /// ```
    #[must_use]
    pub fn at(file: &str, line: Option<usize>) -> Self {
        Self {
            file: file.to_owned(),
            line,
            column: None,
        }
    }
}

impl Diagnostic {
    /// The error `code`, located nowhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Diagnostic, text};
    ///
    /// let unknown = text!("command-unknown-command", given = "rnu", closest = "run");
    /// let missing = Diagnostic::of_code("MG-1302", unknown);
    /// assert!(!missing.warning);
    /// ```
    #[must_use]
    pub fn of_code(code: &'static str, message: Text) -> Self {
        Self {
            code,
            rule: None,
            warning: false,
            message,
            location: None,
            hint: None,
            next: Vec::new(),
            source: None,
        }
    }

    /// The warning `code`, located nowhere: it does not fail the command.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_contracts::{Diagnostic, Text};
    ///
    /// let found = Text::verbatim("the column `email` is held");
    /// let held = Diagnostic::warning_of_code("MG-1008", found);
    /// assert!(held.warning);
    /// ```
    #[must_use]
    pub fn warning_of_code(code: &'static str, message: Text) -> Self {
        Self {
            warning: true,
            ..Self::of_code(code, message)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Diagnostic;
    use crate::Text;

    #[test]
    fn mg_req_1324_a_warning_is_no_error() {
        let message = || Text::verbatim("the column `email` is held");
        let warning = Diagnostic::warning_of_code("MG-1008", message());
        assert!(warning.warning);
        let error = Diagnostic::of_code("MG-1008", message());
        assert_eq!(
            warning,
            Diagnostic {
                warning: true,
                ..error
            }
        );
    }
}
