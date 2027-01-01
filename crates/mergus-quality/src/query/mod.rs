//! All the checks of a table compiled into one query that reads it once (MG-REQ-0812).

mod examples;
mod measure;
mod profile;
mod sample;

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeMap;

use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_qualified, sql};

use crate::Test;
pub use examples::{EXAMPLE_KEYS, compile_examples};
use measure::Measures;
pub use profile::{ProfileColumn, compile_profile, has_min_max};
pub use sample::{DEFAULT_FAILING_ROWS_SAMPLE, compile_sample};

/// The table the tests read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relation<'a> {
    /// The parts of the qualified name of the candidate table, such as
    /// `["silver", "orders"]`, each quoted.
    pub name: &'a [String],
    /// Its columns.
    pub columns: &'a [String],
    /// For each table that a `reference` looks at, the parts of the qualified name to read it: of
    /// a model, its candidate when the run builds it, otherwise its published version.
    pub references: &'a BTreeMap<String, Vec<String>>,
}

/// A parameter of the query, in the order of its `?` placeholders (MG-REQ-0812.3).
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// A value or an edge.
    Value(SqlValue),
    /// The run's start time as a `TIMESTAMP` in UTC.
    RunTime,
    /// `p` of `row_count_change`: the `row_count` of the table's entry in the manifest that
    /// the environment's pointer names, `NULL` when there is no such entry or its
    /// `row_count` is null.
    PublishedRowCount,
}

/// The one query of a table. Its one row has, for the `n`-th check from 1, the `BIGINT`
/// column `check_<n>` with its bad rows, then the `BIGINT` column `checked_rows`, the rows of the
/// table (MG-REQ-0812.1).
#[derive(Clone, Debug, PartialEq)]
pub struct QualityQuery {
    /// The SQL text. Values are never written into it (MG-REQ-0007).
    pub sql: SqlText,
    /// The parameters, in the order of the placeholders of [`QualityQuery::sql`].
    pub parameters: Vec<Parameter>,
    /// The names of the result columns, in order.
    pub columns: Vec<String>,
}

impl QualityQuery {
    /// Returns the values to bind with [`QualityQuery::sql`]. `run_time` is the run's start
    /// time in microseconds since 1970-01-01 00:00:00 UTC, read once per run by the caller;
    /// `published_rows` is `p` of [`Parameter::PublishedRowCount`].
    #[must_use]
    pub fn bind(&self, run_time: i64, published_rows: Option<i64>) -> Vec<SqlValue> {
        self.parameters
            .iter()
            .map(|parameter| match parameter {
                Parameter::Value(value) => value.clone(),
                Parameter::RunTime => SqlValue::TimestampTz(run_time),
                Parameter::PublishedRowCount => {
                    published_rows.map_or(SqlValue::Null, SqlValue::Integer)
                }
            })
            .collect()
    }
}

/// Why the tests of a table cannot be compiled.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CompileError {
    /// A `reference` looks at a table that [`Relation::references`] does not hold. The project's
    /// validation refuses one that does not exist (`T111`), so this is a fault of the caller.
    MissingReference {
        /// The table.
        table: String,
    },
}

impl Told for CompileError {
    fn text(&self) -> Text {
        match self {
            Self::MissingReference { table } => text!("quality-missing-reference", table),
        }
    }
}

displayed!(CompileError);

/// Compiles `tests` on `relation` into one query that reads it once, or returns `None`
/// when there is no test.
///
/// # Errors
///
/// Fails with [`CompileError::MissingReference`] when a `reference` looks at a table that
/// `relation.references` does not hold.
pub fn compile(
    relation: &Relation<'_>,
    tests: &[Test],
) -> Result<Option<QualityQuery>, CompileError> {
    if tests.is_empty() {
        return Ok(None);
    }
    let mut measures = Measures::new(relation);
    let mut select = Vec::new();
    let mut columns = Vec::new();
    for (index, test) in tests.iter().enumerate() {
        let column = format!("check_{}", index + 1);
        select.push(sql!(
            "{measure} AS {name}",
            measure = measures.measure(index, test)?,
            name = quote_identifier(&column)
        ));
        columns.push(column);
    }
    select.push(sql!("count(*) AS \"checked_rows\""));
    columns.push("checked_rows".to_owned());
    let sql = sql!(
        "SELECT {select}{from}",
        select = SqlText::join(select, &sql!(", ")),
        from = source(relation, &measures)
    );
    Ok(Some(QualityQuery {
        sql,
        parameters: measures.parameters,
        columns,
    }))
}

/// The rows the checks read: ` FROM (<relation> with the windows of `measures`) AS t`, then the
/// joins of `measures`.
fn source(relation: &Relation<'_>, measures: &Measures<'_>) -> SqlText {
    let mut sql = sql!(" FROM (SELECT *");
    for window in &measures.windows {
        sql.push(&sql!(", {window}", window));
    }
    let name = quote_qualified(relation.name);
    sql.push(&sql!(" FROM {name}) AS t", name));
    for join in &measures.joins {
        sql.push(&sql!(" {join}", join));
    }
    sql
}
