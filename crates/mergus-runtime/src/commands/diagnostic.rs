//! Diagnostics: every error found, with its code, message, location, hint and next steps
//! (MG-REQ-1324, MG-REQ-1334).

use mergus_contracts::{Diagnostic, Location};
use mergus_cycle::StorageProblem;
use mergus_security::StoreError;
use mergus_source::{IndexWarning, Severity, SourceProblem};

use crate::commands::catalog::{self, Entry};
use crate::commands::error::CommandError;

/// What to do when the keychain of this platform cannot be written (MG-REQ-1007.4).
const KEYCHAIN_HINT: &str = if cfg!(target_os = "macos") {
    "Unlock the macOS Keychain, then run the command again."
} else if cfg!(windows) {
    "Make sure the Windows Credential Manager service is running, then run the command again."
} else {
    "Start a Secret Service, such as GNOME Keyring or KWallet, then run the command again."
};

/// A diagnostic with what the catalog says about its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved<'a> {
    /// The diagnostic.
    pub diagnostic: &'a Diagnostic,
    /// What to do about it: its own hint, or that of the catalog.
    pub hint: String,
    /// Why the error matters: the cause of the catalog (MG-REQ-1346.3).
    pub why: String,
    /// The exit code of a command that ends with it.
    pub exit_code: u8,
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
    /// use mergus_runtime::{Diagnostic, Resolved};
    ///
    /// let diagnostic = Diagnostic::of_code("MG-0304", "unknown key `nmae`".to_owned());
    /// let resolved = Resolved::of(&diagnostic).unwrap();
    /// assert_eq!(resolved.exit_code, 1);
    /// assert!(!resolved.why.is_empty());
    /// ```
    pub fn of(diagnostic: &'a Diagnostic) -> Result<Self, CommandError> {
        let Entry {
            hint,
            exit_code,
            cause,
            ..
        } = catalog::entry(diagnostic.code).ok_or_else(|| {
            let code = diagnostic.code;
            CommandError::Internal(format!("{code} has no entry in the error catalog"))
        })?;
        Ok(Self {
            diagnostic,
            hint: diagnostic.hint.clone().unwrap_or(hint),
            why: cause,
            exit_code,
        })
    }
}

impl From<&CommandError> for Diagnostic {
    fn from(error: &CommandError) -> Self {
        Self {
            hint: error.hint().to_string(),
            next: error.next(),
            ..Self::of_code(error.code(), error.to_string())
        }
    }
}

/// The diagnostic of a problem of a source file, located at its file and line; a warning when
/// the problem is one.
pub(super) fn source_diagnostic(problem: &SourceProblem) -> Diagnostic {
    Diagnostic {
        warning: problem.severity() == Severity::Warning,
        location: Some(Location::at(problem.path(), Some(problem.line()))),
        ..Diagnostic::of_code(problem.code(), problem.to_string())
    }
}

/// The diagnostic of a problem of the storage of the zones, located at its file and line
/// (MG-REQ-0501).
pub(super) fn storage_diagnostic(problem: &StorageProblem) -> Diagnostic {
    Diagnostic {
        location: Some(Location::at(problem.path(), Some(problem.line()))),
        ..Diagnostic::of_code(problem.code(), problem.to_string())
    }
}

/// The diagnostic of a secret value `secret set` did not store. A keychain that cannot be
/// written gets the hint of the keychain service of the platform (MG-REQ-1007.4).
pub(super) fn store_diagnostic(error: &StoreError) -> Diagnostic {
    Diagnostic {
        hint: match error {
            StoreError::Unwritable { .. } => Some(KEYCHAIN_HINT.to_owned()),
            StoreError::Empty { .. } => None,
        },
        ..Diagnostic::of_code(error.code(), error.to_string())
    }
}

/// The warning of a key or incremental column without an index, located at the source file
/// `path`, with the index to create as its hint (MG-REQ-0431).
pub(super) fn index_diagnostic(warning: &IndexWarning, path: &str) -> Diagnostic {
    let index = warning.suggestion();
    Diagnostic {
        location: Some(Location::at(path, None)),
        hint: Some(format!("Add the index `{index}` to the source.")),
        ..Diagnostic::warning_of_code(warning.code(), warning.to_string())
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
