//! An adapter whose commits wait: many small appends of one process are written together, in
//! one commit (MG-REQ-1355.2).

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::compute::concat_batches;

use crate::{
    AdapterError, BatchStream, Capabilities, HeldRows, PinRecipe, Retention, RowFilter,
    StorageAdapter, VersionRef, WriteMode,
};

/// `adapter`, with the rows appended to the tables of `held` kept in memory until a commit
/// writes something else, which takes them along, or until [`Deferred::flush`]. A `commit` of
/// such rows alone writes nothing and returns the version before, unless there is none yet;
/// they are read back with those of `held` as committed ones, and a crash loses them.
pub struct Deferred<'a> {
    adapter: Box<dyn StorageAdapter + 'a>,
    held: HeldRows,
    /// The latest version; `None` before the first commit.
    version: Option<VersionRef>,
    /// The rows written and not flushed, each batch with its table, in order.
    pending: Vec<(String, RecordBatch)>,
    /// How many of `pending` a `commit` was already asked for.
    kept: usize,
    /// The rows that take the place of others in those tables, since the last commit.
    replaced: Vec<Rewrite>,
    /// Whether something else was written since the last commit.
    written: bool,
    /// The rows flushed since [`Deferred::take_committed`], one batch per table of a commit.
    committed: Vec<(String, RecordBatch)>,
}

/// Rows of a table that take the place of others, as [`StorageAdapter::write_rows`] takes them.
struct Rewrite {
    table: String,
    version: Option<VersionRef>,
    key: Vec<String>,
    replaced: RecordBatch,
    rows: RecordBatch,
}

impl<'a> Deferred<'a> {
    /// `adapter` at `version`, whose rows about some keys are read once, by `held`.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let deferred = Deferred::new(Box::new(Memory::default()), None, held());
    /// assert_eq!(deferred.version(), None);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn new(
        adapter: Box<dyn StorageAdapter + 'a>,
        version: Option<VersionRef>,
        held: HeldRows,
    ) -> Self {
        Self {
            adapter,
            held,
            version,
            pending: Vec::new(),
            kept: 0,
            replaced: Vec::new(),
            written: false,
            committed: Vec::new(),
        }
    }

    /// The latest version; `None` before the first commit.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut deferred = Deferred::new(Box::new(Memory::default()), None, held());
    /// deferred.write("loads", WriteMode::Append, data(row("erp")?))?;
    /// deferred.flush()?;
    /// assert_eq!(deferred.version(), Some(VersionRef::new("1")));
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn version(&self) -> Option<VersionRef> {
        self.version.clone()
    }

    /// Whether rows wait for a commit.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut deferred = Deferred::new(Box::new(Memory::default()), None, held());
    /// assert!(!deferred.waits());
    /// deferred.write("loads", WriteMode::Append, data(row("erp")?))?;
    /// assert!(deferred.waits());
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn waits(&self) -> bool {
        self.written || !self.pending.is_empty()
    }

    /// The rows committed since the last call, each batch with its table, in order.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut deferred = Deferred::new(Box::new(Memory::default()), None, held());
    /// deferred.write("loads", WriteMode::Append, data(row("erp")?))?;
    /// assert!(deferred.take_committed().is_empty());
    /// deferred.flush()?;
    /// assert_eq!(deferred.take_committed(), [("loads".to_owned(), row("erp")?)]);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn take_committed(&mut self) -> Vec<(String, RecordBatch)> {
        std::mem::take(&mut self.committed)
    }

    /// Writes the rows kept, those of each table as one batch, in one commit with what else was
    /// written; does nothing when there is none.
    ///
    /// # Errors
    ///
    /// Fails when they cannot be written or committed. The rows of earlier commits wait for the
    /// next one; the others are forgotten.
    ///
    /// ```
    /// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/adapter/example.rs"));
    /// # fn main() -> Result<(), AdapterError> {
    /// let mut deferred = Deferred::new(Box::new(Memory::default()), None, held());
    /// for source in ["erp", "crm"] {
    ///     deferred.write("loads", WriteMode::Append, data(row(source)?))?;
    /// }
    /// deferred.flush()?;
    /// // One commit, of one batch of both rows.
    /// let committed = deferred.take_committed();
    /// assert_eq!(committed.len(), 1);
    /// assert_eq!(committed[0].1.num_rows(), 2);
    /// # Ok(())
    /// # }
    /// ```
    pub fn flush(&mut self) -> Result<(), AdapterError> {
        if self.pending.is_empty() && !self.written {
            return Ok(());
        }
        match self.commit_all() {
            Ok(mut written) => {
                self.pending.clear();
                self.kept = 0;
                self.replaced.clear();
                self.written = false;
                self.committed.append(&mut written);
                Ok(())
            }
            Err(error) => {
                // The failure of the commit is the one to report.
                self.discard().ok();
                Err(error)
            }
        }
    }

    /// Writes the rows kept and commits; returns them, one batch for each table.
    fn commit_all(&mut self) -> Result<Vec<(String, RecordBatch)>, AdapterError> {
        let mut tables: Vec<(&String, Vec<&RecordBatch>)> = Vec::new();
        for (table, batch) in &self.pending {
            match tables.iter_mut().find(|(name, _)| *name == table) {
                Some((_, batches)) => batches.push(batch),
                None => tables.push((table, vec![batch])),
            }
        }
        let mut written = Vec::new();
        for (table, batches) in tables {
            let Some(schema) = batches.first().map(|batch| batch.schema()) else {
                continue;
            };
            let rows = concat_batches(&schema, batches)?;
            self.adapter
                .write(table, WriteMode::Append, stream(&rows))?;
            written.push((table.clone(), rows));
        }
        for rewrite in &self.replaced {
            let (replaced, rows) = (stream(&rewrite.replaced), stream(&rewrite.rows));
            let (table, version) = (&rewrite.table, rewrite.version.as_ref());
            self.adapter
                .write_rows(table, version, &rewrite.key, replaced, rows)?;
            written.push((table.clone(), rewrite.rows.clone()));
        }
        let version = self.adapter.commit()?;
        if !self.replaced.is_empty() || !follows(self.version.as_ref(), &version) {
            self.held.forget();
        }
        self.version = Some(version);
        Ok(written)
    }
}

