//! The check of a `source` trigger on a database source (MG-REQ-0733.4): whether the largest
//! value of the `incremental` column of a table, asked of the source through its protected
//! session (MG-REQ-0429), is greater than the table's last `watermark_after`.

use arrow::array::{Array, AsArray};
use mergus_ports::{PortError, SqlValue, quote_identifier};

use crate::engine::AttachedSource;
use crate::table::DeclaredTable;

/// Whether `table` of `attached` has a value of its `incremental` column greater than
/// `watermark`, the text of its last `watermark_after`; without a watermark, whether it has
/// any value. A table without `incremental` has none.
///
/// # Errors
///
/// Fails with the [`PortError`] of the query.
pub fn has_newer(
    attached: &mut AttachedSource,
    table: &DeclaredTable,
    watermark: Option<&str>,
) -> Result<bool, PortError> {
    let Some(column) = &table.incremental else {
        return Ok(false);
    };
    let from = format!(
        "{}.{}",
        quote_identifier(&attached.alias),
        quote_identifier(&table.name)
    );
    let largest = format!("max({})", quote_identifier(column));
    // The watermark is a bound parameter.
    let (sql, params) = match watermark {
        Some(watermark) => (
            // sql: identifiers quoted by quote_identifier
            format!("SELECT coalesce({largest} > ?, false) FROM {from}"),
            vec![SqlValue::Text(watermark.to_owned())],
        ),
        None => (
            // sql: identifiers quoted by quote_identifier
            format!("SELECT {largest} IS NOT NULL FROM {from}"),
            Vec::new(),
        ),
    };
    let batches = attached.connection.query_arrow(&sql, &params)?;
    Ok(batches.iter().any(|batch| {
        batch
            .columns()
            .first()
            .and_then(|column| column.as_boolean_opt())
            .is_some_and(|values| !values.is_empty() && values.is_valid(0) && values.value(0))
    }))
}
