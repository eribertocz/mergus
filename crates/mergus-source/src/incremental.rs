//! An incremental read of one table whose position moves only once the caller has committed
//! each chunk (MG-REQ-0412, MG-REQ-0413, MG-REQ-0418).

use mergus_contracts::{Text, text};
use std::num::NonZeroU32;

use arrow::array::{Array, AsArray, BooleanArray};
use arrow::compute::{filter_record_batch, is_not_null, not};
use arrow::datatypes::DataType;
use arrow::record_batch::RecordBatch;
use mergus_ports::{Message, PortError, SqlValue, message};
use mergus_project::Source;

use crate::engine::AttachedSource;
use crate::incremental_error::ExtractError;
use crate::null_keys::refuse_null_keys;
use crate::options::{DeletePolicy, LoadOptions, load_options};
use crate::read::{Projection, ReadOptions, last_key, statement};
use crate::schema_change::{SourceColumn, source_columns};
use crate::table::DeclaredTable;
use crate::temporal::Temporal;

/// Where an incremental read starts.
#[derive(Clone, Debug, Default)]
pub struct Start {
    /// The rows of one keyset chunk (MG-REQ-0417); `None`, or a table without `key`, reads
    /// the table in one statement.
    pub chunk_rows: Option<NonZeroU32>,
    /// The `watermark_after` of the table's last recorded load; `None` for a first load.
    pub watermark: Option<String>,
    /// The key an unfinished load was read up to, as a batch whose last row holds the key
    /// columns: the read goes on after it (MG-REQ-0469.2).
    pub resume_after: Option<RecordBatch>,
    /// Whether the table is read whole and compared with nothing, although its options say
    /// otherwise (MG-REQ-1205.4): the rows its delete column marks are left out.
    pub whole: bool,
}

/// The rows of one chunk.
#[derive(Clone, Debug)]
pub struct Chunk {
    /// The rows read that are not deleted.
    pub rows: Vec<RecordBatch>,
    /// The rows the delete column marks deleted (MG-REQ-0415.2), with every column.
    pub deleted: Vec<RecordBatch>,
    /// The row of the largest key read, of its key columns only; `None` without a row or for a
    /// table without `key`.
    pub end: Option<RecordBatch>,
    /// Whether it is the last chunk of the read.
    pub last: bool,
}

/// The position a chunk read, applied once it is committed.
#[derive(Clone, Debug)]
struct Pending {
    after: Option<Vec<SqlValue>>,
    last: bool,
}

/// An incremental read of one table.
pub struct IncrementalReader<'a> {
    pub(crate) attached: &'a mut AttachedSource,
    pub(crate) source_name: String,
    pub(crate) table: DeclaredTable,
    pub(crate) options: LoadOptions,
    pub(crate) columns: Vec<SourceColumn>,
    pub(crate) read: ReadOptions,
    /// The key the read starts after, that of the last row a resumed load committed.
    start: Option<Vec<SqlValue>>,
    after: Option<Vec<SqlValue>>,
    pending: Option<Pending>,
    done: bool,
    /// Whether the rows the delete column marks are left out.
    whole: bool,
}

impl std::fmt::Debug for IncrementalReader<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("IncrementalReader")
            .field("table", &self.table)
            .field("since", &self.read.since)
            .field("after", &self.after)
            .finish_non_exhaustive()
    }
}

impl<'a> IncrementalReader<'a> {
    /// Opens the read of every column of `table` of `source` from `attached`. The table's
    /// columns are read first with `DESCRIBE`, then, for a table with `key`, the rows with a
    /// NULL in a key column are counted (MG-REQ-0417.1). With a watermark, the read starts at
    /// `watermark − overlap` for a `DATE`, `TIMESTAMP` or `TIMESTAMPTZ` incremental column,
    /// and at the watermark for any other (MG-REQ-0412.2).
    ///
    /// # Errors
    ///
    /// - [`ExtractError::MissingDeleteColumn`] when the table declares `{ column = "<name>" }` and
    ///   the source has no such column (MG-REQ-0415.2);
    /// - [`ExtractError::DeletesNotRunnable`] for `compare` without `key`, or `delete_window`
    ///   without an incremental column of a date or time type (MG-REQ-0415.4);
    /// - [`ExtractError::NullKeys`] when rows of a table with `key` have a NULL in a key
    ///   column, counted before the first chunk (MG-REQ-0417.1);
    /// - [`ExtractError::Port`] when a statement fails, the watermark is not a value of the
    ///   incremental column's type, or `resume_after` lacks a key column.
    pub fn open(
        attached: &'a mut AttachedSource,
        source: &Source,
        table: &DeclaredTable,
        start: Start,
    ) -> Result<Self, ExtractError> {
        let options = options_of(source, table, start.whole);
        let columns = source_columns(attached, table)?;
        refuse_no_delete_column(source, table, &options, &columns)?;
        refuse_unrunnable(source, table, &options, &columns)?;
        refuse_null_keys(attached, &source.name, table)?;
        let since = match (&table.incremental, &start.watermark) {
            (Some(column), Some(watermark)) => {
                Some(read_since(&columns, column, watermark, &options)?)
            }
            _ => None,
        };
        let after = match &start.resume_after {
            Some(batch) if !table.key.is_empty() => {
                Some(last_key(std::slice::from_ref(batch), &table.key)?)
            }
            _ => None,
        };
        Ok(Self {
            attached,
            source_name: source.name.clone(),
            table: table.clone(),
            options,
            columns,
            read: ReadOptions {
                projection: Projection::All,
                since: since.map(SqlValue::Text),
                chunk_rows: start.chunk_rows,
            },
            start: after.clone(),
            after,
            pending: None,
            done: false,
            whole: start.whole,
        })
    }

