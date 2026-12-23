//! The columns of a query result, and the DuckDB types Mergus writes into DDL
//! (MG-REQ-0604).

use crate::types;

/// A column of the result of a query, as DuckDB types it (MG-REQ-0604).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultColumn {
    /// The name of the column.
    pub name: String,
    /// The DuckDB type of the column, as DuckDB writes it, such as `DECIMAL(18,3)`.
    pub data_type: String,
}

/// Returns whether `data_type` is a DuckDB scalar column type as `DESCRIBE` writes it (such
/// as `BIGINT` or `TIMESTAMP WITH TIME ZONE`), or `DECIMAL(<p>,<s>)`.
#[must_use]
pub fn is_column_type(data_type: &str) -> bool {
    types::is_scalar(data_type)
}
