//! One segment: a DuckDB session that loads the project's macros, opens its inputs, runs the
//! step's SQL and leaves its rows at its output boundary.

use mergus_contracts::{Text, text};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    FileSystem, Operation, PortError, PostgresSource, SessionLock, SqlText, SqlValue, message,
    quote_identifier, quote_qualified, sql,
};
use std::collections::BTreeMap;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use arrow::datatypes::SchemaRef;

use crate::checks::{declared, described};
use crate::error::{refused, rejected};
use crate::history::AS_OF;
use crate::input::{Held, open_inputs};
use crate::output::{StepResult, write_parquet, write_shared};
use crate::transport::place;
use crate::{Boundary, EngineError, Transport};

/// What a segment runs: the input of this crate, onto which the runtime maps the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// The step's SQL.
    pub sql: SqlText,
    /// The values bound to its parameters, in order (MG-REQ-0007).
    pub params: Vec<SqlValue>,
    /// The text of each of the project's macro files, in the order they are loaded.
    pub macros: Vec<String>,
    /// The stores the tables of [`Segment::in_place`] are in, each attached read-only before the
    /// macros.
    pub catalogs: Vec<DuckLakeCatalog>,
    /// The snapshot every catalog is attached at; `None` attaches each at its latest.
    pub snapshot: Option<i64>,
    /// The DuckDB files of the sources the SQL reads in place (MG-REQ-0517.1), each as
    /// `(alias, path, name)`: attached read-only as `alias`, with the name its errors give
    /// it.
    pub duckdb_files: Vec<(String, PathBuf, String)>,
    /// The PostgreSQL sources the SQL reads in place, each attached read-only with the name
    /// its errors give it: the source and the reference of its secret, never its value.
    pub postgres: Vec<(PostgresSource, String)>,
    /// The tables the SQL reads as `raw.<name>`, each as `(name, place)`: a view of the table at
    /// `place`, the parts of its name from the alias its catalog or source is attached as.
    pub in_place: Vec<(String, Vec<String>)>,
    /// The boundaries the SQL reads, each as a table of its name.
    pub inputs: Vec<Table>,
    /// The step's output: its name, its declared columns and where its rows go.
    pub output: Table,
}

/// A table at a boundary: an input a segment reads, or the output it writes.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    /// The name the segment's SQL reads an input by, or the name of the output.
    pub name: String,
    /// Its declared columns and their types: the rows cross the boundary in these types, or
    /// the step fails (MG-REQ-0180).
    pub schema: SchemaRef,
    /// Its file and the transport the plan chose for it.
    pub boundary: Boundary,
}

