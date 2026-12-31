//! The failures of the DuckLake adapter, carried by [`AdapterError::Storage`].

use arrow::datatypes::DataType;
use mergus_adapter::{AdapterError, VersionRef, WriteMode};
use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

/// Why the DuckLake storage failed. Returned inside [`AdapterError::Storage`].
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum DuckLakeError {
    /// The `Database` port failed.
    Port(#[from] PortError),
    /// The write mode is not one the adapter declares.
    UnsupportedMode(WriteMode),
    /// A column has an Arrow type the adapter does not store.
    UnsupportedType {
        /// The column.
        column: String,
        /// Its Arrow type.
        data_type: DataType,
    },
    /// The version is not a snapshot of the catalog.
    UnknownVersion(VersionRef),
    /// Another publication of the environment was committed since this one began.
    Overtaken,
    /// DuckDB answered a query with rows of an unexpected shape.
    UnexpectedRows(String),
}

impl Told for DuckLakeError {
    fn text(&self) -> Text {
        match self {
            Self::Port(error) => text!("adapter-ducklake-port", error = error.text::<Text, _>()),
            Self::UnsupportedMode(detail) => text!(
                "adapter-ducklake-unsupported-mode",
                detail = detail.to_string()
            ),
            Self::UnsupportedType { column, data_type } => text!(
                "adapter-ducklake-unsupported-type",
                column,
                data_type = data_type.to_string()
            ),
            Self::UnknownVersion(detail) => {
                text!("adapter-ducklake-unknown-version", value = detail.as_str())
            }
            Self::Overtaken => text!("adapter-ducklake-overtaken"),
            Self::UnexpectedRows(detail) => text!("adapter-ducklake-unexpected-rows", detail),
        }
    }
}

displayed!(DuckLakeError);

impl From<DuckLakeError> for AdapterError {
    fn from(error: DuckLakeError) -> Self {
        Self::storage(error.text(), error)
    }
}

/// Converts a port failure into an [`AdapterError`].
pub(crate) fn port(error: PortError) -> AdapterError {
    DuckLakeError::Port(error).into()
}
