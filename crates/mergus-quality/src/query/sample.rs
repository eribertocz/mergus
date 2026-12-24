//! The sample of the rows that fail a test, which the ops zone stores (MG-REQ-0815).

use mergus_ports::{SqlText, SqlValue, quote_identifier, sql};

use super::measure::{Measures, column_of};
use super::{CompileError, Parameter, QualityQuery, Relation, Scope, changed, source};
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
    let select = relation.columns.iter().map(|column| {
        sql!(
            "CAST({value} AS VARCHAR) AS {name}",
            value = column_of(column),
            name = quote_identifier(column)
        )
    });
    let order = key.iter().chain(relation.columns);
    let sql = sql!(
        "SELECT {select}{from} WHERE t.__mergus_changed AND ({violation}) ORDER BY {order} LIMIT ?",
        select = SqlText::join(select, &sql!(", ")),
        from = source(relation, &changed, &measures),
        violation,
        order = SqlText::join(order.map(|column| column_of(column)), &sql!(", "))
    );
    Ok(Some(QualityQuery {
        sql,
        parameters,
        columns: relation.columns.to_vec(),
    }))
}
