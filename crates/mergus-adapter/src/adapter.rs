//! The `StorageAdapter` trait.

use arrow::array::RecordBatchReader;

use mergus_contracts::text;

use crate::rows::replacing;
use crate::{AdapterError, Capabilities, PinRecipe, Retention, RowFilter, VersionRef, WriteMode};

/// A stream of Arrow record batches of one table, with its schema.
pub type BatchStream = Box<dyn RecordBatchReader + Send>;

/// The contract every storage adapter implements: exactly six operations (MG-REQ-0285), the
/// methods without a default body. [`read_rows_at`](Self::read_rows_at) and
/// [`write_rows`](Self::write_rows) are two of them on some rows (MG-REQ-0285.2), and
/// [`snapshot`](Self::snapshot) is a [`commit`](Self::commit) of no row (MG-REQ-0211.2).
///
/// ```
/// use std::collections::BTreeMap;
/// use std::sync::Arc;
///
/// use arrow::array::{ArrayRef, Int64Array, RecordBatch, RecordBatchIterator};
/// use mergus_adapter::{
///     AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
///     Versioning, WriteMode,
/// };
///
/// /// An adapter that keeps every version of its tables in memory.
/// #[derive(Default)]
/// struct Memory {
///     pending: BTreeMap<String, RecordBatch>,
///     versions: Vec<BTreeMap<String, RecordBatch>>,
/// }
///
/// impl StorageAdapter for Memory {
///     fn capabilities(&self) -> Capabilities {
///         Capabilities {
///             versioning: Versioning::Native,
///             multi_table_transactions: true,
///             write_modes: vec![WriteMode::Replace],
///             ..Capabilities::default()
///         }
///     }
///
///     fn write(
///         &mut self,
///         table: &str,
///         _mode: WriteMode,
///         data: BatchStream,
///     ) -> Result<(), AdapterError> {
///         let schema = data.schema();
///         let batches = data.collect::<Result<Vec<_>, _>>()?;
///         let rows = arrow::compute::concat_batches(&schema, &batches)?;
///         self.pending.insert(table.to_owned(), rows);
///         Ok(())
///     }
///
///     fn commit(&mut self) -> Result<VersionRef, AdapterError> {
///         let mut tables = self.versions.last().cloned().unwrap_or_default();
///         tables.append(&mut self.pending);
///         self.versions.push(tables);
///         Ok(VersionRef::new(self.versions.len().to_string()))
///     }
///
///     fn discard(&mut self) -> Result<(), AdapterError> {
///         self.pending.clear();
///         Ok(())
///     }
///
///     fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
///         let version = version.as_str();
///         Ok(PinRecipe::new(format!(
///             r#"{{"format":"memory","table":"{table}","version":"{version}"}}"#
///         )))
///     }
///
///     fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
///         let index = version.as_str().parse::<usize>().ok();
///         let batch = index
///             .and_then(|index| self.versions.get(index.checked_sub(1)?)?.get(table))
///             .cloned()
///             .ok_or_else(|| AdapterError::VersionUnavailable {
///                 table: table.to_owned(),
///                 version: version.clone(),
///             })?;
///         let schema = batch.schema();
///         Ok(Box::new(RecordBatchIterator::new([Ok(batch)], schema)))
///     }
///
///     fn expire(&mut self, _retention: &Retention) -> Result<(), AdapterError> {
///         Ok(())
///     }
/// }
///
/// let ids: ArrayRef = Arc::new(Int64Array::from(vec![1, 2]));
/// let batch = RecordBatch::try_from_iter([("id", ids)])?;
/// let schema = batch.schema();
/// let stream = Box::new(RecordBatchIterator::new([Ok(batch.clone())], schema));
///
/// let mut memory = Memory::default();
/// memory.write("orders", WriteMode::Replace, stream)?;
/// let version = memory.commit()?;
/// let read = memory.read_at("orders", &version)?.collect::<Result<Vec<_>, _>>()?;
/// assert_eq!(read, [batch]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait StorageAdapter: Send {
    /// Declares what the adapter implements, and nothing more (MG-REQ-0287).
    fn capabilities(&self) -> Capabilities;

    /// Writes the Arrow stream `data` to `table` with the write `mode`. Nothing is visible
    /// before [`commit`](Self::commit).
    ///
    /// Every column of the stream the table lacks is added to it, nullable, NULL in the rows
    /// written before; a column the stream lacks stays, NULL in the new rows
    /// (MG-REQ-0285.1).
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the stream or the storage fails.
    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError>;

    /// Commits everything written and returns the reference of the new data version.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the storage cannot commit.
    fn commit(&mut self) -> Result<VersionRef, AdapterError>;

    /// Forgets everything written and not committed: no later commit holds it.
    ///
    /// The default fails, and nothing more is committed through the adapter after it: one that
    /// implements this method can still record the load that failed.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the storage cannot release it.
    fn discard(&mut self) -> Result<(), AdapterError> {
        Err(AdapterError::Storage(Box::new(text!(
            "adapter-cannot-discard"
        ))))
    }

    /// From the next [`StorageAdapter::commit`] on, and in the same transaction, a reader that
    /// knows no manifest finds the table `physical` as `name` (MG-REQ-0544.1): at `version`, or
    /// as it is after each write with `None`.
    ///
    /// The default does nothing: it is meant for a storage whose tables have only their physical
    /// name.
    ///
    /// # Errors
    ///
    /// Returns [`AdapterError`] when the storage cannot name it.
    fn name_table(
        &mut self,
        name: &str,
        physical: &str,
        version: Option<&VersionRef>,
    ) -> Result<(), AdapterError> {
        let _ = (name, physical, version);
        Ok(())
    }

    /// Commits a version of its own that changes no row of any table, and returns its
    /// reference, which no commit returned before (MG-REQ-0211.2). Nothing is written and not
    /// committed when it is called.
    ///
    /// The default commits nothing. An adapter whose storage then returns the version it is
    /// already at MUST implement it.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the storage cannot commit.
    fn snapshot(&mut self) -> Result<VersionRef, AdapterError> {
        self.commit()
    }

    /// Describes how to read `table` pinned at `version`. The recipe is stored in the
    /// manifest: the canonical JSON of exactly `format`, `table` and `version`, never a
    /// location, a credential or a secret value (MG-REQ-0298). `version` may be
    /// [`VersionRef::next`]: the recipe is then the one the next commit makes true.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the version is unknown to the storage.
    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError>;

    /// Reads `table` as it was at `version`, for checks, summaries and comparisons.
    ///
    /// The stream returns its batches as the storage produces them: it never collects the
    /// version, so the memory it holds is bounded by a batch and the storage's own buffers,
    /// never by the size of the table (MG-REQ-0279). A failure of the storage after the first
    /// batch is an error of the stream, never its end.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the table or the version cannot be read.
    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError>;

    /// [`read_at`](Self::read_at) of the rows of `table` that `rows` selects, and no other
    /// (MG-REQ-0285.2). The stream gives them as the storage finds them, without collecting
    /// them; a batch with no row is not given.
    ///
    /// The default reads the whole version and keeps the rows as they pass. An adapter whose
    /// storage can find them itself SHOULD implement it, so that the work grows with the rows
    /// selected and not with the table.
    ///
    /// # Errors
    ///
    /// Fails as [`read_at`](Self::read_at) does, and with [`AdapterError::Arrow`] when the
    /// table lacks a column of `rows`.
    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        rows.select(self.read_at(table, version)?)
    }

    /// [`write`](Self::write) that replaces the rows of given keys and changes no other
    /// (MG-REQ-0285.2): the rows of `table` whose key, its columns `key`, is one of the rows of
    /// `replaced` leave it, and the rows of `data` enter it. `replaced` holds at least the
    /// columns `key`. Nothing is visible before [`commit`](Self::commit), and the columns of
    /// `data` that `table` lacks are added to it, as `write` does.
    ///
    /// `version` is the version `table` is at, `None` before the first commit; no other write
    /// of `table` is part of the same commit.
    ///
    /// The default rewrites the table with [`WriteMode::Replace`] and holds the keys replaced
    /// in memory. An adapter whose storage can replace rows itself SHOULD implement it.
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when a stream or the storage fails, or when `replaced` or
    /// `table` lacks a column of `key`.
    fn write_rows(
        &mut self,
        table: &str,
        version: Option<&VersionRef>,
        key: &[String],
        replaced: BatchStream,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let held = match version.map(|version| self.read_at(table, version)) {
            Some(Ok(held)) => replacing(held, key, replaced, data)?,
            // The table is not in the version yet: it has no row to replace.
            None | Some(Err(AdapterError::VersionUnavailable { .. })) => data,
            Some(Err(error)) => return Err(error),
        };
        self.write(table, WriteMode::Replace, held)
    }

    /// Deletes old versions, never one in [`Retention::live`] or inside
    /// [`Retention::rollback_window`].
    ///
    /// # Errors
    ///
    /// Returns an [`AdapterError`] when the storage cannot delete.
    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError>;
}
