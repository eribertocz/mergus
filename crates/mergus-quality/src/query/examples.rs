//! The keys of the rows that fail a test, for the message of a blocked publication
//! (MG-REQ-0816).

use mergus_ports::{SqlText, quote_integer, sql};

use super::measure::{Measures, column_of};
use super::{CompileError, QualityQuery, Relation, Scope, changed, source};
use crate::Test;

/// The most example keys a failure shows.
pub const EXAMPLE_KEYS: usize = 3;

/// The columns whose values name the failing rows of a model (MG-REQ-0816.1): those of its
/// `key` option, else those of its first `unique` test; empty when it has neither.
#[must_use]
pub fn example_columns<'a>(key: &'a [String], tests: &'a [Test]) -> &'a [String] {
    if !key.is_empty() {
        return key;
    }
    tests
        .iter()
        .find_map(|test| match test {
            Test::Unique { columns } => Some(columns.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The `VARCHAR` text of the key columns `key` of a row: the value of one column, `(a, b)` for
/// more, `NULL` for a null part.
fn key_text(key: &[String]) -> SqlText {
    let texts = key.iter().map(|column| {
        let column = column_of(column);
        sql!("coalesce(CAST({column} AS VARCHAR), 'NULL')", column)
    });
    let texts = SqlText::join(texts, &sql!(" || ', ' || "));
    if key.len() == 1 {
        texts
    } else {
        sql!("'(' || {texts} || ')'", texts)
    }
}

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
    let text = key_text(key);
    let columns = key.iter().map(|column| column_of(column));
    let sql = sql!(
        "SELECT {text} AS \"key\"{from} WHERE t.__mergus_changed AND ({violation}) \
         GROUP BY {columns} ORDER BY {columns} LIMIT {limit}",
        text,
        from = source(relation, &changed, &measures),
        violation,
        columns = SqlText::join(columns, &sql!(", ")),
        limit = quote_integer(EXAMPLE_KEYS)
    );
    Ok(Some(QualityQuery {
        sql,
        parameters,
        columns: vec!["key".to_owned()],
    }))
}
