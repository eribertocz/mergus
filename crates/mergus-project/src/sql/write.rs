//! The one form of a `.sql` model (MG-REQ-0677): its steps as its file writes them.

use super::name::identifier;
use super::steps::{lines, title_lines};
use super::{SqlSteps, WrittenStep, read_sql_steps};

/// The canonical text of `steps`, once it reads back as the same steps (MG-REQ-0677.7); `None`
/// when it does not.
#[must_use]
pub fn canonical_sql(steps: &SqlSteps) -> Option<String> {
    let text = written(steps);
    (read_sql_steps(&text).as_ref() == Some(steps)).then_some(text)
}

/// The canonical text of `steps` (MG-REQ-0677).
fn written(all: &SqlSteps) -> String {
    let steps = &all.steps;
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
            text.push_str(if all.recursive {
                "WITH RECURSIVE "
            } else {
                "WITH "
            });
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
