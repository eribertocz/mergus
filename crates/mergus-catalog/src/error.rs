//! The errors of the catalog store.

use mergus_ports::PortError;

/// Why the catalog store could not read or write a document. Its user-facing code comes
/// with the publication that reports it.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CatalogError {
    /// A document or manifest is already stored under this identifier; it is never
    /// overwritten (MG-REQ-0245).
    #[error("the catalog document `{key}` already exists and is never overwritten")]
    AlreadyExists {
        /// Its path or key.
        key: String,
    },
    /// No document or manifest is stored under this identifier.
    #[error("the catalog document `{key}` does not exist")]
    NotFound {
        /// Its path or key.
        key: String,
    },
    /// The file system or the object store failed.
    #[error("the catalog document `{key}` cannot be read or written: {source}")]
    Port {
        /// Its path or key.
        key: String,
        /// The error of the port.
        source: PortError,
    },
}

impl CatalogError {
    /// The error of a port call on `key`: [`CatalogError::NotFound`] when the port did not
    /// find it, [`CatalogError::Port`] otherwise.
    pub(crate) fn port(key: &str, source: PortError) -> Self {
        match source {
            PortError::NotFound(_) => Self::NotFound {
                key: key.to_owned(),
            },
            source => Self::Port {
                key: key.to_owned(),
                source,
            },
        }
    }
}
