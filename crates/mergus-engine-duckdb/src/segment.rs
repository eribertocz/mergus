//! One segment: a DuckDB session that opens its inputs, runs the step's SQL, which reads each one
//! by a name of its own, and leaves its rows at its output boundary.

use mergus_contracts::{Text, text};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    FileSystem, Operation, PortError, PostgresSource, ResultColumn, SessionLock, SqlText, SqlValue,
    message, quote_identifier, quote_qualified, sql,
};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use arrow::datatypes::SchemaRef;

use crate::checks::{declared, described};
use crate::error::{refused, rejected};
use crate::exact::{duckdb_type, unrepresentable};
use crate::input::{Held, open_inputs};
use crate::output::{StepResult, write_parquet, write_shared};
use crate::transport::place;
use crate::{Boundary, EngineError, Transport};

/// What a segment runs: the input of this crate, onto which the runtime maps the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    /// The step's SQL.
    pub sql: SqlText,
    /// The stores the views read, each attached read-only.
    pub catalogs: Vec<DuckLakeCatalog>,
    /// The snapshot every catalog is attached at; `None` attaches each at its latest.
    pub snapshot: Option<i64>,
    /// The DuckDB files of the sources the views read in place (MG-REQ-0517.1), each as
    /// `(alias, path, name)`: attached read-only as `alias`, with the name its errors give
    /// it.
    pub duckdb_files: Vec<(String, PathBuf, String)>,
    /// The PostgreSQL sources the views read in place, each attached read-only with the name
    /// its errors give it: the source and the reference of its secret, never its value.
    pub postgres: Vec<(PostgresSource, String)>,
    /// The boundaries the views read, each as a table of its name.
    pub inputs: Vec<Table>,
    /// What the SQL reads, by the names it reads them by (MG-REQ-0388).
    pub views: Vec<View>,
    /// The step's output: its name, its declared columns and where its rows go.
    pub output: Table,
}

impl Segment {
    /// The segment that runs `sql`, which reads nothing, into `output`.
    #[must_use]
    pub fn new(sql: SqlText, output: Table) -> Self {
        Self {
            sql,
            catalogs: Vec::new(),
            snapshot: None,
            duckdb_files: Vec::new(),
            postgres: Vec::new(),
            inputs: Vec::new(),
            views: Vec::new(),
            output,
        }
    }
}

/// A name the SQL of a segment reads a table by.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The name.
    pub name: String,
    /// Where the table is: the alias its catalog or source is attached as, then its schema when
    /// it has one, and its name there; or the name of an input of the segment.
    pub place: Vec<String>,
    /// The columns the SQL sees, each in the type it sees it in; it sees no other.
    pub columns: SchemaRef,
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
/// catalogs read-only and at its snapshot, so that the session cannot write to them, locks the
/// session (MG-REQ-0134), opens each input, makes each view, runs the SQL, conforms its rows
/// to the declared output schema and writes them with the transport the plan recorded
/// (MG-REQ-0633).
///
/// Every declared schema is checked first. The step's result is described before it runs, and
/// every declared column must have its declared type, or a type it widens exactly, even when
/// there are no rows.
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
/// [`EngineError::Locked`] (`MG-0103`) when the locked session refuses an input or the step's
/// SQL. Stops with
/// [`EngineError::Cancelled`] when `cancel` is set.
pub fn run_segment(
    database: &dyn Database,
    files: &dyn FileSystem,
    segment: &Segment,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    run(database, files, (segment, None), cancel)
}

/// A query that only its data say the columns of, such as a `PIVOT` without values, and what gives,
/// by the ones it has, the SQL that the segment runs and the columns of its output; `None` when
/// they are not the expected ones.
pub type Shape<'a> = (
    &'a SqlText,
    &'a dyn Fn(&[ResultColumn]) -> Option<(SqlText, SchemaRef)>,
);

