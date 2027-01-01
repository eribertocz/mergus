//! A source that fails, returns partial data or changes mid-extraction (MG-REQ-0161,
//! MG-REQ-0127), at the `Database` connection a load reads it through.
//!
//! Partial data and changes depend only on the chunk read asked for, never on how many reads
//! came before, so a world that crashed and resumed meets them exactly where an uninterrupted
//! world does: what INV-04 compares is what the crash and the resume add. A failure falls at
//! one read of one attempt, as a crash does.

#![cfg(test)]

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch};
use arrow::datatypes::Int64Type;
use mergus_ports::{CancelToken, DatabaseConnection, Message, PortError, SqlText, SqlValue};
use mergus_source::AttachedSource;

use crate::incremental::resume::Snapshot;

/// What the source of one load does mid-extraction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFault {
    None,
    /// The chunk read of this number, from 0, of the attempt fails.
    Fails(u64),
    /// The chunk reads the key draws give only the first half of their rows.
    Partial(u64),
    /// The chunk reads the key draws give rows whose amount changed.
    Changes(u64),
}

/// `attached`, whose reads meet `fault`.
pub fn faulty(attached: AttachedSource, fault: SourceFault) -> AttachedSource {
    stopped(attached, fault, CancelToken::new())
}

/// [`faulty`], whose first failure comes with `cancel`, as when a person stops the command.
pub fn stopped(
    attached: AttachedSource,
    fault: SourceFault,
    cancel: CancelToken,
) -> AttachedSource {
    let AttachedSource {
        connection,
        alias,
        identity,
    } = attached;
    AttachedSource {
        connection: Box::new(Faulty {
            inner: connection,
            fault,
            reads: 0,
            cancel,
        }),
        alias,
        identity,
    }
}

/// A connection whose chunk reads meet a [`SourceFault`].
struct Faulty {
    inner: Box<dyn DatabaseConnection>,
    fault: SourceFault,
    reads: u64,
    cancel: CancelToken,
}

/// A number drawn from the chunk read `sql` with `params` and `key`: the same read gives the
/// same number in every world.
fn drawn(sql: &SqlText, params: &[SqlValue], key: u64) -> u64 {
    let text = format!("{sql}{params:?}");
    text.bytes()
        .fold(key ^ 0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Whether `batches` are rows of `sales`, the answer of a chunk read.
fn rows_of_sales(batches: &[RecordBatch]) -> bool {
    batches
        .first()
        .is_some_and(|batch| batch.schema().column_with_name("amount").is_some())
}

impl Faulty {
    /// The answer `batches` to `sql` with `params`, as the fault leaves it.
    fn meet(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
        batches: Vec<RecordBatch>,
    ) -> Result<Vec<RecordBatch>, PortError> {
        if !rows_of_sales(&batches) {
            return Ok(batches);
        }
        let read = self.reads;
        self.reads += 1;
        match self.fault {
            SourceFault::Fails(at) if at == read => {
                self.cancel.cancel();
                let said = "simulated failure of the source mid-extraction";
                Err(PortError::Failed(Message::said(said)))
            }
            SourceFault::Partial(key) if drawn(sql, params, key).is_multiple_of(3) => Ok(batches
                .into_iter()
                .map(|batch| batch.slice(0, batch.num_rows() / 2))
                .collect()),
            SourceFault::Changes(key) if drawn(sql, params, key).is_multiple_of(3) => {
                Ok(batches.into_iter().map(changed).collect())
            }
            _ => Ok(batches),
        }
    }
}

/// `batch` with every amount raised by 1000, as rows updated in the source since.
fn changed(batch: RecordBatch) -> RecordBatch {
    let Some((index, _)) = batch.schema().column_with_name("amount") else {
        return batch;
    };
    let amounts = batch.column(index).as_primitive::<Int64Type>();
    let raised: Int64Array = amounts
        .iter()
        .map(|amount| amount.map(|n| n + 1_000))
        .collect();
    let mut columns: Vec<ArrayRef> = batch.columns().to_vec();
    columns[index] = Arc::new(raised);
    RecordBatch::try_new(batch.schema(), columns).unwrap()
}

impl DatabaseConnection for Faulty {
    fn connect_again(&mut self) -> Result<Box<dyn DatabaseConnection>, PortError> {
        self.inner.connect_again()
    }

    fn create_empty_table(
        &mut self,
        schema: Option<&str>,
        table: &str,
        columns: &[mergus_ports::ResultColumn],
    ) -> Result<(), PortError> {
        self.inner.create_empty_table(schema, table, columns)
    }

    fn execute(&mut self, sql: &SqlText, params: &[SqlValue]) -> Result<usize, PortError> {
        self.inner.execute(sql, params)
    }

    fn query_arrow(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<RecordBatch>, PortError> {
        let batches = self.inner.query_arrow(sql, params)?;
        self.meet(sql, params, batches)
    }

    fn describe(
        &mut self,
        sql: &SqlText,
        params: &[SqlValue],
    ) -> Result<Vec<mergus_ports::ResultColumn>, PortError> {
        self.inner.describe(sql, params)
    }

    fn append_arrow(&mut self, table: &str, batch: &RecordBatch) -> Result<(), PortError> {
        self.inner.append_arrow(table, batch)
    }

    fn attach_ducklake(
        &mut self,
        catalog: &mergus_ports::DuckLakeCatalog,
        access: &mergus_ports::DuckLakeAccess,
    ) -> Result<(), PortError> {
        self.inner.attach_ducklake(catalog, access)
    }

    fn load_extension(&mut self, extension: mergus_ports::Extension) -> Result<(), PortError> {
        self.inner.load_extension(extension)
    }

    fn loaded_extensions(&self) -> Vec<mergus_ports::LoadedExtension> {
        self.inner.loaded_extensions()
    }
}

/// `snapshot` and `results` without the loads that failed: their records, their results and
/// their place in the ranks of the loads that wrote each row (MG-REQ-0514). INV-04 is about
/// the rows, which no failed load wrote. With `uncounted`, the count of rows each load read
/// is left out too: a resumed load reads again from a source that served partial data or
/// changed rows.
pub fn comparable(snapshot: &mut Snapshot, results: &mut Vec<Option<String>>, uncounted: bool) {
    let failed: Vec<usize> = results
        .iter()
        .enumerate()
        .filter_map(|(at, result)| (result.as_deref() == Some("failed")).then_some(at))
        .collect();
    let rows = snapshot.0.iter_mut().flatten().chain(&mut snapshot.1);
    for row in rows {
        row.3 -= failed.iter().filter(|at| **at < row.3).count();
    }
    let mut at = 0;
    snapshot.2.retain(|_| {
        at += 1;
        !failed.contains(&(at - 1))
    });
    if uncounted {
        for load in &mut snapshot.2 {
            load.2 = 0;
        }
    }
    results.retain(|result| result.as_deref() != Some("failed"));
}
