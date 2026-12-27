//! All the tests of a table compiled into one query that reads it once (MG-REQ-0812), on
//! the changed periods of an incremental model (MG-REQ-0814).

mod examples;
mod measure;
mod profile;
mod sample;

use mergus_contracts::{Text, Told, displayed, text};
use std::collections::BTreeMap;

use mergus_ports::{SqlText, SqlValue, quote_identifier, quote_qualified, sql};

use crate::Test;
pub use examples::{EXAMPLE_KEYS, compile_examples, example_columns};
use measure::Measures;
pub use profile::{ProfileColumn, compile_profile, has_min_max, profile_scope};
pub use sample::{DEFAULT_FAILING_ROWS_SAMPLE, MAX_FAILING_ROWS_SAMPLE, compile_sample};

/// Microseconds in a day.
const DAY: i64 = 86_400_000_000;

/// The table the tests read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relation<'a> {
    /// The parts of the qualified name of the candidate table, such as
    /// `["silver", "orders"]`, each quoted.
    pub name: &'a [String],
    /// Its output columns, which the patterns of `not_null` are matched against.
    pub columns: &'a [String],
    /// For each model a `relationship` names, the parts of the qualified name to read it
    /// whole: its candidate when the run builds it, otherwise its published version
    /// (MG-REQ-0814.4).
    pub references: &'a BTreeMap<String, Vec<String>>,
}

/// Which rows the row-level tests evaluate (MG-REQ-0814.2).
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// Every row: a model by key, or one that is not incremental.
    Full,
    /// The rows of the changed periods of a model by period.
    Changed {
        /// The `partition_by` column.
        column: String,
        /// The `step.periods` of the plan, each the half-open range `[start, end)` of the
        /// column.
        periods: Vec<(SqlValue, SqlValue)>,
    },
}

/// A parameter of the query, in the order of its `?` placeholders (MG-REQ-0812.3).
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// A literal, a bound or a changed period.
    Value(SqlValue),
    /// `$run_date`, the `DATE` of the run's start time in UTC.
    RunDate,
    /// `$run_time`, the run's start time as a `TIMESTAMP` in UTC.
    RunTime,
    /// `p` of `row_count_change`: the `row_count` of the table's entry in the manifest that
    /// the environment's pointer names, `NULL` when there is no such entry or its
    /// `row_count` is null.
    PublishedRowCount,
}

/// The one query of a table. Its one row has, for the `n`-th test from 1, the `BIGINT`
/// column `check_<n>` with its violations, then the `BIGINT` column `checked_rows`, the
/// number of rows the row-level tests read (MG-REQ-0812.1).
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
        let days = run_time.div_euclid(DAY);
        let run_date = i32::try_from(days).unwrap_or(if days < 0 { i32::MIN } else { i32::MAX });
        self.parameters
            .iter()
            .map(|parameter| match parameter {
                Parameter::Value(value) => value.clone(),
                Parameter::RunDate => SqlValue::Date(run_date),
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
    /// A `relationship` names a model that [`Relation::references`] does not hold. The
    /// project's validation refuses a model that does not exist (MG-REQ-0801.6), so this is
    /// a fault of the caller.
    MissingReference {
        /// The model.
        model: String,
    },
}

impl Told for CompileError {
    fn text(&self) -> Text {
        match self {
            Self::MissingReference { model } => text!("quality-missing-reference", model),
        }
    }
}

displayed!(CompileError);

/// Compiles `tests` on `relation` into one query that reads it once, or returns `None`
/// when there is no test.
///
/// # Errors
///
/// Fails with [`CompileError::MissingReference`] when a `relationship` names a model that
/// `relation.references` does not hold.
pub fn compile(
    relation: &Relation<'_>,
    tests: &[Test],
    scope: &Scope,
) -> Result<Option<QualityQuery>, CompileError> {
    if tests.is_empty() {
        return Ok(None);
    }
    let mut measures = Measures::new(relation.columns, relation.references);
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
    select.push(sql!(
        "count(*) FILTER (WHERE t.__mergus_changed) AS \"checked_rows\""
    ));
    columns.push("checked_rows".to_owned());
    let mut parameters = std::mem::take(&mut measures.parameters);
    let (changed, periods) = changed(scope);
    parameters.extend(periods);
    let sql = sql!(
        "SELECT {select}{from}",
        select = SqlText::join(select, &sql!(", ")),
        from = source(relation, &changed, &measures)
    );
    Ok(Some(QualityQuery {
        sql,
        parameters,
        columns,
    }))
}

/// The rows the tests read: ` FROM (<relation> with the flag `changed` and the windows of
/// `measures`) AS t`, then the joins of `measures`.
fn source(relation: &Relation<'_>, changed: &SqlText, measures: &Measures<'_>) -> SqlText {
    let mut sql = sql!(" FROM (SELECT *, {changed} AS __mergus_changed", changed);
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

/// The condition of a changed row, and its parameters.
fn changed(scope: &Scope) -> (SqlText, Vec<Parameter>) {
    match scope {
        Scope::Full => (sql!("true"), Vec::new()),
        Scope::Changed { periods, .. } if periods.is_empty() => (sql!("false"), Vec::new()),
        Scope::Changed { column, periods } => {
            let column = quote_identifier(column);
            let ranges = periods
                .iter()
                .map(|_| sql!("({column} >= ? AND {column} < ?)", column));
            let ranges = SqlText::join(ranges, &sql!(" OR "));
            let parameters = periods
                .iter()
                .flat_map(|(start, end)| [start.clone(), end.clone()])
                .map(Parameter::Value)
                .collect();
            (sql!("({ranges})", ranges), parameters)
        }
    }
}