/// [`run_segment`], once the query of `shape` is described over the data of the inputs, with the
/// SQL and the output that it gives.
///
/// # Errors
///
/// Fails as [`run_segment`] does, and with [`EngineError::OtherColumns`] when it has others.
pub fn run_shaped_segment(
    database: &dyn Database,
    files: &dyn FileSystem,
    (segment, shape): (&Segment, Shape<'_>),
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    run(database, files, (segment, Some(shape)), cancel)
}

fn run(
    database: &dyn Database,
    files: &dyn FileSystem,
    (segment, shape): (&Segment, Option<Shape<'_>>),
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    for table in segment.inputs.iter().chain([&segment.output]) {
        declared(table)?;
    }
    unless_cancelled(cancel)?;
    let held = Held::gather(database, files, segment, cancel)?;
    let ran = locked_session(database, segment, &held, cancel).and_then(|mut session| {
        let run = (segment, shape);
        run_locked(session.as_mut(), (database, files), run, &held, cancel)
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

/// Runs the inputs and the SQL of `segment` in its locked `session`, and writes its
/// output.
fn run_locked(
    session: &mut dyn DatabaseConnection,
    (database, files): (&dyn Database, &dyn FileSystem),
    (segment, shape): (&Segment, Option<Shape<'_>>),
    held: &Held,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    let shaped = prepare(session, files, (segment, shape, held), cancel)?;
    let segment = shaped.as_ref().unwrap_or(segment);
    let result = StepResult { segment, cancel };
    match segment.output.boundary.transport {
        Transport::SharedMemory => write_shared(session, files, &result),
        Transport::Parquet => write_parquet(session, database, files, &result),
    }
}

/// Opens the inputs of `segment` in its locked `session`, makes its views and checks the
/// described result of its SQL against its output: what comes before its rows are read. With a
/// `shape`, returns the segment with the SQL and the output that it gives.
pub(crate) fn prepare(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    (segment, shape, held): (&Segment, Option<Shape<'_>>, &Held),
    cancel: &CancelToken,
) -> Result<Option<Segment>, EngineError> {
    open_inputs(session, files, segment, held, cancel)?;
    let output = &segment.output;
    for view in &segment.views {
        // It fails when there is no such table, or when it lacks a column.
        create_view(session, view).map_err(|error| rejected(&output.name, error))?;
    }
    let mut shaped = shape.map(|_| segment.clone());
    if let (Some((query, by_columns)), Some(segment)) = (shape, &mut shaped) {
        let given = session.describe(query, &[]);
        let given = given.map_err(|error| rejected(&output.name, error.into()))?;
        let model = output.name.clone();
        let shaped = by_columns(&given).ok_or(EngineError::OtherColumns { model })?;
        (segment.sql, segment.output.schema) = shaped;
    }
    let segment = shaped.as_ref().unwrap_or(segment);
    let output = &segment.output;
    let describe = sql!("DESCRIBE {query}", query = segment.sql);
    let result = (text!("engine-duckdb-the-result"), true);
    // `DESCRIBE` is the first statement that runs the step's SQL: DuckDB failing it is
    // DuckDB rejecting that SQL.
    described(session, &describe, output, result).map_err(|error| rejected(&output.name, error))?;
    Ok(shaped)
}

/// Makes `view` in `session`.
fn create_view(session: &mut dyn DatabaseConnection, view: &View) -> Result<(), EngineError> {
    let mut columns = Vec::with_capacity(view.columns.fields().len());
    for field in view.columns.fields() {
        let data_type = duckdb_type(field)
            .map_err(|reason| unrepresentable(&view.name, field.name(), reason))?;
        let name = quote_identifier(field.name());
        columns.push(sql!(
            "CAST({name} AS {data_type}) AS {name}",
            name,
            data_type
        ));
    }
    let create = sql!(
        "CREATE VIEW {name} AS SELECT {columns} FROM {table}",
        name = quote_identifier(&view.name),
        columns = SqlText::join(columns, &sql!(", ")),
        table = quote_qualified(&view.place)
    );
    session.execute(&create, &[])?;
    Ok(())
}

/// Attaches each source `segment` reads in place read-only (MG-REQ-0517.1). A source that cannot be attached is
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
mod tests;
