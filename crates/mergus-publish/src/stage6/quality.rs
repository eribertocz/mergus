//! Step 1 of stage 6 for a run: the `checks` of each gold model whose candidate the run
//! writes, on a DuckDB session where each candidate is a table named after its model
//! (MG-REQ-0811), and the blocking `not_null` columns of each model (MG-REQ-0216.1).

use std::collections::{BTreeMap, BTreeSet};

use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Database, DatabaseLocation, PortError, SessionLock, SqlParser};
use mergus_project::{Effective, ModelOptions, ReadProject};
use mergus_quality::{
    Action, CheckContext, CheckEntry, Gate, ReadError, Relation, Scope, Test, matches_column,
};
use serde_json::Value;

use super::candidate::{self, Rows};
use super::outputs::Outputs;
use super::tables::{PlanTable, Tables};
use super::{INTERNAL, failure};
use crate::{GOLD_STORAGE, TableTests};

/// Runs the tests of every candidate of `tables` that the run writes, on a session that
/// `cancel` interrupts and that is locked, with nothing allowed, once the candidates are
/// loaded and before the first test query (MG-REQ-0134), and reports each result to `outputs` as it ends, then the samples of
/// the failing rows and the profile of every candidate. When no test blocks, the monitors of
/// every gold table of the plan run last (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
/// MG-REQ-0818).
///
/// # Errors
///
/// Fails, naming the model, when its checks cannot be read, its candidate cannot be loaded,
/// its tests cannot run or an output cannot be read or recorded.
pub(super) fn run_tests(
    database: &dyn Database,
    parser: &dyn SqlParser,
    read: &ReadProject,
    tables: &Tables,
    outputs: &Outputs<'_>,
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
    connection
        .lock(&SessionLock::default())
        .map_err(|error| failed("tests", error))?;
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
    let gate = outputs.tests(connection.as_mut(), &tests)?;
    outputs.after_tests(connection.as_mut(), &tables.planned, &written, &gate)?;
    Ok(gate)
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
/// by a pattern (MG-REQ-0216.1, MG-REQ-0806.2).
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
        .filter(|column| {
            patterns
                .iter()
                .any(|pattern| matches_column(pattern, column))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use mergus_project::Origin;
    use mergus_quality::{Action, Check, CheckEntry, Test};

    use super::not_null;

    /// A `not_null` test of `pattern` with `action`.
    fn entry(action: Action, pattern: &str) -> CheckEntry {
        CheckEntry {
            text: format!("not_null = \"{pattern}\""),
            check: Check {
                action,
                test: Test::NotNull {
                    columns: vec![pattern.to_owned()],
                },
            },
            origin: Origin::Default,
        }
    }

    #[test]
    fn mg_req_0806_2_blocking_patterns_name_the_columns_never_null() {
        let entries = [
            entry(Action::Block, "day"),
            entry(Action::Block, "*_ID"),
            entry(Action::Warn, "note"),
        ];
        let columns = ["day", "order_id", "note", "amount"].map(str::to_owned);
        let found: Vec<String> = not_null(&entries, &columns).into_iter().collect();
        assert_eq!(found, ["day", "order_id"]);
    }
}
