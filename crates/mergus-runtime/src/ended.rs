//! How a command ended.

use std::fmt;

use super::{Diagnostic, Outcome};

/// How a command ended.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Done {
    /// The `run_id` of its events; `None` when it did not run, because its idempotency key has
    /// a result already (MG-REQ-1313).
    pub run_id: Option<String>,
    /// Its exit code: 0, unless it is [`Stopped`].
    pub exit_code: u8,
    /// What it made; a run says it with its events instead.
    pub outcome: Option<Outcome>,
    /// The errors and warnings it found, in the order it reports them.
    pub diagnostics: Vec<Diagnostic>,
}

/// How a command that did not succeed ended: its exit code is not 0. A cancelled one has exit
/// code 7 and may have no error (MG-REQ-0710.2). It may have made something all the same, such
/// as the files `fmt --check` would write.
#[derive(Clone, Debug)]
pub struct Stopped(pub Box<Done>);

impl Stopped {
    /// The error it stopped with: the first one reported.
    ///
    /// # Examples
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
    /// # fn main() { on_a_project(|ports, call, listener| {
    /// let arguments = [Argument::Positional("no_such_model"), Argument::Flag("--upstream")];
    /// let request = LineageRequest::new(arguments).unwrap();
    /// let stopped = lineage(ports, call, &request, listener).unwrap_err();
    /// assert!(stopped.error().is_some_and(|error| error.code.starts_with("MG-")));
    /// # }) }
    /// ```
    #[must_use]
    pub fn error(&self) -> Option<&Diagnostic> {
        self.0.diagnostics.iter().find(|found| !found.warning)
    }
}

impl fmt::Display for Stopped {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.error() {
            Some(error) => write!(formatter, "{}: {}", error.code, error.message),
            None => write!(
                formatter,
                "the command ended with exit code {}",
                self.0.exit_code
            ),
        }
    }
}

impl std::error::Error for Stopped {}

impl Done {
    /// This end, an error unless its exit code is 0.
    pub(super) fn or_stopped(self) -> Result<Self, Stopped> {
        if self.exit_code == crate::commands::exit::SUCCESS {
            Ok(self)
        } else {
            Err(Stopped(Box::new(self)))
        }
    }
}
