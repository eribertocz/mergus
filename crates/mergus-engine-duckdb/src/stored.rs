//! A step's result under the names its declared schema gives, when DuckDB cannot tell two of
//! its names apart (MG-REQ-0639): DuckDB does not tell `Nombre` from `nombre`, so the columns
//! of such a result are taken in output order and stored under the declared names, which
//! number the later ones.

use mergus_contracts::Text;
use mergus_ports::SqlText;
use std::collections::BTreeSet;
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema};
use arrow::record_batch::RecordBatch;

use crate::EngineError;
use crate::exact::{duckdb_type, unrepresentable};

/// The DuckDB type of the column that holds every value of `data_type` exactly, which is what a
/// result carried from one segment to another needs (MG-REQ-0604).
///
/// # Errors
///
/// Fails with why DuckDB has none.
pub fn column_type(data_type: &DataType) -> Result<SqlText, Text> {
    duckdb_type(data_type)
}

/// The declared names of `schema`, in order, when `names`, the columns of a result in output
/// order, hold two names equal letter case aside and are as many as the declared columns;
/// `None` otherwise, when each column keeps its name.
pub(crate) fn declared_names(names: &[&str], schema: &Schema) -> Option<Vec<String>> {
    let mut seen = BTreeSet::new();
    let clashing = !names.iter().all(|name| seen.insert(name.to_lowercase()));
    (clashing && names.len() == schema.fields().len()).then(|| {
        schema
            .fields()
            .iter()
            .map(|field| field.name().clone())
            .collect()
    })
}

/// `batch`, a batch of the result of `table`, with its columns named as `schema` declares
/// them when [`declared_names`] gives names; else `batch` itself.
///
/// # Errors
///
/// Fails with [`EngineError::Unrepresentable`] when the renamed batch cannot be built.
pub(crate) fn stored_batch(
    table: &str,
    batch: RecordBatch,
    schema: &Schema,
) -> Result<RecordBatch, EngineError> {
    let found = batch.schema();
    let names: Vec<&str> = found
        .fields()
        .iter()
        .map(|field| field.name().as_str())
        .collect();
    let Some(declared) = declared_names(&names, schema) else {
        return Ok(batch);
    };
    let fields: Vec<Field> = found
        .fields()
        .iter()
        .zip(declared)
        .map(|(field, name)| field.as_ref().clone().with_name(name))
        .collect();
    RecordBatch::try_new(Arc::new(Schema::new(fields)), batch.columns().to_vec())
        .map_err(|error| unrepresentable(table, "", Text::verbatim(error.to_string())))
}
