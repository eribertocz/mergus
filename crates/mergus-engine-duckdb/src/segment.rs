//! One segment: a DuckDB session that loads the project's macros, opens its inputs, runs the
//! step's SQL and leaves its rows at its output boundary.

use std::path::{Path, PathBuf};

use arrow::datatypes::{Schema, SchemaRef};
use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, DuckLakeAccess, DuckLakeCatalog,
    FileSystem, PortError, PostgresSource, SessionLock, SqlText, SqlValue, quote_identifier,
    quote_literal, sql,
};

use crate::checks::{declared, described, without_icu};
use crate::exact::{Zones, conform, duckdb_type, unrepresentable};
use crate::history::AS_OF;
use crate::output::{write_parquet, write_shared};
use crate::transport::{open_arrow, place, unreadable};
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
    /// The DuckLake catalogs the SQL reads directly, such as raw's as `raw`, each attached
    /// encrypted and read-only before the macros.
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
    /// The tables the SQL reads as `raw.<name>` from a catalog or source attached under
    /// another name, each as `(name, alias, table)`: a view of `<alias>.<table>`.
    pub in_place: Vec<(String, String, String)>,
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
/// catalogs encrypted, read-only and at its snapshot, so that the session cannot write to
/// them, executes the built-in `as_of` macro (MG-REQ-0666), locks the session
/// (MG-REQ-0134), then executes each macro text (MG-REQ-0643), opens each input, runs the
/// SQL, conforms its rows
/// to the declared output schema and writes them with the transport the plan recorded
/// (MG-REQ-0633).
///
/// Every declared schema is checked first. The session must not have `icu` loaded, so that
/// DuckDB gives zoned timestamps back in UTC: it is checked when the session opens, after the
/// macros and before the result is read. The step's result is described before it runs, and
/// every declared column must have its declared type, or a type it widens exactly, even when
/// there are no rows.
///
/// A shared-memory input is read as Arrow, conformed to its schema and appended to a table of
/// its name. A Parquet input is described first, every declared column must have its declared
/// type, then it becomes a view of its name that reads the file lazily. A shared-memory output
/// is written as an Arrow IPC file; a Parquet output is gathered in a second DuckDB session
/// backed by a scratch file next to it, then written by DuckDB's `COPY`. Either way the rows
/// are streamed out of DuckDB one batch at a time, so Rust never holds more than one batch. Both keep the
/// declared columns when there are no rows, and the declared time zones: DuckDB keeps only the
/// instant of a `TIMESTAMPTZ` and, without the `icu` extension, which the port never loads,
/// gives it back in UTC whatever the host's zone; the declared zone is put back on the same
/// instants.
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
/// in its declared type, before anything is written. Fails with
/// [`EngineError::ZoneExtensionLoaded`] (`MG-0102`) when the session has `icu` loaded;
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
    let mut session = locked_session(database, segment, cancel)?;
    run_locked(session.as_mut(), database, files, segment, cancel).map_err(|error| match error {
        EngineError::Port(PortError::LockRefused { access }) => EngineError::Locked {
            model: segment.output.name.clone(),
            access,
        },
        other => other,
    })
}

/// Opens the session of `segment` on `database`, attaches what it reads, and locks it before
/// any project text: it may still read its Parquet inputs, with the same path text it reads
/// them by, and under the data path of each catalog (MG-REQ-0134.3).
fn locked_session(
    database: &dyn Database,
    segment: &Segment,
    cancel: &CancelToken,
) -> Result<Box<dyn DatabaseConnection>, EngineError> {
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    session.interrupt_on(cancel);
    without_icu(session.as_mut())?;
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: segment.snapshot,
    };
    for catalog in &segment.catalogs {
        session
            .attach_ducklake_encrypted(catalog, &access)
            .map_err(|error| not_attached(&format!("catalog `{}`", catalog.alias), &error))?;
    }
    attach_in_place(session.as_mut(), segment)?;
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
        .map(|catalog| format!("{}/", catalog.data_path.trim_end_matches('/')))
        .collect();
    session.lock(&lock)?;
    Ok(session)
}

/// Runs the macros, inputs and SQL of `segment` in its locked `session`, and writes its
/// output.
fn run_locked(
    session: &mut dyn DatabaseConnection,
    database: &dyn Database,
    files: &dyn FileSystem,
    segment: &Segment,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    for text in &segment.macros {
        session.execute(&SqlText::external(text), &[])?;
    }
    without_icu(session)?;
    for (index, input) in segment.inputs.iter().enumerate() {
        open_input(session, files, index, input, cancel)?;
    }
    let output = &segment.output;
    let describe = sql!("DESCRIBE {query}", query = segment.sql);
    let result = ("the step's result", true);
    // `DESCRIBE` is the first statement that runs the step's SQL: DuckDB failing it is
    // DuckDB rejecting that SQL.
    described(session, &describe, &segment.params, output, result)
        .map_err(|error| rejected(&output.name, error))?;
    without_icu(session)?;
    match output.boundary.transport {
        Transport::SharedMemory => write_shared(session, files, segment, cancel),
        Transport::Parquet => write_parquet(session, database, files, segment, cancel),
    }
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
                reason: reason(&error).to_owned(),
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
                    reason: reason(&error).to_owned(),
                },
            })?;
    }
    if segment.in_place.is_empty() {
        return Ok(());
    }
    session.execute(&sql!("CREATE SCHEMA raw"), &[])?;
    for (name, alias, table) in &segment.in_place {
        let (name, alias, table) = (
            quote_identifier(name),
            quote_identifier(alias),
            quote_identifier(table),
        );
        let view = sql!(
            "CREATE VIEW raw.{name} AS SELECT * FROM {alias}.{table}",
            name,
            alias,
            table
        );
        session.execute(&view, &[])?;
    }
    Ok(())
}

