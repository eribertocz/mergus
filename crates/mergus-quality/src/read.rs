//! The checks of a model: those of its declaration, and what its `mergus.toml` watches
//! (MG-REQ-0808).

use std::collections::BTreeSet;

use mergus_contracts::time::{Interval, Unit};
use mergus_contracts::{Text, text};
use mergus_project::{DUCKDB, Declaration, Effective, ModelOptions, Origin, ProjectError, Setting};
use serde_json::Value;

use crate::{Action, Check, Test};

/// One check and where it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckEntry {
    /// The check as its file writes it, on one line (MG-REQ-0808.2).
    pub text: String,
    /// The check.
    pub check: Check,
}

/// Every check of the model with this `declaration` and these `options`: that of its key, those of
/// the columns that are never empty, its `checks` and the `warnings` of its `mergus.toml`, each in
/// the order written.
///
/// # Errors
///
/// Every one of `warnings` that is not valid.
pub fn read_checks(
    declaration: &Declaration,
    options: &ModelOptions,
) -> Result<Vec<CheckEntry>, Vec<ProjectError>> {
    let texts = declaration.promises().into_iter().map(|(text, _)| text);
    let mut entries: Vec<CheckEntry> = texts
        .zip(declared(declaration))
        .map(|(text, check)| CheckEntry { text, check })
        .collect();
    let mut errors = Vec::new();
    let watched = match options.options.get("warnings") {
        Some(Effective::List(settings)) => settings.as_slice(),
        _ => &[],
    };
    for setting in watched {
        let (text, test) = watch(&setting.value, declaration);
        match test {
            Ok(test) => entries.push(CheckEntry {
                text,
                check: Check {
                    action: Action::Warn,
                    test,
                },
            }),
            Err(reason) => errors.push(malformed(setting, &text, reason)),
        }
    }
    if errors.is_empty() {
        Ok(entries)
    } else {
        Err(errors)
    }
}

/// The checks of `declaration`, in the order of [`Declaration::promises`].
fn declared(declaration: &Declaration) -> Vec<Check> {
    let blocks = |test| Check {
        action: Action::Block,
        test,
    };
    let key = declaration
        .key
        .iter()
        .map(|columns| match columns.as_slice() {
            [] => Test::OneRow,
            columns => Test::Unique {
                columns: columns.to_vec(),
            },
        });
    let required = declaration.never_empty().map(|column| Test::Required {
        column: column.name.clone(),
    });
    let mut checks: Vec<Check> = key.chain(required).map(blocks).collect();
    checks.extend(declaration.checks.iter().map(|check| Check {
        action: if check.warns {
            Action::Warn
        } else {
            Action::Block
        },
        test: test_of(check),
    }));
    checks
}

/// What `check` checks.
fn test_of(check: &mergus_project::Check) -> Test {
    let column = || check.columns.first().cloned().unwrap_or_default();
    let (min, max) = (check.min.clone(), check.max.clone());
    match (check.kind.as_str(), &check.to) {
        ("allowed", _) => Test::Allowed {
            column: column(),
            values: check.values.clone(),
        },
        ("range", _) => Test::Range {
            column: column(),
            min,
            max,
        },
        (_, Some((table, target))) => Test::Reference {
            columns: check.columns.clone(),
            table: table.clone(),
            target: target.clone(),
        },
        ("rows", _) => Test::Rows { min, max },
        _ => {
            let mut codes = check.code.iter();
            let file = codes.find(|code| code.engine == DUCKDB);
            let file = file.map(|code| (code.file.path.clone(), code.file.text.clone()));
            let (path, sql) = file.unwrap_or_default();
            Test::Query { path, sql }
        }
    }
}

/// The text of `value`, one key of `warnings` alone, and what it watches in the table of
/// `declaration`, or what is wrong with it. The schema of the file says which keys there are.
fn watch(value: &Value, declaration: &Declaration) -> (String, Result<Test, Text>) {
    if let Some(max) = value.get("row_count_change") {
        let max_percent = max.as_f64().unwrap_or_default();
        let test = Test::RowCountChange { max_percent };
        return (format!("row_count_change = {max}"), Ok(test));
    }
    let columns = value.get("freshness").and_then(Value::as_object);
    let Some((column, age)) = columns.and_then(|columns| columns.iter().next()) else {
        return (value.to_string(), Err(text!("quality-not-one-test")));
    };
    let text = format!("freshness.{column} = {age}");
    let known = declaration.column(column);
    if !known.is_some_and(|column| column.data_type.is_of_time()) {
        return (text, Err(text!("quality-not-of-time", column)));
    }
    let test = age.as_str().and_then(minutes);
    let test = test.map(|max_minutes| Test::Freshness {
        column: column.clone(),
        max_minutes,
    });
    (text, test.ok_or_else(|| text!("quality-not-a-duration")))
}

/// The minutes of the duration `text`, in minutes, hours or days (MG-REQ-0384.1).
fn minutes(text: &str) -> Option<i64> {
    let read = Interval::parse(text).filter(|read| read.shortest_unit() >= Unit::Minute)?;
    i64::try_from(read.duration().as_secs() / Unit::Minute.seconds()).ok()
}

/// The problem of the project that `setting`, shown as `entry`, is, because of `reason`.
fn malformed(setting: &Setting, entry: &str, reason: Text) -> ProjectError {
    let (path, line) = match &setting.origin {
        Origin::File { path, line } => (path.clone(), *line),
        Origin::Default => (String::new(), 1),
    };
    ProjectError::InvalidTest {
        path,
        line,
        message: text!("quality-malformed", entry, reason),
    }
}

/// The texts of the checks that the fingerprint of each of `models` takes, in order, once every
/// check of the project is valid. What a `mergus.toml` watches is not there, for it changes no row
/// (MG-REQ-0391.3).
///
/// # Errors
///
/// Every check that is not valid, once however many models inherit it, by file and line.
pub fn model_tests<'m>(
    models: impl IntoIterator<Item = (&'m Declaration, &'m ModelOptions)>,
) -> Result<Vec<Vec<String>>, Vec<ProjectError>> {
    let mut tests = Vec::new();
    let mut problems: Vec<ProjectError> = Vec::new();
    for (declaration, options) in models {
        match read_checks(declaration, options) {
            Ok(entries) => tests.push(texts(&entries)),
            Err(errors) => {
                for problem in errors {
                    if !problems.contains(&problem) {
                        problems.push(problem);
                    }
                }
            }
        }
    }
    if problems.is_empty() {
        return Ok(tests);
    }
    problems.sort_by(|left, right| (left.path(), left.line()).cmp(&(right.path(), right.line())));
    Err(problems)
}

/// The texts of `entries` as a fingerprint takes them: each once, sorted, with the code of a query.
fn texts(entries: &[CheckEntry]) -> Vec<String> {
    let deciding = entries.iter().filter(|it| !it.check.test.is_health());
    let texts: BTreeSet<String> = deciding
        .map(|entry| match &entry.check.test {
            Test::Query { sql, .. } => {
                let sql = sql.replace("\r\n", "\n");
                format!("{}\n{sql}", entry.text)
            }
            _ => entry.text.clone(),
        })
        .collect();
    texts.into_iter().collect()
}
