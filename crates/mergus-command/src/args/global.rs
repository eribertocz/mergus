//! What the arguments ask for before a command is found among them.

use super::{GLOBAL, Verbosity, invocation};
use crate::table::{IDEMPOTENCY_KEY, JSON};

/// The flag that prints the version (MG-REQ-1354.1).
pub(super) const VERSION: &str = "--version";

/// Returns whether `args` ask for the version: `--version` without a command
/// (MG-REQ-1354.1).
pub fn wants_version(args: &[String]) -> bool {
    args.iter().any(|argument| argument == VERSION)
        && args
            .iter()
            .all(|argument| argument == VERSION || GLOBAL.contains(&argument.as_str()))
}

/// How the words of a command line ask an edge to show what the command says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation {
    /// Whether a program reads it: `--json` is among the words, valid or not (MG-REQ-0261).
    pub json: bool,
    /// How much a person reads (MG-REQ-1347.3).
    pub verbosity: Verbosity,
    /// Whether what the edge shows is recorded under an idempotency key (MG-REQ-1313).
    pub recorded: bool,
}

impl Presentation {
    /// What `words` ask for, those [`invocation`](crate::args::invocation) takes. Words that are
    /// no command ask for the defaults.
    ///
    /// # Examples
    ///
    /// ```
    /// use mergus_command::{Presentation, Verbosity};
    ///
    /// let presentation = Presentation::of(&["ls", "--json", "--quiet"].map(str::to_owned));
    /// assert!(presentation.json && !presentation.recorded);
    /// assert_eq!(presentation.verbosity, Verbosity::Quiet);
    /// ```
    #[must_use]
    pub fn of(words: &[String]) -> Self {
        let parsed = invocation(words).ok();
        Self {
            json: words.iter().any(|word| word == JSON),
            verbosity: parsed.as_ref().map(|it| it.verbosity).unwrap_or_default(),
            recorded: parsed.is_some_and(|it| it.value(IDEMPOTENCY_KEY).is_some()),
        }
    }
}
