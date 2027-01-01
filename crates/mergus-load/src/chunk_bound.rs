//! The bound of an incremental load (MG-REQ-0465): the largest value its source held in the
//! incremental column when the load began, which is the watermark the load leaves. It is written
//! before the first part of the load, so that a load that goes on after an interruption still
//! ends with it.

use arrow::array::AsArray;
use mergus_ports::{PortError, message, quote_identifier, quote_qualified, sql};
use mergus_source::{AttachedSource, DeclaredTable, ExtractError};

/// The largest non-NULL value of the incremental column `table` has in `attached`, in the text
/// DuckDB gives for `CAST(value AS VARCHAR)` (MG-REQ-0413); `None` without a value, or for a
/// table without `incremental` (MG-REQ-0465.1).
pub(crate) fn largest(
    attached: &mut AttachedSource,
    table: &DeclaredTable,
) -> Result<Option<String>, ExtractError> {
    let Some(column) = &table.incremental else {
        return Ok(None);
    };
    let sql = sql!(
        "SELECT CAST(max({column}) AS VARCHAR) FROM {from}",
        column = quote_identifier(column),
        from = quote_qualified(&[&attached.alias, &table.name])
    );
    let rows = attached.connection.query_arrow(&sql, &[])?;
    let text = rows
        .first()
        .and_then(|batch| batch.columns().first())
        .and_then(|column| column.as_string_opt::<i32>())
        .ok_or_else(|| PortError::Failed(message!("load-no-duckdb-text", column)))?;
    Ok(text.iter().next().flatten().map(str::to_owned))
}
