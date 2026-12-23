//! A seed's CSV, parsed, then cast to its declared types in a DuckDB session (MG-REQ-0645.4).

use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, StringArray};
use arrow::compute::concat_batches;
use arrow::datatypes::{DataType, Field, Schema};
use mergus_ports::{Database, DatabaseConnection, DatabaseLocation, PortError, ResultColumn, sql};
use mergus_project::Seed;

use super::seed_csv::{Record, records};

/// The code of a seed that cannot be loaded (MG-REQ-0645.4).
pub(crate) const SEED_FAILED: &str = "MG-0630";

/// The table of the session that holds the values as text.
const TEXT: &str = "seed_text";

/// The table of the session that holds the values in their declared types.
const TYPED: &str = "seed_typed";

/// Why a seed cannot be loaded: the line of its file, when one is to blame, and the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SeedError {
    /// The line, counted from 1.
    pub(crate) line: Option<usize>,
    /// What is wrong.
    pub(crate) reason: String,
}

impl SeedError {
    /// The message of the failure of `seed`, naming the seed, the line and the reason.
    pub(crate) fn message(&self, seed: &Seed) -> String {
        match self.line {
            Some(line) => format!(
                "seed `{}` ({}), line {line}: {}",
                seed.name, seed.path, self.reason
            ),
            None => format!("seed `{}` ({}): {}", seed.name, seed.path, self.reason),
        }
    }
}

/// The rows of `seed`, whose file holds `bytes`, in its declared types. With a header, the
/// first record is skipped; values match the declared columns by position, and an empty value
/// that is not quoted is NULL.
///
/// # Errors
///
/// Fails with the line and the reason when the file is not UTF-8 text, a quoted value is
/// not closed, a record does not have one value per column, or a value cannot be cast to its
/// type; without a line when DuckDB fails otherwise.
pub(crate) fn typed(
    database: &dyn Database,
    seed: &Seed,
    bytes: &[u8],
) -> Result<RecordBatch, SeedError> {
    let text = std::str::from_utf8(bytes).map_err(|error| {
        let valid = bytes.get(..error.valid_up_to()).unwrap_or_default();
        let line = valid.iter().filter(|byte| **byte == b'\n').count() + 1;
        SeedError {
            line: Some(line),
            reason: "the file is not UTF-8 text".to_owned(),
        }
    })?;
    let delimiter = seed.delimiter.chars().next().unwrap_or(',');
    let mut found = records(text, delimiter).map_err(|(line, reason)| SeedError {
        line: Some(line),
        reason,
    })?;
    if seed.header && !found.is_empty() {
        found.remove(0);
    }
    let width = seed.columns.len();
    if let Some(record) = found.iter().find(|record| record.values.len() != width) {
        return Err(SeedError {
            line: Some(record.line),
            reason: format!(
                "the record has {} values, and the seed declares {width} columns",
                record.values.len()
            ),
        });
    }
    cast(database, &seed.columns, &found)
}

/// `records` cast to the types of `columns` by DuckDB: appended as text to one table of an
/// in-memory session, then inserted into a table of the declared types. When the insert
/// fails, the records are inserted one at a time to find the line to blame.
fn cast(
    database: &dyn Database,
    columns: &[ResultColumn],
    records: &[Record],
) -> Result<RecordBatch, SeedError> {
    let failed = |error: PortError| SeedError {
        line: None,
        reason: error.to_string(),
    };
    let mut session = session(database, columns).map_err(failed)?;
    // Without records, one row of NULLs gives DuckDB a batch, and so the Arrow types of the
    // columns; it is dropped below.
    let placeholder = [Record {
        line: 0,
        values: vec![None; columns.len()],
    }];
    let appended = if records.is_empty() {
        &placeholder[..]
    } else {
        records
    };
    if let Err(error) = insert(session.as_mut(), columns, appended) {
        return Err(blamed(session.as_mut(), columns, records).unwrap_or_else(|| failed(error)));
    }
    let batches = session
        .query_arrow(&sql!("SELECT * FROM seed_typed"), &[])
        .map_err(failed)?;
    let Some(first) = batches.first() else {
        return Err(SeedError {
            line: None,
            reason: "DuckDB returned no batch for the seed".to_owned(),
        });
    };
    let rows = concat_batches(&first.schema(), &batches).map_err(|error| SeedError {
        line: None,
        reason: error.to_string(),
    })?;
    Ok(if records.is_empty() {
        rows.slice(0, 0)
    } else {
        rows
    })
}

/// A new in-memory session of `database` with the text table and the typed table of
/// `columns`.
fn session(
    database: &dyn Database,
    columns: &[ResultColumn],
) -> Result<Box<dyn DatabaseConnection>, PortError> {
    let as_text: Vec<ResultColumn> = columns
        .iter()
        .map(|column| ResultColumn {
            name: column.name.clone(),
            data_type: "VARCHAR".to_owned(),
        })
        .collect();
    let mut session = database.connect(&DatabaseLocation::InMemory)?;
    session.create_empty_table(None, TEXT, &as_text)?;
    session.create_empty_table(None, TYPED, columns)?;
    Ok(session)
}

/// Appends `records` as text, then casts them into the typed table.
fn insert(
    session: &mut dyn DatabaseConnection,
    columns: &[ResultColumn],
    records: &[Record],
) -> Result<(), PortError> {
    session.append_arrow(TEXT, &text_batch(columns, records)?)?;
    // Both names are the constants above; DuckDB casts each text to the column's type.
    session.execute(&sql!("INSERT INTO seed_typed SELECT * FROM seed_text"), &[])?;
    Ok(())
}

/// The first of `records` that cannot be cast, with DuckDB's reason; `None` when each one
/// alone can.
fn blamed(
    session: &mut dyn DatabaseConnection,
    columns: &[ResultColumn],
    records: &[Record],
) -> Option<SeedError> {
    records.iter().find_map(|record| {
        session.execute(&sql!("DELETE FROM seed_text"), &[]).ok()?;
        insert(session, columns, std::slice::from_ref(record))
            .err()
            .map(|error| SeedError {
                line: Some(record.line),
                reason: error.to_string(),
            })
    })
}

/// `records` as one batch of text columns named after `columns`.
fn text_batch(columns: &[ResultColumn], records: &[Record]) -> Result<RecordBatch, PortError> {
    let fields: Vec<Field> = columns
        .iter()
        .map(|column| Field::new(&column.name, DataType::Utf8, true))
        .collect();
    let arrays: Vec<ArrayRef> = (0..columns.len())
        .map(|index| {
            let values = records
                .iter()
                .map(|record| record.values.get(index).cloned().flatten());
            Arc::new(values.collect::<StringArray>()) as ArrayRef
        })
        .collect();
    RecordBatch::try_new(Arc::new(Schema::new(fields)), arrays)
        .map_err(|error| PortError::Failed(error.to_string()))
}
