//! Step 1 of stage 6: the tests of the candidates, run before the commit so that a failing
//! version is never visible (MG-REQ-0811).

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_contracts::{Text, Told, displayed, text};
use mergus_plan::StepFailure;
use mergus_ports::{DatabaseConnection, PortError};
use mergus_quality::{
    CheckEntry, Examples, Gate, QualityQuery, Relation, Scope, Test, TestResult, compile,
    compile_examples, example_columns,
};

use crate::GOLD_STORAGE;

/// The tests of the candidate of one model.
pub struct TableTests<'a> {
    /// The model.
    pub model: &'a str,
    /// Its candidate as the connection names it, its columns and the relations its
    /// `relationship` tests read.
    pub relation: Relation<'a>,
    /// Its `checks` entries, in order.
    pub checks: &'a [CheckEntry],
    /// The rows its row-level tests read (MG-REQ-0814).
    pub scope: Scope,
    /// The columns of its `key` option; empty for none. The failing rows are named by them,
    /// else by the columns of its first `unique` test (MG-REQ-0816.1).
    pub key: &'a [String],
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
/// (MG-REQ-0134.1), and one DuckDB cannot compute with `MG-0808` (MG-REQ-0806.9), never as a
/// failed test.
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
        let tests: Vec<Test> = table
            .checks
            .iter()
            .map(|entry| entry.check.test.clone())
            .collect();
        let Some(query) =
            compile(&table.relation, &tests, &table.scope).map_err(|e| failed(e.into()))?
        else {
            continue;
        };
        let counts = run(connection, &query, run_time, table.published_rows)
            .and_then(|batches| counts(&batches))
            .map_err(failed)?;
        let total_rows = counts.last().copied().unwrap_or_default();
        let key = example_columns(table.key, &tests);
        for (entry, failing_rows) in table.checks.iter().zip(counts) {
            let test = &entry.check.test;
            let examples = examples_of(connection, table, key, test, failing_rows, run_time)
                .map_err(failed)?;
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

/// Why a test query failed.
#[derive(Debug, thiserror::Error)]
enum QueryError {
    Compile(#[from] mergus_quality::CompileError),
    Port(#[from] PortError),
    Shape(Text),
}

impl QueryError {
    /// Its message for the tests of `model`: for a query the locked session refused, the
    /// model and the kind of access, never DuckDB's text (MG-REQ-0134.1); for one DuckDB
    /// cannot compute, the model and DuckDB's message (MG-REQ-0806.9).
    fn told(&self, model: &str) -> Text {
        match self {
            Self::Port(PortError::LockRefused { access }) => text!(
                "publish-tests-locked",
                model,
                access = access.message().text::<Text, _>()
            ),
            Self::Port(error @ (PortError::Failed(_) | PortError::Refused { .. })) => {
                text!(
                    "publish-tests-not-computed",
                    model,
                    error = error.text::<Text, _>()
                )
            }
            _ => self.text(),
        }
    }

    /// Its code: the locked session refusing a query is `MG-0103` (MG-REQ-0134.1); a
    /// query DuckDB cannot compute is `MG-0808` (MG-REQ-0806.9); the DuckDB session of the
    /// tests failing with a kind the port gives is a failure of stage 6's storage
    /// (MG-REQ-0905.1); a query Mergus built wrong is a defect of Mergus.
    fn code(&self) -> &'static str {
        match self {
            Self::Port(PortError::LockRefused { .. }) => LOCK_REFUSED,
            Self::Port(PortError::Failed(_) | PortError::Refused { .. }) => NOT_COMPUTED,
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

/// The code of a test DuckDB cannot compute (MG-REQ-0806.9).
const NOT_COMPUTED: &str = "MG-0808";

/// The code of a defect of Mergus (MG-1304).
const INTERNAL: &str = "MG-1304";

fn run(
    connection: &mut dyn DatabaseConnection,
    query: &QualityQuery,
    run_time: i64,
    published_rows: Option<i64>,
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
/// MG-REQ-0816.3).
fn examples_of(
    connection: &mut dyn DatabaseConnection,
    table: &TableTests<'_>,
    key: &[String],
    test: &Test,
    failing_rows: i64,
    run_time: i64,
) -> Result<Examples, QueryError> {
    Ok(if !test.is_row_level() {
        Examples::WholeTable
    } else if key.is_empty() {
        Examples::NoKey
    } else if failing_rows > 0 {
        Examples::Keys(examples(connection, table, key, test, run_time)?)
    } else {
        Examples::Keys(Vec::new())
    })
}

/// Up to three values of the `key` columns of the rows of `table` that fail `test`.
fn examples(
    connection: &mut dyn DatabaseConnection,
    table: &TableTests<'_>,
    key: &[String],
    test: &Test,
    run_time: i64,
) -> Result<Vec<String>, QueryError> {
    let Some(query) = compile_examples(&table.relation, test, &table.scope, key)? else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::new();
    for batch in run(connection, &query, run_time, table.published_rows)? {
        let column = batch
            .columns()
            .first()
            .and_then(|column| column.as_any().downcast_ref::<StringArray>())
            .ok_or_else(|| QueryError::Shape(text!("publish-key-not-text")))?;
        keys.extend((0..column.len()).map(|row| column.value(row).to_owned()));
    }
    Ok(keys)
}
