//! Step 1 of stage 6: the tests of the candidates, run before the commit so that a failing
//! version is never visible (MG-REQ-0811).

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_contracts::{Text, Told, displayed, text};
use mergus_plan::StepFailure;
use mergus_ports::{DatabaseConnection, PortError, said_of};
use mergus_project::{Fault, Rule};
use mergus_quality::{
    CheckEntry, Examples, Gate, QualityQuery, Relation, Test, TestResult, compile, compile_examples,
};

use crate::GOLD_STORAGE;

/// The tests of the candidate of one model.
pub struct TableTests<'a> {
    /// The model.
    pub model: &'a str,
    /// Its candidate as the connection names it, its columns and the relations its
    /// `reference` checks read.
    pub relation: Relation<'a>,
    /// Its checks, in order.
    pub checks: &'a [CheckEntry],
    /// The columns of its `key`, which name the failing rows (MG-REQ-0816.1); empty for none.
    pub key: &'a [String],
    /// Whether it gives or reads personal data: then no message may hold a value of a table.
    pub personal: bool,
    /// The `row_count` of the table in the manifest the environment's pointer names.
    pub published_rows: Option<i64>,
}

/// Runs the tests of every table on `connection`, where the candidates are, one query per
/// table (MG-REQ-0812), and for each failing row-level test the query of its example keys.
/// `report` gets each result, the `quality_result` event, in order. `run_time` is the run's
/// start time in microseconds since 1970-01-01 00:00:00 UTC.
///
/// # Errors
///
/// Fails when a query cannot be compiled or run; the failure names the model. A query the
/// locked session refuses fails with `MG-0103`, naming the model and the kind of access
/// (MG-REQ-0134.1), and a check whose SQL DuckDB cannot compute breaks `T202`, never as a failed
/// check.
pub fn test_candidates(
    connection: &mut dyn DatabaseConnection,
    tables: &[TableTests<'_>],
    run_time: i64,
    report: &mut dyn FnMut(&TestResult),
) -> Result<Gate, StepFailure> {
    let mut results = Vec::new();
    for table in tables {
        let failed = |error: QueryError| StepFailure {
            rule: None,
            name: table.model.to_owned(),
            code: Some(error.code()),
            message: error.told(table.model),
        };
        let asked = (run_time, table.published_rows);
        let tests: Vec<Test> = table
            .checks
            .iter()
            .map(|entry| entry.check.test.clone())
            .collect();
        let Some(query) = compile(&table.relation, &tests).map_err(|e| failed(e.into()))? else {
            continue;
        };
        let counts = match run(connection, &query, asked) {
            Ok(batches) => counts(&batches).map_err(failed)?,
            Err(error) => {
                let fault = not_computed(connection, table, asked, &error);
                return Err(fault.map_or_else(|| failed(error), |it| of_fault(table.model, &it)));
            }
        };
        let total_rows = counts.last().copied().unwrap_or_default();
        for (entry, failing_rows) in table.checks.iter().zip(counts) {
            let test = &entry.check.test;
            let examples =
                examples_of(connection, table, test, failing_rows, asked).map_err(failed)?;
            let result = TestResult {
                model: table.model.to_owned(),
                test: entry.text.clone(),
                rule: test.rule(),
                action: entry.check.action,
                failing_rows,
                total_rows,
                examples,
            };
            report(&result);
            results.push(result);
        }
    }
    Ok(Gate::new(results))
}

/// The check of `table` whose SQL is what made its one query fail with `error`: the first that
/// fails alone, with what DuckDB says of it.
fn not_computed(
    connection: &mut dyn DatabaseConnection,
    table: &TableTests<'_>,
    asked: Asked,
    error: &QueryError,
) -> Option<Fault> {
    if !matches!(error, QueryError::Port(error) if is_of_text(error)) {
        return None;
    }
    for entry in table.checks {
        let Test::Query { path, .. } = &entry.check.test else {
            continue;
        };
        let alone = compile(&table.relation, std::slice::from_ref(&entry.check.test));
        let Ok(Some(query)) = alone else {
            continue;
        };
        if let Err(QueryError::Port(error)) = run(connection, &query, asked)
            && is_of_text(&error)
        {
            let said = error.text::<Text, _>().to_string();
            let (said, line) = said_of(&said);
            // The text starts at the second line of what DuckDB computes.
            let line = line.and_then(|line| line.checked_sub(1));
            let (line, detail) = if table.personal {
                (None, text!("publish-check-not-told"))
            } else {
                (line, text!("publish-check-not-computed", error = said))
            };
            return Some(Fault {
                rule: Rule::T202,
                path: path.clone(),
                line,
                column: None,
                detail,
            });
        }
    }
    None
}

/// Whether `error` is what DuckDB says of a text.
fn is_of_text(error: &PortError) -> bool {
    matches!(error, PortError::Failed(_) | PortError::Refused { .. })
}

/// The failure of `model` because its checks break `fault`.
fn of_fault(model: &str, fault: &Fault) -> StepFailure {
    StepFailure {
        name: model.to_owned(),
        code: Some(fault.rule.code()),
        rule: Some(fault.rule.to_string()),
        message: fault.text(),
    }
}

/// Why a test query failed.
#[derive(Debug, thiserror::Error)]
enum QueryError {
    Compile(#[from] mergus_quality::CompileError),
    Port(#[from] PortError),
    Shape(Text),
}

impl QueryError {
    /// Its message for the tests of `model`: for a query the locked session refused, the
    /// model and the kind of access, never DuckDB's text (MG-REQ-0134.1).
    fn told(&self, model: &str) -> Text {
        match self {
            Self::Port(PortError::LockRefused { access }) => text!(
                "publish-tests-locked",
                model,
                access = access.message().text::<Text, _>()
            ),
            _ => self.text(),
        }
    }

    /// Its code: the locked session refusing a query is `MG-0103` (MG-REQ-0134.1); the DuckDB
    /// session of the tests failing is a failure of stage 6's storage (MG-REQ-0905.1); a query
    /// Mergus built wrong is a defect of Mergus.
    fn code(&self) -> &'static str {
        match self {
            Self::Port(PortError::LockRefused { .. }) => LOCK_REFUSED,
            Self::Port(_) => GOLD_STORAGE,
            Self::Compile(_) | Self::Shape(_) => INTERNAL,
        }
    }
}

impl Told for QueryError {
    fn text(&self) -> Text {
        match self {
            Self::Compile(error) => text!("publish-compile", error),
            Self::Port(error) => text!("publish-port", error = error.text::<Text, _>()),
            Self::Shape(detail) => text!("publish-shape", detail),
        }
    }
}

displayed!(QueryError);

/// The code of a project text the locked run session refused (MG-REQ-0134.1).
const LOCK_REFUSED: &str = "MG-0103";

/// The code of a defect of Mergus (MG-1304).
const INTERNAL: &str = "MG-1304";

/// The run's start time and the rows that the table had in the last version published.
type Asked = (i64, Option<i64>);

fn run(
    connection: &mut dyn DatabaseConnection,
    query: &QualityQuery,
    (run_time, published_rows): Asked,
) -> Result<Vec<RecordBatch>, QueryError> {
    Ok(connection.query_arrow(&query.sql, &query.bind(run_time, published_rows))?)
}

/// The one row of the counts query: each test's violations, then `checked_rows`.
fn counts(batches: &[RecordBatch]) -> Result<Vec<i64>, QueryError> {
    let rows: usize = batches.iter().map(RecordBatch::num_rows).sum();
    let batch = batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .filter(|_| rows == 1)
        .ok_or_else(|| QueryError::Shape(text!("publish-not-one-row")))?;
    batch
        .columns()
        .iter()
        .map(|column| {
            column
                .as_any()
                .downcast_ref::<Int64Array>()
                .filter(|column| !column.is_null(0))
                .map(|column| column.value(0))
                .ok_or_else(|| QueryError::Shape(text!("publish-count-not-bigint")))
        })
        .collect()
}

/// What names the failing rows of `test` in the message of a blocked run (MG-REQ-0816.1,
/// MG-REQ-0816.3): no value of a table with personal data.
fn examples_of(
    connection: &mut dyn DatabaseConnection,
    table: &TableTests<'_>,
    test: &Test,
    failing_rows: i64,
    asked: Asked,
) -> Result<Examples, QueryError> {
    Ok(if matches!(test, Test::Query { .. }) {
        Examples::Query
    } else if !test.is_row_level() {
        Examples::WholeTable
    } else if table.key.is_empty() {
        Examples::NoKey
    } else if failing_rows > 0 && !table.personal {
        Examples::Keys(examples(connection, table, test, asked)?)
    } else {
        Examples::Keys(Vec::new())
    })
}

/// Up to three values of the `key` columns of the rows of `table` that fail `test`.
fn examples(
    connection: &mut dyn DatabaseConnection,
    table: &TableTests<'_>,
    test: &Test,
    asked: Asked,
) -> Result<Vec<String>, QueryError> {
    let Some(query) = compile_examples(&table.relation, test, table.key)? else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::new();
    for batch in run(connection, &query, asked)? {
        let column = batch
            .columns()
            .first()
            .and_then(|column| column.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| QueryError::Shape(text!("publish-key-not-text")))?;
        keys.extend((0..column.len()).map(|row| column.value(row).to_owned()));
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use mergus_ports::{PortError, RefusedAccess};

    use super::is_of_text;

    /// A query that the locked session refused is not an error of the code of a check, which would
    /// say what DuckDB said (MG-REQ-0134.1).
    #[test]
    fn mg_req_0808_3_only_what_duckdb_says_of_a_text_is_of_the_check() {
        let access = RefusedAccess::File;
        assert!(!is_of_text(&PortError::LockRefused { access }));
        let (said, line) = ("no column".to_owned(), None);
        assert!(is_of_text(&PortError::Refused { said, line }));
    }
}
