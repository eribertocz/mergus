//! Attaching what a segment reads in place, and why it cannot be.

use std::path::Path;

use mergus_contracts::{Text, text};
use mergus_ports::{DatabaseConnection, PortError, SqlValue, message, quote_identifier, sql};

use super::Segment;
use crate::EngineError;

/// Attaches each source `segment` reads in place read-only (MG-REQ-0517.1). A source that cannot be attached is
/// named, with the kind of the failure only: DuckDB's text can hold its connection.
pub(super) fn attach_in_place(
    session: &mut dyn DatabaseConnection,
    segment: &Segment,
) -> Result<(), EngineError> {
    for (alias, path, name) in &segment.duckdb_files {
        attach_file(session, alias, path).map_err(|error| match error {
            PortError::Cancelled => EngineError::Cancelled,
            _ => EngineError::DuckDbFileNotAttached {
                name: name.clone(),
                reason: reason(&error),
            },
        })?;
    }
    for (source, name) in &segment.postgres {
        session
            .attach_postgres(source)
            .map_err(|error| match error {
                PortError::SessionParameterSet { .. } | PortError::Cancelled => error.into(),
                _ => EngineError::PostgresNotAttached {
                    name: name.clone(),
                    reason: reason(&error),
                },
            })?;
    }
    Ok(())
}

/// Attaches the DuckDB file at `path` read-only as `alias`, whatever its file name.
pub(crate) fn attach_file(
    session: &mut dyn DatabaseConnection,
    alias: &str,
    path: &Path,
) -> Result<(), PortError> {
    let path = path.to_str().ok_or_else(|| {
        PortError::Failed(message!(
            "engine-duckdb-file-not-unicode",
            path = path.display()
        ))
    })?;
    let attach = sql!(
        "ATTACH ? AS {alias} (READ_ONLY)",
        alias = quote_identifier(alias)
    );
    session
        .execute(&attach, &[SqlValue::Text(path.to_owned())])
        .map(|_| ())
}

/// Why a source or a catalog cannot be attached because of `error`: its kind, never its
/// text, which can hold a connection.
pub(super) fn reason(error: &PortError) -> Text {
    match error {
        PortError::NotFound(_) => text!("engine-duckdb-not-found"),
        PortError::AccessDenied(_) => text!("engine-duckdb-access-denied"),
        PortError::ExtensionUnavailable { .. } => text!("engine-duckdb-no-extension"),
        PortError::OtherEncryption { .. } => text!("engine-duckdb-other-encryption"),
        _ => text!("engine-duckdb-connection-failed"),
    }
}

/// The failure of `what`, a catalog, which cannot be attached because of `error`.
pub(super) fn not_attached(name: Text, error: &PortError) -> EngineError {
    if let PortError::SessionParameterSet { .. } | PortError::Cancelled = error {
        return error.clone().into();
    }
    EngineError::CatalogNotAttached {
        name,
        reason: reason(error),
        code: error.kind_code(),
    }
}
