//! The one form of a `.sql` model (MG-REQ-0677): its steps as its file writes them.

use super::lex::{Token, tokens};
use super::name::identifier;
use super::step::every_row;
use super::steps::{automatic, comment_lines, lines, normal, title_lines};
use super::{StepHeader, WrittenStep};

/// The canonical text of the `.sql` model with `steps` (MG-REQ-0677).
pub(super) fn write_sql_steps(steps: &[WrittenStep]) -> String {
    let mut text = String::new();
    let last = steps.len().saturating_sub(1);
    for (index, step) in steps.iter().enumerate() {
        for line in step.title.iter().flat_map(|title| title_lines(title)) {
            text.push_str(if line.is_empty() { "--" } else { "-- " });
            text.push_str(line);
            text.push('\n');
        }
        if index == last {
            text.push_str(&step.text);
            text.push('\n');
            continue;
        }
        if index == 0 {
            text.push_str("WITH ");
        }
        text.push_str(&header(step));
        for line in lines(&step.text) {
            if !line.kept && !line.text.is_empty() {
                text.push_str("    ");
            }
            text.push_str(line.text);
            text.push('\n');
        }
        text.push_str(if index + 1 == last { ")\n" } else { "),\n" });
    }
    text
}

/// The line that opens `step`: `<name>[(<columns>)] AS [[NOT] MATERIALIZED] (`.
fn header(step: &WrittenStep) -> String {
    let columns = match step.header.columns.as_slice() {
        [] => String::new(),
        columns => format!("({})", columns.join(", ")),
    };
    let materialized = match step.header.materialized {
        None => "",
        Some(true) => "MATERIALIZED ",
        Some(false) => "NOT MATERIALIZED ",
    };
    format!("{}{columns} AS {materialized}(\n", identifier(&step.name))
}

/// `step` as the last step of a model, which its file writes without a name, a header or a
/// `WITH` of its own: a comment its text starts with joins its title, and a text that starts
/// with `WITH`, whose tables would read as steps, becomes the table of a `SELECT`. DuckDB
/// loses the tables of a `WITH` that is only between parentheses after another one.
pub(crate) fn as_last(mut step: WrittenStep, position: usize) -> WrittenStep {
    step.name = automatic(position);
    step.header = StepHeader::default();
    let found = tokens(&step.text).unwrap_or_default();
    let first = found.iter().find(|token| token.is_significant());
    let start = first.map_or(step.text.len(), |token| token.start);
    let comments: Vec<String> = found
        .iter()
        .take_while(|token| !token.is_significant())
        .filter(|token| token.is_comment())
        .flat_map(|token| comment_lines(token, &step.text))
        .collect();
    // The first word, after a parenthesis only when a step comes before this one.
    let inside = |token: &&Token| position > 1 && token.is_symbol('(');
    let mut significant = found.iter().filter(|token| token.is_significant());
    let word = significant.find(|token| !inside(token));
    let with = word.is_some_and(|token| token.is_word(&step.text, "WITH"));
    if !comments.is_empty() {
        step.title = Some(
            step.title
                .iter()
                .cloned()
                .chain(comments)
                .collect::<Vec<_>>()
                .join("\n"),
        );
        step.text = normal(&step.text[start..], true);
    }
    if with {
        step.text = every_row(&step.text).into();
    }
    step
}

/// `step` with its title and its text in the form they are stored in.
pub(crate) fn stored(mut step: WrittenStep) -> WrittenStep {
    step.title = step
        .title
        .map(|title| title_lines(&title).collect::<Vec<_>>().join("\n"));
    step.text = normal(&without_end(&step.text), false);
    step
}

/// `text` without the `;` after its last token.
fn without_end(text: &str) -> String {
    let tokens = tokens(text).unwrap_or_default();
    let last = tokens
        .iter()
        .rposition(|token| token.is_significant() && !token.is_symbol(';'));
    tokens
        .iter()
        .enumerate()
        .filter(|(at, token)| last.is_none_or(|last| *at <= last) || !token.is_symbol(';'))
        .map(|(_, token)| token.of(text))
        .collect()
}
