//! The failures of writing raw.

use arrow::error::ArrowError;
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::store_code;
use mergus_contracts::{Text, Told, displayed, text};
use mergus_ports::PortError;

/// Why raw could not be opened or written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RawError {
    /// A load returned the same key twice (MG-REQ-0518.3).
    RepeatedKey {
        /// The source.
        source_name: String,
        /// The declared table.
        table: String,
        /// The repeated key, as `column = value`, one pair per key column.
        key: String,
    },
    /// The reference of the connection of a catalog in PostgreSQL, given, is not one.
    MissingConnection(String),
    /// The rows of a load do not fit its schema or its raw tables.
    Rows {
        /// The declared table.
        table: String,
        /// What Arrow reported.
        error: ArrowError,
    },
    /// The storage adapter failed.
    Storage(#[from] AdapterError),
    /// The marks of the loads, `mergus.loads`, could not be written or read (MG-REQ-0542).
    Registry(AdapterError),
    /// What the loads keep until it is in the store could not be deleted (MG-REQ-0469.4).
    Kept(PortError),
}

impl RawError {
    /// Returns the `MG-####` code of the error (MG-REQ-0008). A failure of the load
    /// registry, which cannot record itself, has that of the port error that caused it, or
    /// `None` when there is none (MG-REQ-0153).
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::RepeatedKey { .. } => Some("MG-0504"),
            Self::Rows { .. } => Some("MG-0505"),
            // MG-REQ-0145: a write refused because it holds a secret value is an internal
            // error.
            Self::Storage(error) | Self::Registry(error) if crate::leak::is_leak(error) => {
                Some("MG-1304")
            }
            Self::Storage(error) => Some(store_code(error).unwrap_or("MG-0506")),
            Self::MissingConnection(_) => Some("MG-0507"),
            Self::Registry(error) => port_code(error),
            Self::Kept(error) => error.code(),
        }
    }
}

impl Told for RawError {
    fn text(&self) -> Text {
        match self {
            Self::RepeatedKey {
                source_name,
                table,
                key,
            } => text!("load-repeated-key", table, source_name, key),
            Self::MissingConnection(secret) => text!("load-missing-connection", secret),
            Self::Rows { table, error } => text!("load-rows", table, error = error.to_string()),
            Self::Storage(error) => text!("load-storage", error),
            Self::Registry(error) => text!("load-registry", error),
            Self::Kept(error) => text!("load-parts", error = error.text::<Text, _>()),
        }
    }
}

displayed!(RawError);

/// The code of the port error that caused `error`, when one with a code did.
fn port_code(error: &AdapterError) -> Option<&'static str> {
    error.cause::<PortError>()?.code()
}

#[cfg(test)]
mod tests {
    use mergus_adapter::AdapterError;
    use mergus_contracts::Text;
    use mergus_ports::{Message, Operation, Place, PortError, PortName};

    use super::RawError;

    #[test]
    fn mg_req_0153_a_registry_failure_has_the_code_of_its_port_error() {
        let code = |cause: PortError| {
            let cause = AdapterError::storage(Text::verbatim("mergus.loads"), cause);
            RawError::Registry(cause).code()
        };
        let place = Place::new(PortName::FileSystem, Operation::Open, "catalog.sqlite");
        assert_eq!(code(PortError::NotFound(place)), Some("MG-0108"));
        assert_eq!(code(PortError::Failed(Message::said("closed"))), None);
    }
}
