//! All the tests of a table compiled into one query that reads it once (MG-REQ-0812), on
//! the changed periods of an incremental model (MG-REQ-0814).

mod measure;

use mergus_ports::SqlValue;

use crate::Test;
use measure::Measures;

/// The table the tests read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Relation<'a> {
    /// The parts of its qualified name, such as `["silver", "orders"]`, each quoted.
    pub name: &'a [String],
    /// Its columns, which the patterns of `not_null` are matched against.
    pub columns: &'a [String],
}

/// Which rows the row-level tests evaluate.
#[derive(Clone, Debug, PartialEq)]
pub enum Scope {
    /// Every row: a full refresh.
    Full,
    /// The rows of the changed periods of an incremental model (MG-REQ-0814).
    Changed {
        /// The partition column.
        column: String,
        /// The changed periods, each the half-open range `[start, end)` of the column.
        periods: Vec<(SqlValue, SqlValue)>,
    },
}

/// A parameter of the query, in the order of its `?` placeholders.
#[derive(Clone, Debug, PartialEq)]
pub enum Parameter {
    /// A value of a test or of a period.
    Value(SqlValue),
    /// The run parameter `$run_date`, a `DATE`.
    RunDate,
    /// The row count of the previous publication, `NULL` when there is none.
    PreviousRowCount,
}

/// The one query of a table: one row with, for each test in order, the `BIGINT` number of
/// its violations in the column `check_<n>`, `n` from 1.
#[derive(Clone, Debug, PartialEq)]
pub struct QualityQuery {
    /// The SQL text. Values are never written into it (MG-REQ-0007).
    pub sql: String,
    /// The parameters, in the order of the placeholders of [`QualityQuery::sql`].
    pub parameters: Vec<Parameter>,
    /// The names of the result columns, one per test.
    pub columns: Vec<String>,
}

impl QualityQuery {
    /// Returns the values to bind with [`QualityQuery::sql`], `run_date` in days since
    /// 1970-01-01.
    #[must_use]
    pub fn bind(&self, run_date: i32, previous_rows: Option<i64>) -> Vec<SqlValue> {
        self.parameters
            .iter()
            .map(|parameter| match parameter {
                Parameter::Value(value) => value.clone(),
                Parameter::RunDate => SqlValue::Date(run_date),
                Parameter::PreviousRowCount => {
                    previous_rows.map_or(SqlValue::Null, SqlValue::Integer)
                }
            })
            .collect()
    }
}

/// Compiles `tests` on `relation` into one query that reads it once, or returns `None`
/// when there is no test.
#[must_use]
pub fn compile(relation: &Relation<'_>, tests: &[Test], scope: &Scope) -> Option<QualityQuery> {
    if tests.is_empty() {
        return None;
    }
    let mut measures = Measures::new(relation.columns);
    let mut select = Vec::new();
    let mut columns = Vec::new();
    for (index, test) in tests.iter().enumerate() {
        let column = format!("check_{}", index + 1);
        select.push(format!(
            "{} AS {}",
            measures.measure(index, test),
            quote(&column)
        ));
        columns.push(column);
    }
    let mut parameters = measures.parameters;
    let (changed, periods) = changed(scope);
    parameters.extend(periods);
    let name: Vec<String> = relation.name.iter().map(|part| quote(part)).collect();
    let mut sql = String::from("SELECT ");
    sql.push_str(&select.join(", "));
    sql.push_str(" FROM (SELECT *, ");
    sql.push_str(&changed);
    sql.push_str(" AS __mergus_changed");
    for window in &measures.windows {
        sql.push_str(", ");
        sql.push_str(window);
    }
    sql.push_str(" FROM ");
    sql.push_str(&name.join("."));
    sql.push_str(") AS t");
    for join in &measures.joins {
        sql.push(' ');
        sql.push_str(join);
    }
    Some(QualityQuery {
        sql,
        parameters,
        columns,
    })
}

/// The condition of a changed row, and its parameters.
fn changed(scope: &Scope) -> (String, Vec<Parameter>) {
    match scope {
        Scope::Full => ("true".to_owned(), Vec::new()),
        Scope::Changed { periods, .. } if periods.is_empty() => ("false".to_owned(), Vec::new()),
        Scope::Changed { column, periods } => {
            let column = quote(column);
            let ranges: Vec<String> = periods
                .iter()
                .map(|_| format!("({column} >= ? AND {column} < ?)"))
                .collect();
            let parameters = periods
                .iter()
                .flat_map(|(start, end)| [start.clone(), end.clone()])
                .map(Parameter::Value)
                .collect();
            (format!("({})", ranges.join(" OR ")), parameters)
        }
    }
}

/// Quotes `identifier` for DuckDB: in double quotes, with each double quote doubled.
pub(crate) fn quote(identifier: &str) -> String {
    let mut quoted = String::from("\"");
    quoted.push_str(&identifier.replace('"', "\"\""));
    quoted.push('"');
    quoted
}
