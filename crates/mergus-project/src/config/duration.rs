//! The durations, windows and delete columns of the project files (MG-REQ-0384), and the tables
//! of tests of a model (MG-REQ-0806): the check of each value, whose error shows the accepted
//! form.

use mergus_contracts::time::{Interval, Unit};
use mergus_contracts::{Text, text};
use serde_json::Value;

use super::ConfigKind;
use super::convert::{Converted, Segment, dotted};
use crate::ProjectError;

/// What a key of a project file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// A duration, with its shortest unit.
    Duration(Unit),
    /// A daily window.
    Window,
    /// How the deletes of a table are found; whether by comparing its keys too.
    Deletes(bool),
    /// A table of tests.
    Tests,
}

/// A duration in minutes, hours and days.
const DAYS: Form = Form::Duration(Unit::Minute);

/// A duration in seconds, minutes, hours and days.
const HOURS: Form = Form::Duration(Unit::Second);

/// The key of a trigger that says how often its source is checked.
const EVERY: &str = "every";

/// The test whose values are durations, by column (MG-REQ-0806.3).
const FRESHNESS: &str = "freshness";

/// Reads the `every` of a trigger, in seconds, minutes, hours or days (MG-REQ-0384.1).
pub(crate) fn every(text: &str) -> Option<Interval> {
    Interval::parse(text).filter(|_| is_valid(HOURS, &Value::from(text)))
}

/// Checks each duration, window, delete column and table of tests of `file`, a file of `kind` at
/// `path` whose text is `text`. The problems the schema found in a wrong one give way to one that
/// shows the accepted form. The `every` of a trigger has its own check, in [`super::schedule`].
pub(crate) fn check(
    kind: ConfigKind,
    path: &str,
    text: &str,
    file: &Converted,
    problems: &mut Vec<ProjectError>,
) {
    for (at, form, value) in keys(kind, &file.value) {
        let of_trigger = matches!(at.last(), Some(Segment::Key(key)) if key == EVERY);
        let written = form != Form::Window || local_times(text, file, &at, value);
        if of_trigger || (is_valid(form, value) && written) {
            continue;
        }
        let key = dotted(&at);
        problems.retain(|problem| !is_about(problem, &key));
        problems.push(ProjectError::InvalidValue {
            path: path.to_owned(),
            line: file.lines.get(&at).map_or(1, |lines| lines.value),
            message: expected(form, value),
            key,
            suggestion: None,
        });
    }
}

/// Whether `problem` is one of the schema about the value of `key`, or of a key inside it.
pub(super) fn is_about(problem: &ProjectError, key: &str) -> bool {
    let inside = |found: &str| {
        found
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
    };
    match problem {
        ProjectError::InvalidValue { key: found, .. } => found == key || inside(found),
        ProjectError::UnknownKey { key: found, .. } => inside(found),
        _ => false,
    }
}

/// `value` as a message shows it: a string without its quotes.
fn shown(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

/// Why a value that is not of `form` is refused, with the accepted form.
fn expected(form: Form, value: &Value) -> Text {
    let value = shown(value);
    match form {
        Form::Duration(Unit::Second) => text!("project-duration-seconds", value),
        Form::Duration(_) => text!("project-duration", value),
        Form::Window => text!("project-window", value),
        Form::Deletes(true) => text!("project-deletes", value),
        Form::Deletes(false) => text!("project-deletes-files", value),
        Form::Tests => text!("project-tests", value),
    }
}

/// Whether `value` is of `form`.
fn is_valid(form: Form, value: &Value) -> bool {
    match (form, value) {
        (Form::Duration(shortest), Value::String(text)) => {
            Interval::parse(text).is_some_and(|read| read.shortest_unit() >= shortest)
        }
        (Form::Window, Value::Object(table)) => {
            table.len() == 2
                && ["start", "end"].iter().all(|key| {
                    let time = table.get(*key).and_then(Value::as_str);
                    time.is_some_and(|time| time.len() == 8 && time.get(5..6) == Some(":"))
                })
        }
        (Form::Deletes(_), Value::Object(table)) => {
            let column = table.get("column").and_then(Value::as_str);
            table.len() == 1 && column.is_some_and(|column| !column.is_empty())
        }
        (Form::Deletes(compare), Value::String(text)) => {
            text == "none" || (compare && text == "compare")
        }
        (Form::Tests, Value::Object(_)) => true,
        _ => false,
    }
}

/// Whether the times of the window table at `at` are written as TOML local times with their
/// seconds, not as strings: the text of each is then its value.
fn local_times(text: &str, file: &Converted, at: &[Segment], window: &Value) -> bool {
    ["start", "end"].iter().all(|key| {
        let Some(value) = window.get(key).and_then(Value::as_str) else {
            return true;
        };
        let mut time = at.to_vec();
        time.push(Segment::Key((*key).to_owned()));
        let span = file.lines.get(&time).map(|lines| lines.span.clone());
        span.and_then(|span| text.get(span)) == Some(value)
    })
}

/// A key of a file: its path, what it holds and its value.
type Key<'v> = (Vec<Segment>, Form, &'v Value);

/// The keys of `value`, a file of `kind`, that are set and hold one of these forms.
fn keys(kind: ConfigKind, value: &Value) -> Vec<Key<'_>> {
    let mut found = Vec::new();
    match kind {
        ConfigKind::Project => {
            push(value, &["limits", "wall_time"], HOURS, &mut found);
            let triggers = value.get("triggers").and_then(Value::as_array);
            for (index, trigger) in triggers.into_iter().flatten().enumerate() {
                if let Some(every) = trigger.get(EVERY) {
                    let key = |name: &str| Segment::Key(name.to_owned());
                    let at = vec![key("triggers"), Segment::Index(index), key(EVERY)];
                    found.push((at, HOURS, every));
                }
            }
        }
        ConfigKind::Source => {
            for key in ["retention", "query_timeout", "overlap"] {
                push(value, &[key], DAYS, &mut found);
            }
            push(value, &["window"], Form::Window, &mut found);
            let compare = value.get("kind").and_then(Value::as_str) != Some("files");
            for table in names(value.get("tables")) {
                push(value, &["tables", table, "overlap"], DAYS, &mut found);
                push(value, &["tables", table, "delete_window"], DAYS, &mut found);
                let deletes = Form::Deletes(compare);
                push(value, &["tables", table, "deletes"], deletes, &mut found);
            }
        }
        ConfigKind::Folder => {
            for section in names(Some(value)) {
                push(value, &[section, "fresh"], DAYS, &mut found);
                push(value, &[section, "wall_time"], HOURS, &mut found);
                for tests in ["checks", "warnings"] {
                    push(value, &[section, tests], Form::Tests, &mut found);
                    let table = value.get(section).and_then(|table| table.get(tests));
                    for column in names(table.and_then(|table| table.get(FRESHNESS))) {
                        push(
                            value,
                            &[section, tests, FRESHNESS, column],
                            DAYS,
                            &mut found,
                        );
                    }
                }
            }
        }
    }
    found
}

/// The keys of `table`, none when it is not a table.
fn names(table: Option<&Value>) -> impl Iterator<Item = &str> {
    table
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|table| table.keys().map(String::as_str))
}

/// Adds the key at `at` to `found` when `value` sets it.
fn push<'v>(value: &'v Value, at: &[&str], form: Form, found: &mut Vec<Key<'v>>) {
    let set = at.iter().try_fold(value, |value, key| value.get(key));
    if let Some(set) = set {
        let at = at.iter().map(|key| Segment::Key((*key).to_owned()));
        found.push((at.collect(), form, set));
    }
}
