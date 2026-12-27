//! Diagnostics: every error found, with its code, message, location, hint and next steps
//! (MG-REQ-1324, MG-REQ-1334).

use std::fmt;

use mergus_contracts::{Diagnostic, Language, Location, Text, Told, text};
use mergus_cycle::StorageProblem;
use mergus_security::StoreError;
use mergus_source::{IndexWarning, Severity, SourceProblem};

use crate::commands::catalog::{self, Entry, entry_in};
use crate::commands::error::CommandError;

/// What to do when the keychain of this platform cannot be written (MG-REQ-1007.4).
fn keychain_hint() -> Text {
    if cfg!(target_os = "macos") {
        text!("runtime-hint-keychain")
    } else if cfg!(windows) {
        text!("runtime-hint-credential-manager")
    } else {
        text!("runtime-hint-secret-service")
    }
}

/// A diagnostic with what the catalog says about its code.
#[derive(Clone, PartialEq, Eq)]
pub struct Resolved<'a> {
    /// The diagnostic.
    pub diagnostic: &'a Diagnostic,
    /// The exit code of a command that ends with it.
    pub exit_code: u8,
}

/// Shows the hint and the cause it gives in English too.
impl fmt::Debug for Resolved<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Resolved")
            .field("diagnostic", self.diagnostic)
            .field("hint", &self.hint(Language::English))
            .field("why", &self.why(Language::English))
            .field("exit_code", &self.exit_code)
            .finish()
    }
}

impl<'a> Resolved<'a> {
    /// `diagnostic` with the hint and the exit code of the catalog.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError::Internal`] when the code has no catalog entry.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_runtime::{Diagnostic, Language, Resolved, Text};
    ///
    /// let diagnostic = Diagnostic::of_code("MG-0304", Text::verbatim("unknown key `nmae`"));
    /// let resolved = Resolved::of(&diagnostic).unwrap();
    /// assert_eq!(resolved.exit_code, 1);
    /// assert!(!resolved.why(Language::English).is_empty());
    /// ```
    pub fn of(diagnostic: &'a Diagnostic) -> Result<Self, CommandError> {
        let Entry { exit_code, .. } = catalog::entry(diagnostic.code).ok_or_else(|| {
            let code = diagnostic.code;
            CommandError::Internal(text!("runtime-no-entry", code))
        })?;
        Ok(Self {
            diagnostic,
            exit_code,
        })
    }

    /// What to do about it: its own hint, or that of the catalog, in `language`.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_runtime::{Diagnostic, Language, Resolved, Text};
    ///
    /// let diagnostic = Diagnostic::of_code("MG-1307", Text::verbatim("`a` already exists"));
    /// let resolved = Resolved::of(&diagnostic).unwrap();
    /// assert!(resolved.hint(Language::English).starts_with("Choose another name"));
    /// ```
    #[must_use]
    pub fn hint(&self, language: Language) -> String {
        match &self.diagnostic.hint {
            Some(hint) => hint.render(language),
            None => entry_in(self.diagnostic.code, language).hint,
        }
    }

    /// Why the error matters: the cause of the catalog, in `language` (MG-REQ-1346.3).
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_runtime::{Diagnostic, Language, Resolved, Text};
    ///
    /// let diagnostic = Diagnostic::of_code("MG-1307", Text::verbatim("`a` already exists"));
    /// let resolved = Resolved::of(&diagnostic).unwrap();
    /// assert!(resolved.why(Language::Spanish).starts_with("Un archivo que crea"));
    /// ```
    #[must_use]
    pub fn why(&self, language: Language) -> String {
        entry_in(self.diagnostic.code, language).cause
    }
}

impl From<&CommandError> for Diagnostic {
    fn from(error: &CommandError) -> Self {
        Self {
            hint: error.hint(),
            next: error.next(),
            ..Self::of_code(error.code(), error.text())
        }
    }
}

/// The diagnostic of a problem of a source file, located at its file and line; a warning when
/// the problem is one.
pub(super) fn source_diagnostic(problem: &SourceProblem) -> Diagnostic {
    Diagnostic {
        warning: problem.severity() == Severity::Warning,
        location: Some(Location::at(problem.path(), Some(problem.line()))),
        ..Diagnostic::of_code(problem.code(), problem.text())
    }
}

/// The diagnostic of a problem of the storage of the zones, located at its file and line
/// (MG-REQ-0501).
pub(super) fn storage_diagnostic(problem: &StorageProblem) -> Diagnostic {
    Diagnostic {
        location: Some(Location::at(problem.path(), Some(problem.line()))),
        ..Diagnostic::of_code(problem.code(), problem.text())
    }
}

/// The diagnostic of a secret value `secret set` did not store. A keychain that cannot be
/// written gets the hint of the keychain service of the platform (MG-REQ-1007.4).
pub(super) fn store_diagnostic(error: &StoreError) -> Diagnostic {
    Diagnostic {
        hint: match error {
            StoreError::Unwritable { .. } => Some(keychain_hint()),
            StoreError::Empty { .. } => None,
        },
        ..Diagnostic::of_code(error.code(), error.text())
    }
}

/// The warning of a key or incremental column without an index, located at the source file
/// `path`, with the index to create as its hint (MG-REQ-0431).
pub(super) fn index_diagnostic(warning: &IndexWarning, path: &str) -> Diagnostic {
    let index = warning.suggestion();
    Diagnostic {
        location: Some(Location::at(path, None)),
        hint: Some(text!("runtime-hint-index", index)),
        ..Diagnostic::warning_of_code(warning.code(), warning.text())
    }
}

/// Orders `diagnostics` by file, the files in the order they first appear, keeping the order
/// within a file; diagnostics without a location come last (MG-REQ-1323).
pub(crate) fn group(diagnostics: Vec<Diagnostic>) -> Vec<Diagnostic> {
    let mut files: Vec<Option<String>> = Vec::new();
    for diagnostic in &diagnostics {
        let file = diagnostic.location.as_ref().map(|at| at.file.clone());
        if file.is_some() && !files.contains(&file) {
            files.push(file);
        }
    }
    files.push(None);
    let mut grouped = Vec::with_capacity(diagnostics.len());
    for file in &files {
        grouped.extend(
            diagnostics
                .iter()
                .filter(|d| d.location.as_ref().map(|at| &at.file) == file.as_ref())
                .cloned(),
        );
    }
    grouped
}
