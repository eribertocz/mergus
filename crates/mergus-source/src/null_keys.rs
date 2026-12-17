//! The count of the rows of a keyed table with a NULL in a key column, taken before the
//! first chunk, since keyset chunks never reach them (MG-REQ-0417.1).

use arrow::record_batch::RecordBatch;
use mergus_ports::{PortError, SqlValue};

use crate::engine::AttachedSource;
use crate::incremental_error::ExtractError;
use crate::read::{quote_identifier, value_at};
use crate::table::DeclaredTable;

/// Counts the rows of `table` of the source `source_name` in which any key column is NULL,
/// and fails when there is one. A table without `key` counts nothing.
///
/// # Errors
///
/// - [`ExtractError::NullKeys`] when the count is not zero;
/// - [`ExtractError::Port`] when the statement fails or returns no count.
pub(crate) fn refuse_null_keys(
    attached: &mut AttachedSource,
    source_name: &str,
    table: &DeclaredTable,
) -> Result<(), ExtractError> {
    if table.key.is_empty() {
        return Ok(());
    }
    let condition = table
        .key
        .iter()
        .map(|column| format!("{} IS NULL", quote_identifier(column)))
        .collect::<Vec<_>>()
        .join(" OR ");
    let alias = quote_identifier(&attached.alias);
    let name = quote_identifier(&table.name);
    // sql: identifiers quoted by quote_identifier
    let sql = format!("SELECT count(*) FROM {alias}.{name} WHERE {condition}");
    let batches = attached.connection.query_arrow(&sql, &[])?;
    let count = first_count(&batches)?;
    if count == 0 {
        return Ok(());
    }
    Err(ExtractError::NullKeys {
        source_name: source_name.to_owned(),
        table: table.name.clone(),
        key: table.key.clone(),
        count,
    })
}

/// The count in the first column of the first row of `batches`.
fn first_count(batches: &[RecordBatch]) -> Result<u64, PortError> {
    let missing = || PortError::Failed("the count of NULL keys returned no row".to_owned());
    let batch = batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .ok_or_else(missing)?;
    match value_at(batch.column(0).as_ref(), 0)? {
        SqlValue::Integer(count) => u64::try_from(count).map_err(|_| missing()),
        _ => Err(missing()),
    }
}
