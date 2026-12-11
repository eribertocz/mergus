//! The sample of the rows that fail a test, which the ops zone stores (MG-REQ-0815).

use mergus_ports::SqlValue;

use super::measure::{Measures, column_of};
use super::{CompileError, Parameter, QualityQuery, Relation, Scope, changed, qualified, quote};
use crate::Test;

/// The number of failing rows sampled per test when `[ops]` sets none (MG-REQ-0815.1).
pub const DEFAULT_FAILING_ROWS_SAMPLE: u32 = 100;

/// The largest `failing_rows_sample` (MG-REQ-0815.1).
pub const MAX_FAILING_ROWS_SAMPLE: u32 = 10_000;

/// Compiles the query of the first `limit` rows of `relation` that fail `test` in `scope`,
/// in the order of the columns `key`, then of every column of the relation (MG-REQ-0815.3).
/// Its result has one `VARCHAR` column per column of `relation.columns`, in order, each the
/// value as DuckDB casts it to `VARCHAR`, null staying null. `None` when the test judges the
/// whole table or `limit` is 0 (MG-REQ-0815.2).
///
/// # Errors
///
/// Fails with [`CompileError::MissingReference`] when a `relationship` names a model that
/// `relation.references` does not hold.
pub fn compile_sample(
    relation: &Relation<'_>,
    test: &Test,
    scope: &Scope,
    key: &[String],
    limit: u32,
) -> Result<Option<QualityQuery>, CompileError> {
    if limit == 0 || !test.is_row_level() {
        return Ok(None);
    }
    let mut measures = Measures::new(relation.columns, relation.references);
    let violation = measures.violation(0, test)?;
    let (changed, mut parameters) = changed(scope);
    parameters.append(&mut measures.parameters);
    parameters.push(Parameter::Value(SqlValue::Integer(i64::from(limit))));
    let select: Vec<String> = relation
        .columns
        .iter()
        .map(|column| {
            format!(
                "CAST({} AS VARCHAR) AS {}",
                column_of(column),
                quote(column)
            )
        })
        .collect();
    let order: Vec<String> = key
        .iter()
        .chain(relation.columns)
        .map(|column| column_of(column))
        .collect();
    let mut sql = String::from("SELECT ");
    sql.push_str(&select.join(", "));
    sql.push_str(&source(relation, &changed, &measures));
    for part in [
        " WHERE t.__mergus_changed AND (",
        &violation,
        ") ORDER BY ",
        &order.join(", "),
        " LIMIT ?",
    ] {
        sql.push_str(part);
    }
    Ok(Some(QualityQuery {
        sql,
        parameters,
        columns: relation.columns.to_vec(),
    }))
}

/// The rows a sample reads: ` FROM (<relation> with the changed flag and the windows of
/// `measures`) AS t`, then the joins of `measures`.
fn source(relation: &Relation<'_>, changed: &str, measures: &Measures<'_>) -> String {
    let mut sql = String::from(" FROM (SELECT *, ");
    sql.push_str(changed);
    sql.push_str(" AS __mergus_changed");
    for window in &measures.windows {
        sql.push_str(", ");
        sql.push_str(window);
    }
    sql.push_str(" FROM ");
    sql.push_str(&qualified(relation.name));
    sql.push_str(") AS t");
    for join in &measures.joins {
        sql.push(' ');
        sql.push_str(join);
    }
    sql
}