/// Attaches the DuckDB file at `path` read-only as `alias`, whatever its file name.
fn attach_file(
    session: &mut dyn DatabaseConnection,
    alias: &str,
    path: &Path,
) -> Result<(), PortError> {
    let path = path.to_str().ok_or_else(|| {
        PortError::Failed(format!(
            "the DuckDB file `{}` is not valid Unicode",
            path.display()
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
fn reason(error: &PortError) -> &'static str {
    match error {
        PortError::NotFound(_) => "it was not found",
        PortError::AccessDenied(_) => "access to it was denied",
        PortError::ExtensionUnavailable { .. } => "its DuckDB extension is unavailable",
        PortError::UnencryptedCatalog { .. } => "it is not encrypted",
        _ => "the connection failed",
    }
}

/// The failure of `what`, a catalog, which cannot be attached because of `error`.
fn not_attached(what: &str, error: &PortError) -> EngineError {
    if let PortError::SessionParameterSet { .. } | PortError::Cancelled = error {
        return error.clone().into();
    }
    EngineError::CatalogNotAttached {
        name: what.to_owned(),
        reason: reason(error).to_owned(),
        code: error.kind_code(),
    }
}

/// The failure `error` of a statement that runs the step's SQL: [`EngineError::Sql`] for
/// `model` when DuckDB refuses its text or fails to compute its rows (MG-REQ-0710.2,
/// MG-REQ-0134.1), else `error`.
pub(crate) fn rejected(model: &str, error: EngineError) -> EngineError {
    match error {
        EngineError::Port(PortError::Refused(message) | PortError::Failed(message)) => {
            EngineError::Sql {
                model: model.to_owned(),
                message,
            }
        }
        other => other,
    }
}

/// Fails with [`EngineError::Cancelled`] when `cancel` is set (MG-REQ-0708.1).
pub(crate) fn unless_cancelled(cancel: &CancelToken) -> Result<(), EngineError> {
    if cancel.is_cancelled() {
        return Err(EngineError::Cancelled);
    }
    Ok(())
}

/// Makes `input`, the `index`-th of its segment, readable by its name, checking `cancel`
/// before each batch it appends.
fn open_input(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    index: usize,
    input: &Table,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    match input.boundary.transport {
        Transport::SharedMemory => {
            let path = &input.boundary.path;
            let reader = open_arrow(files, path)?;
            create_table(session, &input.name, &input.name, &input.schema)?;
            for batch in reader {
                unless_cancelled(cancel)?;
                let batch = batch.map_err(|error| unreadable(path, &error))?;
                let batch = conform(&input.name, &batch, &input.schema, Zones::Keep)?;
                session.append_arrow(&input.name, &batch)?;
            }
        }
        Transport::Parquet => {
            let variable = format!("mergus_input_{index}");
            let set = sql!(
                "SET VARIABLE {name} = ?",
                name = quote_identifier(&variable)
            );
            session.execute(&set, &[path_value(&input.boundary)?])?;
            let file = sql!(
                "read_parquet(getvariable({name}))",
                name = quote_literal(&variable)
            );
            let describe = sql!("DESCRIBE SELECT * FROM {file}", file);
            described(session, &describe, &[], input, ("the Parquet file", false))?;
            let name = quote_identifier(&input.name);
            let fields = input.schema.fields().iter();
            let columns = fields.map(|field| quote_identifier(field.name()));
            let columns = SqlText::join(columns, &sql!(", "));
            let view = sql!(
                "CREATE VIEW {name} AS SELECT {columns} FROM {file}",
                name,
                columns,
                file
            );
            session.execute(&view, &[])?;
        }
    }
    Ok(())
}

/// Creates the table `table` with the columns of `schema`, each in the DuckDB type that holds
/// it exactly. `label` names the input or output in errors.
pub(crate) fn create_table(
    session: &mut dyn DatabaseConnection,
    label: &str,
    table: &str,
    schema: &Schema,
) -> Result<(), EngineError> {
    let mut columns = Vec::with_capacity(schema.fields().len());
    for field in schema.fields() {
        let data_type = duckdb_type(field.data_type())
            .map_err(|reason| unrepresentable(label, field.name(), reason))?;
        let name = quote_identifier(field.name());
        columns.push(sql!("{name} {data_type}", name, data_type));
    }
    let table = quote_identifier(table);
    let columns = SqlText::join(columns, &sql!(", "));
    let create = sql!("CREATE TABLE {table} ({columns})", table, columns);
    session.execute(&create, &[])?;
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
            source: place("read", &boundary.path).failed("the path is not valid Unicode"),
        })
}

#[cfg(test)]
mod tests {
    use mergus_ports::{Place, PortError, PortName};

    #[test]
    fn mg_req_0153_a_catalog_that_refuses_access_says_so() {
        let place = Place::new(PortName::FileSystem, "open", "/gold.db");
        let error = super::not_attached("gold", &PortError::AccessDenied(place.because("")));
        assert!(error.to_string().contains("access to it was denied"));
        assert_eq!(error.code(), Some("MG-0107"));
    }
}
