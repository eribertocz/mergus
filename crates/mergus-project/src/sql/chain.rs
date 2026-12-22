//! The checks of the steps of a `.sql` model that its tree does not say: their names
//! (MG-REQ-0672).

use std::collections::BTreeSet;

use super::steps::{Located, Unread, automatic};
use super::{KnownTables, Position};
use crate::StepError;
use crate::names::suggest_valid_name;

/// The start of the names reserved for Mergus (MG-REQ-0672.1).
const RESERVED: &str = "_step";

/// The error of a text whose steps cannot be read, when the tree does not give a better one.
pub(super) fn unread(path: &str, text: &str, why: Unread) -> Option<StepError> {
    let path = path.to_owned();
    match why {
        Unread::Recursive(offset) => {
            let Position { line, column } = Position::of(text, offset);
            Some(StepError::Recursive { path, line, column })
        }
        Unread::Empty => Some(StepError::None { path }),
        Unread::Malformed => None,
    }
}

/// The problems of the names of `steps`, the steps of the model at `path` holding `text`
/// (MG-REQ-0672). The last step has no name of its own.
pub(super) fn names(
    path: &str,
    text: &str,
    steps: &[Located],
    known: &KnownTables,
) -> Vec<StepError> {
    let taken = |index: usize, name: &str| {
        let others = steps
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != index);
        others
            .map(|(_, located)| &located.step.name)
            .any(|other| other.eq_ignore_ascii_case(name))
    };
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for (index, located) in steps.iter().enumerate().take(steps.len().saturating_sub(1)) {
        let (position, name) = (index + 1, &located.step.name);
        let Position { line, column } = Position::of(text, located.at);
        let expected = automatic(position);
        let (path, name) = (path.to_owned(), name.clone());
        if !seen.insert(name.to_lowercase()) {
            problems.push(StepError::Repeated {
                path,
                line,
                column,
                name,
                expected,
            });
        } else if name != expected && is_automatic(&name) {
            problems.push(StepError::Position {
                path,
                line,
                column,
                position,
                name,
                expected,
            });
        } else if name != expected
            && let Some(reason) = refused(&name, known)
        {
            let suggested = suggest_valid_name(&name);
            let free = refused(&suggested, known).is_none() && !taken(index, &suggested);
            problems.push(StepError::Name {
                path,
                line,
                column,
                name,
                reason,
                expected: if free { suggested } else { expected },
            });
        }
    }
    problems
}

/// Whether `name` is `_step<M>` for a number M.
pub(super) fn is_automatic(name: &str) -> bool {
    name.strip_prefix(RESERVED).is_some_and(|number| {
        !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Why the user may not give a step the name `name` (MG-REQ-0672.1).
fn refused(name: &str, known: &KnownTables) -> Option<&'static str> {
    let mut bytes = name.bytes();
    let matches = bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if name.to_lowercase().starts_with(RESERVED) {
        Some("starts with `_step`, which is reserved for Mergus")
    } else if !matches {
        Some("does not match `^[a-z][a-z0-9_]*$`")
    } else if known.names_a_table(name) {
        Some("is the name of a model, a raw table or a seed of the project")
    } else {
        None
    }
}
