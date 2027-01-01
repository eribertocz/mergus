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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use arrow::array::RecordBatch;
    use arrow::datatypes::Schema;
    use mergus_ports::{
        DatabaseConnection, DuckLakeAccess, DuckLakeCatalog, Extension, LoadedExtension, Message,
        PortError, PostgresSource, SqlText, SqlValue, sql,
    };

    use super::attach_in_place;
    use crate::{Boundary, EngineError, Segment, Table, Transport};

    /// A session in which every statement fails.
    struct Failing(PortError);

    impl DatabaseConnection for Failing {
        fn execute(&mut self, _: &SqlText, _: &[SqlValue]) -> Result<usize, PortError> {
            Err(self.0.clone())
        }

        fn query_arrow(
            &mut self,
            _: &SqlText,
            _: &[SqlValue],
        ) -> Result<Vec<RecordBatch>, PortError> {
            Err(self.0.clone())
        }

        fn append_arrow(&mut self, _: &str, _: &RecordBatch) -> Result<(), PortError> {
            Err(self.0.clone())
        }

        fn attach_ducklake(
            &mut self,
            _: &DuckLakeCatalog,
            _: &DuckLakeAccess,
        ) -> Result<(), PortError> {
            Err(self.0.clone())
        }

        fn attach_postgres(&mut self, _: &PostgresSource) -> Result<(), PortError> {
            Err(self.0.clone())
        }

        fn load_extension(&mut self, _: Extension) -> Result<(), PortError> {
            Err(self.0.clone())
        }

        fn loaded_extensions(&self) -> Vec<LoadedExtension> {
            Vec::new()
        }
    }

    /// A cancel while a source is attached is a cancel, and a parameter that the connection sets says
    /// itself; any other failure names the source and its kind alone.
    #[test]
    fn mg_req_0517_1_why_a_source_is_not_attached() {
        let mut file = Segment::new(
            sql!("SELECT 1"),
            Table {
                name: "out".to_owned(),
                schema: Arc::new(Schema::empty()),
                boundary: Boundary {
                    path: "out.arrow".into(),
                    transport: Transport::SharedMemory,
                },
            },
        );
        let mut server = file.clone();
        file.duckdb_files
            .push(("erp".to_owned(), "erp.duckdb".into(), "`erp`".to_owned()));
        let source = PostgresSource {
            alias: "crm".to_owned(),
            connection: "host=secret".to_owned(),
            max_connections: 1,
            query_timeout: Duration::from_secs(1),
        };
        server.postgres.push((source, "`crm`".to_owned()));
        let ends = |segment: &Segment, error: PortError| {
            attach_in_place(&mut Failing(error), segment).unwrap_err()
        };
        for segment in [&file, &server] {
            let error = ends(segment, PortError::Cancelled);
            assert!(matches!(error, EngineError::Cancelled), "{error:?}");
        }
        let error = ends(&file, PortError::Failed(Message::said("host=secret")));
        assert!(
            matches!(&error, EngineError::DuckDbFileNotAttached { name, .. } if name == "`erp`"),
            "{error:?}"
        );
        let set = PortError::SessionParameterSet {
            source_name: "crm".to_owned(),
            parameter: "options".to_owned(),
        };
        let error = ends(&server, set.clone());
        assert!(
            matches!(&error, EngineError::Port(port) if *port == set),
            "{error:?}"
        );
        let error = ends(&server, PortError::Failed(Message::said("host=secret")));
        assert!(!format!("{error:?}").contains("secret"), "{error:?}");
        assert!(
            matches!(&error, EngineError::PostgresNotAttached { name, .. } if name == "`crm`"),
            "{error:?}"
        );
    }
}