/// `rows` as a stream.
fn stream(rows: &RecordBatch) -> BatchStream {
    let schema = rows.schema();
    Box::new(RecordBatchIterator::new([Ok(rows.clone())], schema))
}

/// The rows of `rows` as one batch.
fn batch_of(rows: BatchStream) -> Result<RecordBatch, AdapterError> {
    let schema = rows.schema();
    let batches = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(concat_batches(&schema, &batches)?)
}

/// Whether `version` is the one after `last`, so that no other process committed between them.
/// Versions that are not numbers do not say, and count as following.
fn follows(last: Option<&VersionRef>, version: &VersionRef) -> bool {
    let number = |version: &VersionRef| version.as_str().parse::<i64>().ok();
    match (last.map(number), number(version)) {
        (Some(Some(last)), Some(version)) => version == last.saturating_add(1),
        _ => true,
    }
}

impl StorageAdapter for Deferred<'_> {
    fn capabilities(&self) -> Capabilities {
        self.adapter.capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        if mode != WriteMode::Append || !self.held.holds(table) {
            self.written = true;
            return self.adapter.write(table, mode, data);
        }
        for batch in data {
            let batch = batch?;
            self.held.wrote(table, &batch)?;
            self.pending.push((table.to_owned(), batch));
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        if let (Some(version), false) = (&self.version, self.written) {
            self.kept = self.pending.len();
            return Ok(version.clone());
        }
        // There is no version to give before the first commit.
        self.flush()?;
        match &self.version {
            Some(version) => Ok(version.clone()),
            None => self.adapter.commit(),
        }
    }

    fn write_rows(
        &mut self,
        table: &str,
        version: Option<&VersionRef>,
        key: &[String],
        replaced: BatchStream,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.written = true;
        if !self.held.holds(table) {
            return self.adapter.write_rows(table, version, key, replaced, data);
        }
        // After the rows kept, which it can take the place of.
        self.replaced.push(Rewrite {
            table: table.to_owned(),
            version: version.cloned(),
            key: key.to_vec(),
            replaced: batch_of(replaced)?,
            rows: batch_of(data)?,
        });
        Ok(())
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.pending.truncate(self.kept);
        self.replaced.clear();
        self.held.forget();
        self.written = false;
        self.adapter.discard()
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.adapter.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.adapter.read_at(table, version)
    }

    fn read_rows_at(
        &self,
        table: &str,
        version: &VersionRef,
        rows: &RowFilter,
    ) -> Result<BatchStream, AdapterError> {
        self.held
            .read_with(&*self.adapter, (table, version), rows, &self.pending)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.adapter.expire(retention)
    }
}