/// Runs `segment` in a new in-memory DuckDB session of `database`: attaches each of its
/// catalogs read-only and at its snapshot, so that the session cannot write to
/// them, executes the built-in `as_of` macro (MG-REQ-0666), locks the session
/// (MG-REQ-0134), then executes each macro text (MG-REQ-0643), opens each input, runs the
/// SQL, conforms its rows
/// to the declared output schema and writes them with the transport the plan recorded
/// (MG-REQ-0633).
///
/// Every declared schema is checked first. The step's result is described before it runs, and
/// every declared column must have its declared type, or a type it widens exactly, even when
/// there are no rows. A type a run holds as another one, such as `HUGEINT` as `DECIMAL(38,0)`,
/// widens to it, and each of its values must fit (MG-REQ-0604.2).
///
/// A shared-memory input is read as Arrow, conformed to its schema and appended to a table of
/// its name; one that does not fit in the memory limit of a session of `database` is appended
/// to a DuckDB file next to the output instead, read through a view and removed at the end
/// (MG-REQ-0716). A Parquet input is described first, every declared column must have its declared
/// type, then it becomes a view of its name that reads the file lazily. A shared-memory output
/// is written as an Arrow IPC file; a Parquet output is gathered in a second DuckDB session
/// backed by a scratch file next to it, then written by DuckDB's `COPY`. Either way the rows
/// are streamed out of DuckDB one batch at a time, so Rust never holds more than one batch. Both keep the
/// declared columns when there are no rows, and the declared time zones: DuckDB keeps only the
/// instant of a `TIMESTAMPTZ` and gives it back in UTC, the zone of every session of the port
/// (MG-REQ-0605); the declared zone is put back on the same instants.
///
/// `cancel` is checked before the session opens, between the batches of each shared-memory
/// input it appends and between the batches of the output it streams, and every statement of
/// its sessions is interrupted once it is set, so that a query that has not produced its
/// first batch stops too; the segment then stops and removes its partial output
/// (MG-REQ-0708.1).
///
/// # Errors
///
/// Fails with [`EngineError::Unrepresentable`] (`MG-0101`) when a declared schema has a type
/// DuckDB cannot hold exactly or a column twice, before the session opens; when a Parquet
/// input or the step's result, as DuckDB describes them, lacks a declared column or has it in
/// another type, whatever the number of rows; or when a value cannot be represented exactly
/// in its declared type, before anything is written. Fails
/// with [`EngineError::DuckDbFileNotAttached`] or [`EngineError::PostgresNotAttached`] when
/// a source it reads in place cannot be attached;
/// with [`EngineError::Sql`] (`MG-0708`) when DuckDB rejects the step's SQL or fails to
/// compute its rows, naming the output; with [`EngineError::Boundary`] when a boundary file is not Arrow IPC; and with
/// [`EngineError::Port`] when DuckDB or the file system fails. Fails with
/// [`EngineError::Locked`] (`MG-0103`) when the locked session refuses a macro, an input or
/// the step's SQL. Stops with
/// [`EngineError::Cancelled`] when `cancel` is set.
pub fn run_segment(
    database: &dyn Database,
    files: &dyn FileSystem,
    segment: &Segment,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    for table in segment.inputs.iter().chain([&segment.output]) {
        declared(table)?;
    }
    unless_cancelled(cancel)?;
    let held = Held::gather(database, files, segment, cancel)?;
    let ran = locked_session(database, segment, &held, cancel).and_then(|mut session| {
        run_locked(session.as_mut(), (database, files), segment, &held, cancel)
    });
    let removed = held.remove(files);
    // A failure of the segment is the one reported.
    ran.map_err(|error| refused(&segment.output.name, error))
        .and(removed)
}

/// Opens the session of `segment` on `database`, attaches what it reads, and locks it before
/// any project text: it may still read its Parquet inputs, with the same path text it reads
/// them by, and under the data path of each catalog (MG-REQ-0134.3).
pub(crate) fn locked_session(
    database: &dyn Database,
    segment: &Segment,
    held: &Held,
    cancel: &CancelToken,
) -> Result<Box<dyn DatabaseConnection>, EngineError> {
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    session.interrupt_on(cancel);
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: segment.snapshot,
    };
    for catalog in &segment.catalogs {
        session.attach_ducklake(catalog, &access).map_err(|error| {
            not_attached(
                text!("engine-duckdb-the-catalog", catalog = &catalog.alias),
                &error,
            )
        })?;
    }
    attach_in_place(session.as_mut(), segment)?;
    held.attach(session.as_mut())?;
    session.execute(&AS_OF, &[])?;
    let mut lock = SessionLock::default();
    for input in &segment.inputs {
        if input.boundary.transport == Transport::Parquet
            && let SqlValue::Text(path) = path_value(&input.boundary)?
        {
            lock.allowed_paths.push(path);
        }
    }
    lock.allowed_directories = segment
        .catalogs
        .iter()
        .map(|catalog| {
            format!(
                "{}/",
                catalog.data_path.trim_end_matches(['/', MAIN_SEPARATOR])
            )
        })
        .collect();
    session.lock(&lock)?;
    Ok(session)
}

/// Runs the macros, inputs and SQL of `segment` in its locked `session`, and writes its
/// output.
fn run_locked(
    session: &mut dyn DatabaseConnection,
    (database, files): (&dyn Database, &dyn FileSystem),
    segment: &Segment,
    held: &Held,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    let result = StepResult {
        segment,
        types: prepare(session, files, (segment, held), cancel)?,
        cancel,
    };
    match segment.output.boundary.transport {
        Transport::SharedMemory => write_shared(session, files, &result),
        Transport::Parquet => write_parquet(session, database, files, &result),
    }
}

/// Runs the macros of `segment` in its locked `session`, opens its inputs and checks the
/// described result of its SQL against its output: what comes before its rows are read. Returns
/// the DuckDB type of each column of the result, by its declared name.
pub(crate) fn prepare(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    (segment, held): (&Segment, &Held),
    cancel: &CancelToken,
) -> Result<BTreeMap<String, String>, EngineError> {
    for text in &segment.macros {
        session.execute(&SqlText::external(text), &[])?;
    }
    open_inputs(session, files, segment, held, cancel)?;
    let output = &segment.output;
    let describe = sql!("DESCRIBE {query}", query = segment.sql);
    let result = (text!("engine-duckdb-the-result"), true);
    // `DESCRIBE` is the first statement that runs the step's SQL: DuckDB failing it is
    // DuckDB rejecting that SQL.
    described(session, &describe, &segment.params, output, result)
        .map_err(|error| rejected(&output.name, error))
}

