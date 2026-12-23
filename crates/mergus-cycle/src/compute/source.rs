//! Source care in the binary: attaches a database source through its replica when it has
//! one (MG-REQ-0426), so that `doctor --source` can check its indexes (MG-REQ-0431) and
//! `plan` can show what reading it costs (MG-REQ-0432).

use std::path::Path;

use mergus_contracts::Diagnostic;
use mergus_ports::Database;
use mergus_project::Source;
use mergus_security::{ExposeSecret, Reference};
use mergus_source::{
    AttachedSource, ConnectError, InspectError, SourceCare, attach_duckdb_file, attach_postgres,
};

use crate::{CyclePorts, secret_diagnostic};

/// The `engine` of a database source that is a DuckDB file.
const DUCKDB: &str = "duckdb";

/// The `engine` of a PostgreSQL source.
const POSTGRESQL: &str = "postgresql";

/// Attaches the database source `source` of the project at `root` read-only to `database`: PostgreSQL
/// with the value of [`SourceCare::extraction_reference`] and the budget of `care`, a
/// DuckDB file at its `location`. Returns `Ok(None)` for a source that is not a database
/// read by DuckDB.
///
/// # Errors
///
/// Fails with the diagnostic of a secret that does not resolve, of an engine that differs
/// from the declared one, or of a source that cannot be reached.
pub fn attach_source(
    ports: &CyclePorts<'_>,
    database: Option<&dyn Database>,
    (root, source, care): (&Path, &Source, &SourceCare),
) -> Result<Option<AttachedSource>, Box<Diagnostic>> {
    let text = |key: &str| source.file.value.get(key).and_then(|value| value.as_str());
    if text("kind") != Some("database") {
        return Ok(None);
    }
    let engine = text("engine");
    if engine != Some(POSTGRESQL) && engine != Some(DUCKDB) {
        return Ok(None);
    }
    let Some(database) = database else {
        let error = InspectError::Unreachable {
            source_name: source.name.clone(),
            detail: "no DuckDB is available: there is no user cache directory for its extensions"
                .to_owned(),
        };
        return Err(Box::new(Diagnostic::of_code(
            error.code(),
            error.to_string(),
        )));
    };
    let attached = if engine == Some(DUCKDB) {
        let Some(location) = text("location") else {
            return Ok(None);
        };
        attach_duckdb_file(database, &source.name, &root.join(location))
    } else {
        let Some(reference) = care.extraction_reference().and_then(Reference::parse) else {
            return Ok(None);
        };
        let value = ports
            .secrets(root)
            .resolve(&reference, extraction_key(care))
            .map_err(|error| Box::new(secret_diagnostic(&error)))?;
        let postgres = care.postgres_source(&source.name, value.expose_secret().to_owned());
        attach_postgres(database, &source.name, &postgres)
    };
    attached
        .map(Some)
        .map_err(|error| Box::new(of_connect(&source.name, &error)))
}

/// The key that holds [`SourceCare::extraction_reference`] of `care`.
pub(super) fn extraction_key(care: &SourceCare) -> &'static str {
    if care.replica.is_some() {
        "replica"
    } else {
        "connection"
    }
}

/// The diagnostic of a source that could not be attached: `MG-0404` for another engine, the
/// port's own code when it has one, such as `MG-1013` for a connection that does not verify
/// TLS (MG-REQ-1052.1), and `MG-0408` when it cannot be reached, whatever the kind of the port
/// failure (MG-REQ-0008, MG-REQ-0153.2).
fn of_connect(source_name: &str, error: &ConnectError) -> Diagnostic {
    let code = match error {
        ConnectError::Port(port) if port.kind_code().is_some() => None,
        ConnectError::Port(port) => port.code(),
        ConnectError::EngineMismatch { .. } => error.code(),
    };
    match code {
        Some(code) => Diagnostic::of_code(code, error.to_string()),
        None => {
            let error = InspectError::Unreachable {
                source_name: source_name.to_owned(),
                detail: error.to_string(),
            };
            Diagnostic::of_code(error.code(), error.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use mergus_ports::{Place, PortError, PortName};
    use mergus_source::ConnectError;

    use super::of_connect;

    #[test]
    fn mg_req_0153_2_a_source_that_cannot_be_attached_keeps_its_codes() {
        let place = || Place::new(PortName::Database, "attach", "db.example");
        let unverified = PortError::UnverifiedTls {
            connection: "db.example".to_owned(),
            sslmode: "require".to_owned(),
        };
        let codes = [
            (
                PortError::Unreachable(place().because("refused")),
                "MG-0408",
            ),
            (place().failed("refused"), "MG-0408"),
            (unverified, "MG-1013"),
        ];
        for (error, code) in codes {
            assert_eq!(of_connect("erp", &ConnectError::Port(error)).code, code);
        }
    }
}
