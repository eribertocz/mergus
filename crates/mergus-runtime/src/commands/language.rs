//! The language a person reads a command in (MG-REQ-1319).

use mergus_command::table::{LANG, LANGUAGES};
use mergus_command::{Presentation, UsageError};
use mergus_contracts::{Diagnostic, Language};
use mergus_ports::Environment;
use mergus_project::closest_name;

use crate::commands::error::CommandError;

/// The variable that names the language when `--lang` does not.
const VARIABLE: &str = "MERGUS_LANG";

/// The variables of the system, the first that is set and not empty first.
const SYSTEM: [&str; 3] = ["LC_ALL", "LC_MESSAGES", "LANG"];

/// The language of the text of the command of `words` for a person: the one of `--lang`, else
/// of `MERGUS_LANG`, else of the system of `environment` (MG-REQ-1319.1).
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Language, language, on_this_machine};
///
/// let words = ["run", "--lang", "es"].map(str::to_owned);
/// let read = on_this_machine(|ports| language(&words, ports.environment));
/// assert_eq!(read, Language::Spanish);
/// ```
#[must_use]
pub fn language(words: &[String], environment: &dyn Environment) -> Language {
    let asked = Presentation::of(words).language;
    let variable = || Language::of_code(&environment.var(VARIABLE)?);
    asked.or_else(variable).unwrap_or_else(|| {
        let variables = SYSTEM.iter().filter_map(|name| environment.var(name));
        let mut set = variables.filter(|value| !value.is_empty());
        let system = set.next().or_else(|| environment.display_language());
        system.map_or(Language::English, |value| Language::of_system(&value))
    })
}

/// The diagnostic of a `MERGUS_LANG` that names no language, unless `words` have `--lang`: an
/// invalid command line, or a warning for a program, whose output no variable breaks
/// (MG-REQ-1319.1).
pub(super) fn invalid(words: &[String], environment: &dyn Environment) -> Option<Diagnostic> {
    let given = environment
        .var(VARIABLE)
        .filter(|given| !given.is_empty())?;
    let asked = Presentation::of(words);
    let is_asked = words
        .iter()
        .any(|word| word.split('=').next() == Some(LANG));
    if is_asked || Language::of_code(&given).is_some() {
        return None;
    }
    let error = CommandError::from(UsageError::InvalidValue {
        argument: VARIABLE,
        closest: closest_name(&given, LANGUAGES).unwrap_or(LANGUAGES[0]),
        given,
    });
    Some(Diagnostic {
        warning: asked.json,
        ..Diagnostic::from(&error)
    })
}
