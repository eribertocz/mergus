//! The failures of writing raw.

use arrow::error::ArrowError;
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::Zone;
use mergus_ports::PortError;

/// Why raw could not be opened or written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RawError {
    /// A `local` or `shared` catalog of raw or ops lies inside the project root
    /// (MG-REQ-0515.2).
    #[error(
        "the {zone} catalog `{path}` lies inside the project folder; it holds the encryption \
         keys of {zone}, so place it in a directory outside the project, such as `{suggestion}`"
    )]
    CatalogInsideProject {
        /// The zone of the catalog.
        zone: Zone,
        /// The path of the catalog, as written.
        path: String,
        /// A path outside the project the catalog could take.
        suggestion: String,
    },
    /// The catalog of raw or ops exists and is not encrypted (MG-REQ-0515.3).
    #[error(
        "the {zone} catalog `{catalog}` is not encrypted; Mergus never writes {zone} unencrypted"
    )]
    UnencryptedCatalog {
        /// The zone of the catalog.
        zone: Zone,
        /// The catalog: its file, or the secret reference of its connection.
        catalog: String,
    },
    /// A load returned the same key twice (MG-REQ-0518.3).
    #[error(
        "table `{table}` of source `{source_name}` returned the key `{key}` twice; nothing was \
         written to raw"
    )]
    RepeatedKey {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The repeated key, as `column = value`, one pair per key column.
        key: String,
    },
    /// A `cloud` catalog of raw or ops was opened without the value of its secret.
    #[error("the {zone} catalog `{secret}` was opened without the value of its secret")]
    MissingConnection {
        /// The zone of the catalog.
        zone: Zone,
        /// The secret reference of the catalog's connection.
        secret: String,
    },
    /// The PostgreSQL connection of a `cloud` catalog is not local and does not verify TLS
    /// (MG-REQ-1052.1). The error shows it without its password.
    #[error("the {zone} catalog `{secret}` cannot be attached: {error}")]
    UnverifiedTls {
        /// The zone of the catalog.
        zone: Zone,
        /// The secret reference of the catalog's connection.
        secret: String,
        /// The port's refusal.
        error: PortError,
    },
    /// The rows of a load do not fit its schema or its raw tables.
    #[error("the rows of table `{table}` cannot be written to raw: {error}")]
    Rows {
        /// The declared table.
        table: String,
        /// What Arrow reported.
        error: ArrowError,
    },
    /// The storage adapter failed.
    #[error("raw storage failed: {0}")]
    Storage(#[from] AdapterError),
    /// The load registry `ops.loads` could not be written or read (MG-REQ-0514).
    #[error("the load registry `ops.loads` failed: {0}")]
    Registry(AdapterError),
}

impl RawError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008). A failure of the load
    /// registry, which cannot record itself, has that of the port error that caused it, or
    /// `None` when there is none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::CatalogInsideProject { .. } => Some("MG-0502"),
            Self::UnencryptedCatalog { .. } => Some("MG-0503"),
            Self::RepeatedKey { .. } => Some("MG-0504"),
            Self::Rows { .. } => Some("MG-0505"),
            // MG-REQ-0145: a write refused because it holds a secret value is an internal
            // error.
            Self::Storage(error) | Self::Registry(error) if crate::leak::is_leak(error) => {
                Some("MG-1304")
            }
            Self::Storage(_) => Some("MG-0506"),
            Self::MissingConnection { .. } => Some("MG-0507"),
            Self::UnverifiedTls { .. } => Some("MG-1013"),
            Self::Registry(error) => port_code(error),
        }
    }
}

/// The code of the port error that caused `error`, when one with a code did.
fn port_code(error: &AdapterError) -> Option<&'static str> {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(port) = error.downcast_ref::<PortError>() {
            return port.code();
        }
        cause = error.source();
    }
    None
}
