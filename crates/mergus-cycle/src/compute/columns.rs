//! The columns of the results a segment reads and writes, or the diagnostic of one it cannot
//! hold exactly (MG-REQ-0604).

use std::fmt::Display;

use arrow::datatypes::{Schema, SchemaRef};
use mergus_contracts::Diagnostic;
use mergus_engine_duckdb::column_type;
use mergus_ports::ResultColumn;

use super::Found;
use super::arrow_types::schema;
use crate::Stop;

/// The code of a column type a segment cannot hold exactly (MG-REQ-0604).
const UNREPRESENTABLE: &str = "MG-0101";

/// The model `name`, as a diagnostic names it.
pub(super) fn of_model(name: &str) -> String {
    format!("model `{name}`")
}

/// The schema of the columns `found` of `owner`.
///
/// # Errors
///
/// Stops with the diagnostic of the first column no segment carries.
pub(super) fn carried(owner: &str, found: &[ResultColumn]) -> Result<SchemaRef, Stop> {
    schema(found).map_err(|(column, data_type)| uncarried(owner, &column, &data_type))
}

/// The schema of the model `name`, a `.py` step planned or a `.sql` step described.
///
/// # Errors
///
/// Stops as [`carried`] does.
pub(super) fn input_schema(name: &str, (columns, schemas): Found<'_>) -> Result<SchemaRef, Stop> {
    if let Some(found) = schemas.get(name) {
        return Ok(found.clone());
    }
    let found = columns.get(name).map(Vec::as_slice).unwrap_or_default();
    carried(&of_model(name), found)
}

/// The columns of `schema`, the stored result of the Polars model `name`, as DuckDB holds them.
///
/// # Errors
///
/// Stops as [`carried`] does.
pub(super) fn columns_of(name: &str, schema: &Schema) -> Result<Vec<ResultColumn>, Stop> {
    let columns = schema.fields().iter().map(|field| {
        let data_type = field.data_type();
        let held = column_type(data_type)
            .map_err(|_| uncarried(&of_model(name), field.name(), data_type))?;
        Ok(ResultColumn {
            name: field.name().clone(),
            data_type: held.into(),
        })
    });
    columns.collect()
}

/// The diagnostic of the column `column` of `owner`, of a type a segment cannot hold exactly.
fn uncarried(owner: &str, column: &str, data_type: &dyn Display) -> Stop {
    let message =
        format!("{owner}: column `{column}` has type `{data_type}`, which a run cannot carry");
    Diagnostic::of_code(UNREPRESENTABLE, message).into()
}
