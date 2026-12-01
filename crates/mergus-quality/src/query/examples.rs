//! The keys of the rows that fail a test, for the message of a blocked publication
//! (MG-REQ-0816).

use super::measure::{Measures, column_of};
use super::{CompileError, QualityQuery, Relation, Scope, changed, qualified};
use crate::Test;

/// The most example keys a failure shows.
pub const EXAMPLE_KEYS: usize = 3;

/// Compiles the query of up to [`EXAMPLE_KEYS`] distinct keys of the rows of `relation`
/// that fail the row-level `test` in `scope`, in the order of the key. Its one `VARCHAR`
/// column `key` is the value of a one-column key, or `(a, b)` for more, `NULL` for a null
/// part. `None` when `key` is empty or the test is not row-level.
///
/// # Errors
///
/// Fails with [`CompileError::MissingReference`] when a `relationship` names a model that
/// `relation.references` does not hold.
pub fn compile_examples(
    relation: &Relation<'_>,
    test: &Test,
    scope: &Scope,
    key: &[String],
) -> Result<Option<QualityQuery>, CompileError> {
    if key.is_empty() || !test.is_row_level() {
        return Ok(None);
    }
    let mut measures = Measures::new(relation.columns, relation.references);
    let violation = measures.violation(0, test)?;
    let (changed, mut parameters) = changed(scope);
    parameters.append(&mut measures.parameters);
    let columns: Vec<String> = key.iter().map(|column| column_of(column)).collect();
    let texts: Vec<String> = columns
        .iter()
        .map(|column| format!("coalesce(CAST({column} AS VARCHAR), 'NULL')"))
        .collect();
    let text = match texts.as_slice() {
        [one] => one.clone(),
        many => format!("'(' || {} || ')'", many.join(" || ', ' || ")),
    };
    let columns = columns.join(", ");
    let mut sql = format!("SELECT {text} AS \"key\" FROM (SELECT *, {changed} AS __mergus_changed");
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
    sql.push_str(&format!(
        " WHERE t.__mergus_changed AND ({violation}) GROUP BY {columns} ORDER BY {columns} \
         LIMIT {EXAMPLE_KEYS}"
    ));
    Ok(Some(QualityQuery {
        sql,
        parameters,
        columns: vec!["key".to_owned()],
    }))
}