/// Attaches each source `segment` reads in place read-only, then makes each table it reads
/// in place readable as `raw.<name>` (MG-REQ-0517.1). A source that cannot be attached is
/// named, with the kind of the failure only: DuckDB's text can hold its connection.
fn attach_in_place(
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
    if segment.in_place.is_empty() {
        return Ok(());
    }
    session.execute(&sql!("CREATE SCHEMA raw"), &[])?;
    for (name, place) in &segment.in_place {
        let parts: Vec<&str> = place.iter().map(String::as_str).collect();
        let view = sql!(
            "CREATE VIEW raw.{name} AS SELECT * FROM {table}",
            name = quote_identifier(name),
            table = quote_qualified(&parts)
        );
        // It fails when there is no such table, as the step's SQL would.
        session
            .execute(&view, &[])
            .map_err(|error| rejected(&segment.output.name, error.into()))?;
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
fn reason(error: &PortError) -> Text {
    match error {
        PortError::NotFound(_) => text!("engine-duckdb-not-found"),
        PortError::AccessDenied(_) => text!("engine-duckdb-access-denied"),
        PortError::ExtensionUnavailable { .. } => text!("engine-duckdb-no-extension"),
        PortError::OtherEncryption { .. } => text!("engine-duckdb-other-encryption"),
        _ => text!("engine-duckdb-connection-failed"),
    }
}

/// The failure of `what`, a catalog, which cannot be attached because of `error`.
fn not_attached(name: Text, error: &PortError) -> EngineError {
    if let PortError::SessionParameterSet { .. } | PortError::Cancelled = error {
        return error.clone().into();
    }
    EngineError::CatalogNotAttached {
        name,
        reason: reason(error),
        code: error.kind_code(),
    }
}

/// Fails with [`EngineError::Cancelled`] when `cancel` is set (MG-REQ-0708.1).
pub(crate) fn unless_cancelled(cancel: &CancelToken) -> Result<(), EngineError> {
    if cancel.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    Ok(())
}

/// Returns the path of `boundary` as a bound value.
pub(crate) fn path_value(boundary: &Boundary) -> Result<SqlValue, EngineError> {
    boundary
        .path
        .to_str()
        .map(|path| SqlValue::Text(path.to_owned()))
        .ok_or_else(|| EngineError::Boundary {
            path: boundary.path.display().to_string(),
            source: place(Operation::Read, &boundary.path)
                .failed(message!("engine-duckdb-path-not-unicode")),
        })
}

#[cfg(test)]
mod tests {
    use mergus_contracts::{Text, text};
    use mergus_ports::{Message, Operation, Place, PortError, PortName};

    #[test]
    fn mg_req_0153_a_catalog_that_refuses_access_says_so() {
        let place = Place::new(PortName::FileSystem, Operation::Open, "/gold.db");
        let error = super::not_attached(
            Text::verbatim("gold"),
            &PortError::AccessDenied(place.because("")),
        );
        assert!(error.to_string().contains("access to it was denied"));
        assert_eq!(error.code(), Some("MG-0107"));
    }

    #[test]
    fn mg_req_0153_a_source_that_is_not_attached_says_why_without_its_connection() {
        let place = Place::new(PortName::Database, Operation::Open, "host=erp password=x");
        let unavailable = PortError::ExtensionUnavailable {
            extension: "ducklake".to_owned(),
            host: "extensions.duckdb.org".to_owned(),
            cache_dir: "/cache".into(),
        };
        let other = PortError::OtherEncryption {
            encrypted: false,
            catalog: "host=erp password=x".to_owned(),
        };
        for (error, expected) in [
            (PortError::NotFound(place), text!("engine-duckdb-not-found")),
            (unavailable, text!("engine-duckdb-no-extension")),
            (other, text!("engine-duckdb-other-encryption")),
            (
                PortError::Failed(Message::said("host=erp password=x")),
                text!("engine-duckdb-connection-failed"),
            ),
        ] {
            assert_eq!(super::reason(&error), expected);
        }
    }
}