    /// Reads the table without the columns `skipped`, and with the columns `as_text` cast to
    /// `VARCHAR` by DuckDB, in the order of the source (MG-REQ-1031, MG-REQ-1033.2). Called
    /// before the first chunk; validation keeps the key, incremental and delete columns out
    /// of both (MG-REQ-1031.4).
    pub fn project(&mut self, skipped: &[String], as_text: &[String]) {
        if skipped.is_empty() && as_text.is_empty() {
            return;
        }
        let columns = self
            .columns
            .iter()
            .map(|column| &column.name)
            .filter(|name| !skipped.contains(name))
            .cloned()
            .collect();
        self.read.projection = Projection::Text {
            columns,
            as_text: as_text.to_vec(),
            raw_names: Vec::new(),
        };
    }

    /// Reads each column of `raw_names`, a name in the source then its raw name, by its exact
    /// quoted name under its raw name (MG-REQ-0408). A pair whose raw name is the name itself
    /// changes nothing. Called before the first chunk, after [`project`](Self::project).
    pub fn name_columns(&mut self, raw_names: &[(String, String)]) {
        let renamed: Vec<(String, String)> = raw_names
            .iter()
            .filter(|(name, raw)| name != raw)
            .cloned()
            .collect();
        if renamed.is_empty() {
            return;
        }
        if let Projection::Text {
            raw_names: named, ..
        } = &mut self.read.projection
        {
            *named = renamed;
            return;
        }
        self.read.projection = Projection::Text {
            columns: self
                .columns
                .iter()
                .map(|column| column.name.clone())
                .collect(),
            as_text: Vec::new(),
            raw_names: renamed,
        };
    }

    /// The load options of the table.
    #[must_use]
    pub fn options(&self) -> &LoadOptions {
        &self.options
    }

    /// The columns of the table in the source, from `DESCRIBE`.
    #[must_use]
    pub fn columns(&self) -> &[SourceColumn] {
        &self.columns
    }

    /// The lowest incremental value the read keeps, `watermark − overlap`, in text; `None`
    /// for a first load or a table without `incremental`.
    #[must_use]
    pub fn since(&self) -> Option<&str> {
        match &self.read.since {
            Some(SqlValue::Text(since)) => Some(since),
            _ => None,
        }
    }

    /// Reads the chunk after the last committed one, or `None` once the last chunk is
    /// committed. Until [`committed`](Self::committed) is called, the next call reads the
    /// same chunk again (MG-REQ-0418).
    ///
    /// # Errors
    ///
    /// Fails with [`ExtractError::Port`] when the statement fails.
    pub fn next_chunk(&mut self) -> Result<Option<Chunk>, ExtractError> {
        if self.done {
            return Ok(None);
        }
        let chunk_rows = self.read.chunk_rows.filter(|_| !self.table.key.is_empty());
        let (sql, params) = statement(
            &self.table,
            &self.read,
            &self.attached.alias,
            chunk_rows,
            self.after.as_deref(),
        );
        let batches = self.attached.connection.query_arrow(&sql, &params)?;
        let read: usize = batches.iter().map(RecordBatch::num_rows).sum();
        let last = chunk_rows.is_none_or(|limit| read < limit.get() as usize);
        let after = if last {
            None
        } else {
            Some(last_key(&batches, &self.table.key)?)
        };
        self.pending = Some(Pending { after, last });
        let end = self.end(&batches)?;
        let (rows, mut deleted) = self.split(batches)?;
        if self.whole {
            deleted.clear();
        }
        Ok(Some(Chunk {
            rows,
            deleted,
            end,
            last,
        }))
    }

    /// The key columns of the last row of `batches`, rows in the order of the key.
    fn end(&self, batches: &[RecordBatch]) -> Result<Option<RecordBatch>, PortError> {
        let last = batches.iter().rev().find(|batch| batch.num_rows() > 0);
        let Some(last) = last.filter(|_| !self.table.key.is_empty()) else {
            return Ok(None);
        };
        let failed = |error: arrow::error::ArrowError| PortError::Failed(Message::said(error));
        let schema = last.schema();
        let columns: Vec<usize> = self
            .table
            .key
            .iter()
            .map(|column| schema.index_of(column).map_err(failed))
            .collect::<Result<_, _>>()?;
        let key = last.slice(last.num_rows() - 1, 1).project(&columns);
        key.map(Some).map_err(failed)
    }

