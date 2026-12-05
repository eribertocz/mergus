//! Step 1 of stage 6 for a run: the `checks` of each gold model whose candidate the run
//! writes, on a DuckDB session where each candidate is a table named after its model
//! (MG-REQ-0811), and the blocking `not_null` columns of each model (MG-REQ-0216.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::{CancelToken, Database, DatabaseLocation, PortError, SqlParser};
use mergus_project::{Effective, ModelOptions};
use mergus_quality::{Action, CheckContext, CheckEntry, Gate, ReadError, Relation, Scope, Test};
use serde_json::Value;

use super::candidate::{self, Rows};
use super::tables::{PlanTable, Tables};
use super::{INTERNAL, failure};
use crate::{GOLD_STORAGE, ReadProject, StepFailure, TableTests, test_candidates};

/// Runs the tests of every candidate of `tables` that the run writes, on a session that
/// `cancel` interrupts. `run_time` is the run's start time in microseconds since 1970-01-01
/// 00:00:00 UTC.
///
/// # Errors
///
/// Fails, naming the model, when its checks cannot be read, its candidate cannot be loaded
/// or its tests cannot run.
pub(super) fn run_tests(
    database: &dyn Database,
    parser: &dyn SqlParser,
    read: &ReadProject,
    tables: &Tables,
    run_time: i64,
    cancel: &CancelToken,
) -> Result<Gate, StepFailure> {
    let failed = |name: &str, error: PortError| {
        let message = format!("the DuckDB session of the tests cannot load the candidate: {error}");
        failure(name, GOLD_STORAGE, message)
    };
    let mut connection = database
        .connect(&DatabaseLocation::InMemory)
        .map_err(|error| failed("tests", error))?;
    connection.interrupt_on(cancel);
    let written: Vec<_> = tables
        .planned
        .iter()
        .filter_map(|table| Some((table, table.rows.as_ref()?)))
        .collect();
    let mut references = BTreeMap::new();
    for (table, rows) in &written {
        candidate::load(connection.as_mut(), &table.model, rows)
            .map_err(|error| failed(&table.model, error))?;
        references.insert(table.model.clone(), vec![table.model.clone()]);
    }
    let prepared = prepare(parser, read, &written)?;
    let tests: Vec<TableTests<'_>> = prepared
        .iter()
        .map(|table| TableTests {
            model: table.model,
            relation: Relation {
                name: &table.name,
                columns: &table.columns,
                references: &references,
            },
            checks: &table.entries,
            scope: Scope::Full,
            key: &table.key,
            published_rows: table.published,
        })
        .collect();
    test_candidates(connection.as_mut(), &tests, run_time, &mut |_| {})
}

/// What the tests of one written candidate read.
struct Prepared<'t> {
    model: &'t str,
    name: Vec<String>,
    columns: Vec<String>,
    entries: Vec<CheckEntry>,
    key: Vec<String>,
    published: Option<i64>,
}

/// The tests of each written candidate that has `checks`.
///
/// # Errors
///
/// Fails, naming the model, when its checks cannot be read.
fn prepare<'t>(
    parser: &dyn SqlParser,
    read: &ReadProject,
    written: &[(&'t PlanTable, &'t Rows)],
) -> Result<Vec<Prepared<'t>>, StepFailure> {
    let mut prepared = Vec::new();
    for (table, rows) in written {
        let entries = checks(parser, read, &table.model)
            .map_err(|message| failure(&table.model, INTERNAL, message))?;
        if entries.is_empty() {
            continue;
        }
        prepared.push(Prepared {
            model: table.model.as_str(),
            name: vec![table.model.clone()],
            columns: rows.columns(),
            entries,
            key: options(read, &table.model).map(key).unwrap_or_default(),
            published: table.previous.as_ref().and_then(|entry| entry.row_count),
        });
    }
    Ok(prepared)
}

/// The effective options of `model`.
fn options<'r>(read: &'r ReadProject, model: &str) -> Option<&'r ModelOptions> {
    read.models
        .iter()
        .find(|candidate| candidate.options.name == model)
        .map(|candidate| &candidate.options)
}

/// The `checks` entries of `model`.
///
/// # Errors
///
/// Fails, with a message, when they cannot be read; stage 1 already rejected invalid ones.
pub(super) fn checks(
    parser: &dyn SqlParser,
    read: &ReadProject,
    model: &str,
) -> Result<Vec<CheckEntry>, String> {
    let Some(options) = options(read, model) else {
        return Ok(Vec::new());
    };
    let models: BTreeSet<String> = read.models.iter().map(|m| m.options.name.clone()).collect();
    let context = CheckContext {
        parser,
        models: &models,
    };
    mergus_quality::read_checks(options, &context).map_err(|error| match error {
        ReadError::Port(error) => error.to_string(),
        ReadError::Invalid(errors) => format!("{} invalid checks", errors.len()),
    })
}

/// The columns of its `key` option: a column name or a list of them.
fn key(options: &ModelOptions) -> Vec<String> {
    let Some(Effective::Single(setting)) = options.options.get("key") else {
        return Vec::new();
    };
    match &setting.value {
        Value::String(column) => vec![column.clone()],
        Value::Array(columns) => columns
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// The columns of `columns` that a blocking `not_null` test of `entries` names, directly or
/// by a pattern where `*` matches any text (MG-REQ-0216.1).
pub(super) fn not_null(entries: &[CheckEntry], columns: &[String]) -> BTreeSet<String> {
    let patterns: Vec<&str> = entries
        .iter()
        .filter(|entry| entry.check.action == Action::Block)
        .filter_map(|entry| match &entry.check.test {
            Test::NotNull { columns } => Some(columns),
            _ => None,
        })
        .flatten()
        .map(String::as_str)
        .collect();
    columns
        .iter()
        .filter(|column| patterns.iter().any(|pattern| matches(pattern, column)))
        .cloned()
        .collect()
}

/// Whether `text` matches `pattern`, where `*` matches any text.
fn matches(pattern: &str, text: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == text,
        Some((head, rest)) => {
            let Some(tail) = text.strip_prefix(head) else {
                return false;
            };
            (0..=tail.len())
                .filter(|index| tail.is_char_boundary(*index))
                .any(|index| matches(rest, &tail[index..]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_pattern_matches_any_text_at_its_star() {
        assert!(matches("*_id", "customer_id"));
        assert!(matches("id", "id"));
        assert!(matches("a*b*c", "axxbyyc"));
        assert!(!matches("*_id", "identifier"));
        assert!(!matches("id", "ids"));
    }
}
