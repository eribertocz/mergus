//! What the arguments ask for before a command is found among them.

use super::{GLOBAL, Verbosity, parse};
use crate::table::{IDEMPOTENCY_KEY, JSON, LANG};
use mergus_contracts::Language;

/// The flag that prints the version (MG-REQ-1354.1).
pub(super) const VERSION: &str = "--version";

/// Returns whether `args` ask for the version: `--version` without a command
/// (MG-REQ-1354.1).
pub fn wants_version(args: &[String]) -> bool {
    args.iter().any(|argument| argument == VERSION)
        && args
            .iter()
            .all(|argument| argument == VERSION || is_global(argument))
        && super::words(args).next().is_none()
}

/// Whether the word `argument` is an option every command accepts, or no option.
pub(super) fn is_global(argument: &str) -> bool {
    let name = argument.split_once('=').map_or(argument, |(name, _)| name);
    !argument.starts_with('-') || GLOBAL.contains(&name)
}

/// The language `args` ask for with `--lang`, `None` when they ask for none Mergus has
/// (MG-REQ-1319.1).
fn language(args: &[String]) -> Option<Language> {
    let after = args.iter().skip(1).map(Some).chain([None]);
    let mut values = args.iter().zip(after).filter_map(|(word, next)| {
        let rest = word.strip_prefix(LANG)?;
        match rest.strip_prefix('=') {
            Some(value) => Some(value),
            None if rest.is_empty() => next.map(String::as_str),
            None => None,
        }
    });
    values.find_map(Language::of_code)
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
    /// The language `--lang` asks for; `None` without it, or with one Mergus does not have
    /// (MG-REQ-1319.1).
    pub language: Option<Language>,
}

impl Presentation {
    /// What `words` ask for, those [`parse`](crate::args::parse) takes. Words that are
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
        let parsed = parse(words).ok();
        Self {
            json: words.iter().any(|word| word == JSON),
            verbosity: parsed.as_ref().map(|it| it.verbosity).unwrap_or_default(),
            recorded: parsed.is_some_and(|it| it.value(IDEMPOTENCY_KEY).is_some()),
            language: language(words),
        }
    }
}