    /// Records that the caller committed the chunk read last: only now does the read move
    /// past it (MG-REQ-0413, MG-REQ-0418).
    pub fn committed(&mut self) {
        if let Some(pending) = self.pending.take() {
            self.done = pending.last;
            if pending.after.is_some() {
                self.after = pending.after;
            }
        }
    }

    /// Moves the read back to its first chunk, as when it was opened: the chunks read ahead
    /// of a decision are read again, not held (MG-REQ-0460.1).
    pub fn restart(&mut self) {
        self.after.clone_from(&self.start);
        self.pending = None;
        self.done = false;
    }

    /// The rows of `batches` the delete column keeps and those it marks deleted: `true`, or
    /// any non-NULL value of a non-boolean column (MG-REQ-0415.2).
    fn split(
        &self,
        batches: Vec<RecordBatch>,
    ) -> Result<(Vec<RecordBatch>, Vec<RecordBatch>), PortError> {
        let DeletePolicy::Column(column) = &self.options.deletes else {
            return Ok((batches, Vec::new()));
        };
        let failed = |error: arrow::error::ArrowError| PortError::Failed(Message::said(error));
        let mut rows = Vec::new();
        let mut deleted = Vec::new();
        for batch in batches {
            let flag = batch
                .column_by_name(column)
                .ok_or_else(|| PortError::Failed(message!("source-no-delete-column", column)))?;
            let marked: BooleanArray = if flag.data_type() == &DataType::Boolean {
                flag.as_boolean()
                    .iter()
                    .map(|value| Some(value == Some(true)))
                    .collect()
            } else {
                is_not_null(flag.as_ref()).map_err(failed)?
            };
            let kept = not(&marked).map_err(failed)?;
            rows.push(filter_record_batch(&batch, &kept).map_err(failed)?);
            deleted.push(filter_record_batch(&batch, &marked).map_err(failed)?);
        }
        Ok((rows, deleted))
    }
}

/// The start of a read from `watermark` on the incremental `column` (MG-REQ-0412.2).
fn read_since(
    columns: &[SourceColumn],
    column: &str,
    watermark: &str,
    options: &LoadOptions,
) -> Result<String, PortError> {
    let temporal = columns
        .iter()
        .find(|known| known.name == column)
        .and_then(|known| Temporal::of(&known.data_type));
    match temporal {
        None => Ok(watermark.to_owned()),
        Some(temporal) => temporal.minus(watermark, options.overlap).ok_or_else(|| {
            PortError::Failed(message!("source-mark-not-a-value", watermark, column))
        }),
    }
}

/// The load options of `table`; a table read `whole` has no key to compare or to window
/// (MG-REQ-1205.4).
fn options_of(source: &Source, table: &DeclaredTable, whole: bool) -> LoadOptions {
    let mut options = load_options(source, table);
    if whole {
        options.delete_window = None;
        if options.deletes == DeletePolicy::Compare {
            options.deletes = DeletePolicy::None;
        }
    }
    options
}

/// Refuses a delete column that is not one of `columns`, those of the source.
fn refuse_no_delete_column(
    source: &Source,
    table: &DeclaredTable,
    options: &LoadOptions,
    columns: &[SourceColumn],
) -> Result<(), ExtractError> {
    match &options.deletes {
        DeletePolicy::Column(column) if !columns.iter().any(|known| &known.name == column) => {
            Err(ExtractError::MissingDeleteColumn {
                source_name: source.name.clone(),
                table: table.name.clone(),
                column: column.clone(),
            })
        }
        _ => Ok(()),
    }
}

/// Refuses `compare` on a table without `key`, and `delete_window` on a table whose
/// incremental column is missing or not a `DATE`, `TIMESTAMP` or `TIMESTAMPTZ`
/// (MG-REQ-0415.4).
fn refuse_unrunnable(
    source: &Source,
    table: &DeclaredTable,
    options: &LoadOptions,
    columns: &[SourceColumn],
) -> Result<(), ExtractError> {
    let refuse = |option, reason: Text| ExtractError::DeletesNotRunnable {
        source_name: source.name.clone(),
        table: table.name.clone(),
        option,
        reason,
    };
    if options.deletes == DeletePolicy::Compare && table.key.is_empty() {
        return Err(refuse("deletes", text!("source-compare-without-key")));
    }
    if options.delete_window.is_none() {
        return Ok(());
    }
    let temporal = table.incremental.as_ref().and_then(|column| {
        columns
            .iter()
            .find(|known| &known.name == column)
            .and_then(|known| Temporal::of(&known.data_type))
    });
    match temporal {
        Some(_) => Ok(()),
        None => Err(refuse("delete_window", text!("source-window-not-a-date"))),
    }
}
