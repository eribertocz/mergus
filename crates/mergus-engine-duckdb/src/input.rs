//! The inputs of a segment: each boundary it reads, opened as a table or a view of its name.
//! One that does not fit in the memory of the session is read from a DuckDB file, never
//! copied into memory whole (MG-REQ-0716).

use mergus_contracts::text;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mergus_ports::{
    CancelToken, Database, DatabaseConnection, DatabaseLocation, FileSystem, SqlText,
    quote_identifier, quote_literal, quote_qualified, sql,
};

use crate::checks::described;
use crate::exact::conform;
use crate::output::{create_table, remove};
use crate::segment::{attach_file, path_value, unless_cancelled};
use crate::transport::{open_arrow, unreadable};
use crate::{EngineError, Segment, Table, Transport};

/// The table of a DuckDB file that holds the rows of one input.
const INPUT_TABLE: &str = "mergus_input";

/// The inputs of a segment that do not fit in the memory of its session, each in a DuckDB file
/// next to the output of the segment, by position.
#[derive(Debug, Default)]
pub(crate) struct Held {
    files: BTreeMap<usize, PathBuf>,
}

impl Held {
    /// Puts each input of `segment` that does not fit in a file of its own, before the session
    /// of the segment opens: the inputs that fit are those whose files take, one after the
    /// other, at most the memory of a session of `database`. All fit when it has no limit.
    pub(crate) fn gather(
        database: &dyn Database,
        files: &dyn FileSystem,
        segment: &Segment,
        cancel: &CancelToken,
    ) -> Result<Self, EngineError> {
        let mut held = Self::default();
        let Some(limit) = database.session_limit() else {
            return Ok(held);
        };
        let mut left = limit.memory;
        for (index, input) in segment.inputs.iter().enumerate() {
            if input.boundary.transport == Transport::Parquet {
                continue;
            }
            let size = files.entry(&input.boundary.path)?.size;
            if Transport::for_size(size, left) == Transport::SharedMemory {
                left = left.saturating_sub(size);
                continue;
            }
            let file = held.file(segment, index);
            if let Err(error) = store(database, files, input, &file, cancel) {
                // The failure of the input is the one reported.
                held.remove(files).ok();
                return Err(error);
            }
        }
        Ok(held)
    }

    /// The file of the input `index` of `segment`, held from now on.
    fn file(&mut self, segment: &Segment, index: usize) -> PathBuf {
        let output = &segment.output.boundary.path;
        let mut name = output.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".input-{index}.duckdb"));
        let file = output.with_file_name(name);
        self.files.insert(index, file.clone());
        file
    }

    /// Attaches each file read-only to `session`, before the lock.
    pub(crate) fn attach(&self, session: &mut dyn DatabaseConnection) -> Result<(), EngineError> {
        for (index, file) in &self.files {
            attach_file(session, &alias(*index), file)?;
        }
        Ok(())
    }

    /// Removes the files, once the session is closed.
    pub(crate) fn remove(&self, files: &dyn FileSystem) -> Result<(), EngineError> {
        self.files.values().try_for_each(|file| remove(files, file))
    }
}

/// The name the file of the input `index` is attached as.
fn alias(index: usize) -> String {
    format!("mergus_input_{index}")
}

/// Writes the rows of `input` to a new DuckDB file `file`, one batch at a time, in the types
/// its schema declares, in a session of `database` that is closed when this returns.
fn store(
    database: &dyn Database,
    files: &dyn FileSystem,
    input: &Table,
    file: &Path,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    remove(files, file)?;
    // This session runs no project text, so it needs no lock.
    let mut session = database.connect(&DatabaseLocation::File(file.to_path_buf()))?;
    session.interrupt_on(cancel);
    append(session.as_mut(), files, input, INPUT_TABLE, cancel)
}

/// Creates the table `table` with the rows of `input`, checking `cancel` before each batch.
fn append(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    input: &Table,
    table: &str,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    let path = &input.boundary.path;
    let reader = open_arrow(files, path)?;
    create_table(session, &input.name, table, &input.schema)?;
    for batch in reader {
        unless_cancelled(cancel)?;
        let batch = batch.map_err(|error| unreadable(path, &error))?;
        let batch = conform(&input.name, &batch, &input.schema)?;
        session.append_arrow(table, &batch)?;
    }
    Ok(())
}

/// Makes every input of `segment` readable by its name in `session`, those of `held` from
/// their files.
pub(crate) fn open_inputs(
    session: &mut dyn DatabaseConnection,
    files: &dyn FileSystem,
    segment: &Segment,
    held: &Held,
    cancel: &CancelToken,
) -> Result<(), EngineError> {
    for (index, input) in segment.inputs.iter().enumerate() {
        match input.boundary.transport {
            Transport::SharedMemory if held.files.contains_key(&index) => {
                let view = sql!(
                    "CREATE VIEW {name} AS SELECT * FROM {table}",
                    name = quote_identifier(&input.name),
                    table = quote_qualified(&[&alias(index), INPUT_TABLE])
                );
                session.execute(&view, &[])?;
            }
            Transport::SharedMemory => append(session, files, input, &input.name, cancel)?,
            Transport::Parquet => view_parquet(session, index, input)?,
        }
    }
    Ok(())
}

/// Makes the Parquet file of `input`, the `index`-th of its segment, a view of its name that
/// reads it lazily.
fn view_parquet(
    session: &mut dyn DatabaseConnection,
    index: usize,
    input: &Table,
) -> Result<(), EngineError> {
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
    described(
        session,
        &describe,
        &[],
        input,
        (text!("engine-duckdb-the-file"), false),
    )?;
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
    Ok(())
}
