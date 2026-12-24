//! The syntax of a test: an item of the tables of tests (MG-REQ-0806), or an entry of the
//! deprecated list, `[block|warn] <test>(<arguments>)` (MG-REQ-0801), with no
//! non-deterministic function (MG-REQ-0804) and no read outside the row (MG-REQ-0807).

mod arguments;
mod builders;
mod glob;
mod item;
mod lexer;
mod table;
mod tables;

use std::collections::BTreeSet;

use mergus_ports::{PortError, SqlParser, SqlText};
use mergus_project::closest_name;

use crate::expr::{self, Refusal};
use crate::{Action, Check, CheckError, TESTS, Test};
pub use glob::matches_column;
pub(crate) use item::texts;
use lexer::Token;
pub(crate) use table::{named as named_by_table, parse as parse_table, text as table_text};
pub use tables::{Rewritten, TestTables, rewrite_checks};

/// The general form of an entry.
const FORM: &str = "[block|warn] <test>(<arguments>)";

/// What an entry is checked against.
#[derive(Clone, Copy)]
pub struct CheckContext<'a> {
    /// The parser of the SQL of `expr` (MG-REQ-0193).
    pub parser: &'a dyn SqlParser,
    /// The names of the models the project defines, for `relationship`.
    pub models: &'a BTreeSet<String>,
}

/// Parses one `checks` entry.
///
/// The outer result fails only when the parser cannot be reached; the inner one says whether
/// the entry is valid.
///
/// # Errors
///
/// Fails with the [`PortError`] of [`SqlParser::parse_select_list`]. The inner error is
/// [`CheckError::UnknownTest`] for a name that is not a test, [`CheckError::Malformed`] for an
/// entry that does not parse or whose arguments do not fit its test, and
/// [`CheckError::NonDeterministic`] for an `expr` that calls a clock or random function such
/// as `current_date` or `now()`, and [`CheckError::OutsideRow`] for an `expr` that reads
/// outside the row it tests (MG-REQ-0807).
pub fn parse_check(
    entry: &str,
    context: &CheckContext<'_>,
) -> Result<Result<Check, CheckError>, PortError> {
    let (action, test, arguments) = match tokens(entry) {
        Ok(parts) => parts,
        Err(error) => return Ok(Err(error)),
    };
    let test_name = test;
    let malformed = |reason: String| CheckError::Malformed {
        entry: entry.to_owned(),
        reason,
        expected: builders::usage(test_name),
        closest: Some(test_name),
    };
    let test = match builders::build(test, &arguments, context.models) {
        Ok(test) => test,
        Err(reason) => return Ok(Err(malformed(reason))),
    };
    let test = match test {
        Test::Expr { sql, .. } => match expression(entry, &sql, context, &malformed)? {
            Ok(test) => test,
            Err(error) => return Ok(Err(error)),
        },
        other => other,
    };
    Ok(Ok(Check { action, test }))
}

/// The `expr` of the SQL `sql`, checked on its tree (MG-REQ-0804, MG-REQ-0807), for the test
/// written as `entry`, whose malformed error `malformed` gives.
fn expression(
    entry: &str,
    sql: &str,
    context: &CheckContext<'_>,
    malformed: &dyn Fn(String) -> CheckError,
) -> Result<Result<Test, CheckError>, PortError> {
    let tree = context.parser.parse_select_list(sql)?;
    let entry = entry.to_owned();
    Ok(match expr::check(sql, &tree) {
        Ok(parameters) => {
            let negated = context
                .parser
                .parse_select_list(expr::negated(&SqlText::external(sql)).as_str())?;
            if expr::splices(&negated) {
                Ok(Test::Expr {
                    sql: sql.to_owned(),
                    parameters,
                })
            } else {
                Err(malformed(
                    "the condition is not one SQL expression".to_owned(),
                ))
            }
        }
        Err(Refusal::Malformed(reason)) => Err(malformed(reason)),
        Err(Refusal::OutsideRow(construct)) => Err(CheckError::OutsideRow { entry, construct }),
        Err(Refusal::Clock(function)) => Err(CheckError::NonDeterministic { entry, function }),
    })
}

/// The model of `models` that the entry `entry` names: that of its `relationship`.
pub(crate) fn named(entry: &str, models: &BTreeSet<String>) -> Option<String> {
    let (_, test, arguments) = tokens(entry).ok()?;
    match builders::build(test, &arguments, models) {
        Ok(Test::Relationship { model, .. }) => Some(model),
        _ => None,
    }
}

/// Splits an entry into its action, its test and its arguments.
fn tokens(entry: &str) -> Result<(Action, &'static str, Vec<arguments::Argument>), CheckError> {
    let malformed = |reason: &str, closest: Option<&'static str>| CheckError::Malformed {
        entry: entry.to_owned(),
        reason: reason.to_owned(),
        expected: closest.map_or(FORM, builders::usage),
        closest,
    };
    let Some(tokens) = lexer::tokens(entry) else {
        let reason = "a character outside every token, or an unterminated string";
        return Err(malformed(reason, leading_test(entry)));
    };
    let (action, rest) = match tokens.as_slice() {
        [Token::Word(prefix), Token::Word(_), ..] => {
            let action = match prefix.as_str() {
                "block" => Action::Block,
                "warn" => Action::Warn,
                _ => {
                    let reason = format!("`{prefix}` is not a prefix: write `block` or `warn`");
                    return Err(malformed(&reason, None));
                }
            };
            (action, &tokens[1..])
        }
        _ => (Action::Block, tokens.as_slice()),
    };
    let Some((Token::Word(name), rest)) = rest.split_first() else {
        return Err(malformed("no test name", None));
    };
    let Some(test) = TESTS.iter().copied().find(|test| test == name) else {
        return Err(unknown(entry, name, rest));
    };
    let arguments = arguments::parse(rest)
        .ok_or_else(|| malformed("the arguments are not `(<argument>, ...)`", Some(test)))?;
    Ok((action, test, arguments))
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
            reason: format!("`{name}` is not followed by `(`"),
            expected: closest.map_or(FORM, builders::usage),
            closest,
        }
    }
}

/// The closest test to the first name of an entry that does not split into tokens.
fn leading_test(entry: &str) -> Option<&'static str> {
    let words: Vec<&str> = entry
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let name = match words.as_slice() {
        ["block" | "warn", name, ..] | [name, ..] => *name,
        [] => return None,
    };
    closest_name(name, TESTS)
}
