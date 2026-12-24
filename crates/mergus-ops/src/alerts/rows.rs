//! Reading the rows of a query whose every column is text.

use arrow::array::{Array, StringArray};
use mergus_ports::{SqlText, SqlValue};

use crate::error::OpsError;
use crate::store::OpsStore;

/// The rows of `sql` with `params`, each column a `VARCHAR` read as text, `None` for null.
pub(super) fn texts(
    store: &mut OpsStore,
    sql: &SqlText,
    params: &[SqlValue],
) -> Result<Vec<Vec<Option<String>>>, OpsError> {
    let batches = store
        .connection()
        .query_arrow(sql, params)
        .map_err(|source| store.failed(source))?;
    let mut rows = Vec::new();
    for batch in &batches {
        let columns: Vec<Option<&StringArray>> = batch
            .columns()
            .iter()
            .map(|column| column.as_any().downcast_ref::<StringArray>())
            .collect();
        for row in 0..batch.num_rows() {
            rows.push(
                columns
                    .iter()
                    .map(|column| {
                        column
                            .filter(|column| column.is_valid(row))
                            .map(|column| column.value(row).to_owned())
                    })
                    .collect(),
            );
        }
    }
    Ok(rows)
}

/// `text` as a bound parameter.
pub(super) fn text(text: &str) -> SqlValue {
    SqlValue::Text(text.to_owned())
}
