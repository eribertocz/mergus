//! The durations, windows and delete columns of the project files (MG-REQ-0384): the check of
//! each value, whose error shows the accepted form, and the deprecated forms, which keep
//! working (MG-REQ-0384.4).

use std::ops::Range;

use mergus_contracts::time::{Interval, Unit};
use serde_json::Value;

use super::ConfigKind;
use super::convert::{self, Converted, Segment, dotted};
use crate::ProjectError;

/// What a key of a project file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// A duration whose shortest unit is the first, and whose deprecated form goes up to the
    /// second.
    Duration(Unit, Unit),
    /// A daily window.
    Window,
    /// How the deletes of a table are found; whether by comparing its keys too.
    Deletes(bool),
}

/// A duration in minutes, hours and days.
const DAYS: Form = Form::Duration(Unit::Minute, Unit::Day);

/// A duration in seconds, minutes, hours and days, the days only as an interval.
const HOURS: Form = Form::Duration(Unit::Second, Unit::Hour);

/// The key of a trigger that says how often its source is checked.
const EVERY: &str = "every";

/// The test whose values are durations, by column (MG-REQ-0806.3).
const FRESHNESS: &str = "freshness";

/// Reads the `every` of a trigger, in seconds, minutes, hours or days (MG-REQ-0384.1).
pub(crate) fn every(text: &str) -> Option<Interval> {
    Interval::parse(text).filter(|_| is_valid(HOURS, &Value::from(text)))
}

/// A value in a deprecated form, and the text that replaces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeprecatedValue {
    /// The path of the file, as given.
    pub path: String,
    /// The line of the value, from 1.
    pub line: usize,
    /// The key, dotted from the root of the file.
    pub key: String,
    /// The bytes of the value in the text of the file, quotes included.
    pub span: Range<usize>,
    /// The new form of the value, as TOML.
    pub form: String,
}

/// Every deprecated duration, window and delete column of `text`, the configuration file
/// `path` of `kind`, in the order it writes them (MG-REQ-0384.4); none when `text` is not TOML
/// 1.0.
#[must_use]
pub fn deprecated_values(kind: ConfigKind, path: &str, text: &str) -> Vec<DeprecatedValue> {
    let Some(file) = convert::convert(path, text, &mut Vec::new()) else {
        return Vec::new();
    };
    let mut found: Vec<DeprecatedValue> = keys(kind, &file.value)
        .into_iter()
        .filter_map(|(at, form, value)| {
            let form = replacement(form, value.as_str()?)?;
            let lines = file.lines.get(&at)?;
            Some(DeprecatedValue {
                path: path.to_owned(),
                line: lines.value,
                key: dotted(&at),
                span: lines.span.clone(),
                form,
            })
        })
        .collect();
    found.sort_by_key(|value| value.span.start);
    found
}

/// Checks each duration, window and delete column of `file`, a file of `kind` at `path` whose
/// text is `text`. The problems the schema found in a wrong one give way to one that shows the
/// accepted form. The `every` of a trigger has its own check, in [`super::schedule`].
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
            message: format!("`{}` {}", shown(value), expected(form)),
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
fn expected(form: Form) -> &'static str {
    match form {
        Form::Duration(Unit::Second, _) => {
            "is not a duration; write a positive number and a unit, `second`, `minute`, `hour` or \
             `day`, once or more, such as `\"30 minutes\"` or `\"1 hour 30 minutes\"`"
        }
        Form::Duration(..) => {
            "is not a duration; write a positive number and a unit, `minute`, `hour` or `day`, \
             once or more, such as `\"6 hours\"` or `\"1 day 12 hours\"`"
        }
        Form::Window => {
            "is not a window; write two TOML local times, such as \
             `{ start = 22:00:00, end = 06:00:00 }`"
        }
        Form::Deletes(true) => {
            "is not a way to find deletes; write `{ column = \"<name>\" }`, `\"compare\"` or \
             `\"none\"`"
        }
        Form::Deletes(false) => {
            "is not a way to find deletes in files; write `{ column = \"<name>\" }` or `\"none\"`"
        }
    }
}

/// Whether `value` is of `form`, in its new or its deprecated form.
fn is_valid(form: Form, value: &Value) -> bool {
    match (form, value) {
        (Form::Duration(shortest, longest), Value::String(text)) => Interval::parse(text)
            .is_some_and(|read| {
                read.shortest_unit() >= shortest
                    && (!read.is_deprecated() || read.shortest_unit() <= longest)
            }),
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
            text == "none" || (compare && text == "compare") || replacement(form, text).is_some()
        }
        (Form::Window, Value::String(text)) => replacement(form, text).is_some(),
        _ => false,
    }
}

/// Whether the times of the window table at `at` are written as TOML local times with their
/// seconds, not as strings: the text of each is then its value. The deprecated text has none.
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

/// The new form, as TOML, of `text`, a value of `form` in its deprecated form; `None` for any
/// other text.
fn replacement(form: Form, text: &str) -> Option<String> {
    match form {
        Form::Duration(..) => Interval::parse(text)
            .filter(|read| read.is_deprecated() && is_valid(form, &Value::from(text)))
            .map(|read| format!("\"{read}\"")),
        Form::Window => {
            let (start, end) = text.split_once('-')?;
            (is_clock(start) && is_clock(end))
                .then(|| format!("{{ start = {start}:00, end = {end}:00 }}"))
        }
        Form::Deletes(_) => {
            let column = text
                .strip_prefix("column:")
                .filter(|name| !name.is_empty())?;
            // The escapes of a JSON string are those of a TOML basic string.
            Some(format!("{{ column = {} }}", Value::from(column)))
        }
    }
}

/// Whether `text` is `HH:MM` in 24-hour time.
fn is_clock(text: &str) -> bool {
    let part = |range: Range<usize>, limit: u8| {
        text.get(range).is_some_and(|digits| {
            digits.bytes().all(|byte| byte.is_ascii_digit())
                && digits.parse::<u8>().is_ok_and(|value| value < limit)
        })
    };
    text.len() == 5 && text.get(2..3) == Some(":") && part(0..2, 24) && part(3..5, 60)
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
