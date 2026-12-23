//! The `StorageAdapter` trait.

use arrow::array::RecordBatchReader;

use crate::rows::replacing;
use crate::{AdapterError, Capabilities, PinRecipe, Retention, RowFilter, VersionRef, WriteMode};

/// A stream of Arrow record batches of one table, with its schema.
pub type BatchStream = Box<dyn RecordBatchReader + Send>;

/// The contract every storage adapter implements: exactly six operations (MG-REQ-0285), the
/// methods without a default body. [`read_rows_at`](Self::read_rows_at) and
/// [`write_rows`](Self::write_rows) are two of them on some rows (MG-REQ-0285.2), and
/// [`snapshot`](Self::snapshot) is a [`commit`](Self::commit) of no row (MG-REQ-0211.2).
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
    /// location, a credential or a secret value (MG-REQ-0298).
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
