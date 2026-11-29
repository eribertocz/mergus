//! The syntax of a `checks` entry: `[block|warn] <test>(<arguments>)` (MG-REQ-0801), with no
//! non-deterministic function (MG-REQ-0804).

mod arguments;
mod builders;
mod lexer;

use mergus_project::closest_name;

use crate::clock::{first_clock, is_clock};
use crate::{Action, Check, CheckError, TESTS};
use lexer::Token;

/// The general form of an entry.
const FORM: &str = "[block|warn] <test>(<arguments>)";

/// Parses one `checks` entry.
///
/// # Errors
///
/// Fails with [`CheckError::UnknownTest`] for a name that is not a test,
/// [`CheckError::Malformed`] for an entry that does not parse or whose arguments do not fit
/// its test, and [`CheckError::NonDeterministic`] for an entry that uses a clock or random
/// function such as `current_date` or `now()`.
pub fn parse_check(entry: &str) -> Result<Check, CheckError> {
    let malformed = |closest: Option<&'static str>| CheckError::Malformed {
        entry: entry.to_owned(),
        expected: closest.map_or(FORM, builders::usage),
        closest,
    };
    let tokens = lexer::tokens(entry).ok_or_else(|| malformed(leading_test(entry)))?;
    let (action, rest) = action(&tokens);
    let Some((Token::Word(name), rest)) = rest.split_first() else {
        return Err(malformed(None));
    };
    let Some(test) = TESTS.iter().copied().find(|test| test == name) else {
        return Err(unknown(entry, name, rest));
    };
    if let Some(function) = clock_word(rest) {
        return Err(CheckError::NonDeterministic {
            entry: entry.to_owned(),
            function,
        });
    }
    let arguments = arguments::parse(rest).ok_or_else(|| malformed(Some(test)))?;
    let test = builders::build(test, &arguments).ok_or_else(|| malformed(Some(test)))?;
    if let crate::Test::Expr { sql } = &test
        && let Some(function) = first_clock(sql)
    {
        return Err(CheckError::NonDeterministic {
            entry: entry.to_owned(),
            function,
        });
    }
    Ok(Check { action, test })
}

/// Reads an optional `block` or `warn` prefix: a prefix word followed by another word.
fn action(tokens: &[Token]) -> (Action, &[Token]) {
    match tokens {
        [Token::Word(prefix), Token::Word(_), ..] if prefix == "block" => {
            (Action::Block, &tokens[1..])
        }
        [Token::Word(prefix), Token::Word(_), ..] if prefix == "warn" => {
            (Action::Warn, &tokens[1..])
        }
        _ => (Action::Block, tokens),
    }
}

/// The error of a name that is not a test: unknown when a `(` follows it, malformed
/// otherwise.
fn unknown(entry: &str, name: &str, rest: &[Token]) -> CheckError {
    let closest = closest_name(name, TESTS);
    if rest.first() == Some(&Token::Punct('(')) {
        CheckError::UnknownTest {
            entry: entry.to_owned(),
            test: name.to_owned(),
            closest,
        }
    } else {
        CheckError::Malformed {
            entry: entry.to_owned(),
            expected: closest.map_or(FORM, builders::usage),
            closest,
        }
    }
}

/// The closest test to the first name of an entry that does not split into tokens.
fn leading_test(entry: &str) -> Option<&'static str> {
    let name: String = entry
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let name = match name.as_str() {
        "block" | "warn" => entry
            .trim_start()
            .get(name.len()..)
            .map(|rest| rest.trim_start().chars())
            .map(|chars| chars.take_while(|c| c.is_ascii_alphanumeric() || *c == '_'))
            .map(Iterator::collect::<String>)
            .unwrap_or_default(),
        _ => name,
    };
    closest_name(&name, TESTS)
}

/// The first word among the arguments that is a non-deterministic function.
fn clock_word(tokens: &[Token]) -> Option<String> {
    tokens
        .iter()
        .enumerate()
        .find_map(|(index, token)| match token {
            Token::Word(word)
                if is_clock(word, tokens.get(index + 1) == Some(&Token::Punct('('))) =>
            {
                Some(word.clone())
            }
            _ => None,
        })
}
