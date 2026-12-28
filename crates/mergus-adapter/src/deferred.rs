//! An adapter whose commits wait: many small appends of one process are written together, in
//! one commit (MG-REQ-1355.2).

use arrow::array::{RecordBatch, RecordBatchIterator};
use arrow::compute::concat_batches;
use mergus_contracts::text;

use crate::{
    AdapterError, BatchStream, Capabilities, HeldRows, PinRecipe, Retention, RowFilter,
    StorageAdapter, VersionRef, WriteMode,
};

/// `adapter`, with every row appended kept in memory until [`Deferred::flush`]. A `commit`
/// writes nothing and returns the version before, unless there is none yet; the rows not
/// flushed are read back with those of `held` as committed ones, and a crash loses them. Only
/// appends wait: any other mode of `write` fails.
pub struct Deferred<'a> {
    adapter: Box<dyn StorageAdapter + 'a>,
    held: HeldRows,
    /// The latest version; `None` before the first commit.
    version: Option<VersionRef>,
    /// The rows written and not flushed, each batch with its table, in order.
    pending: Vec<(String, RecordBatch)>,
    /// The rows flushed since [`Deferred::take_committed`], one batch per table of a commit.
    committed: Vec<(String, RecordBatch)>,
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

    /// Writes the rows kept in one commit, those of each table as one batch; does nothing when
    /// there is none.
    ///
    /// # Errors
    ///
    /// Fails when they cannot be written or committed; they are not tried again.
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
        let pending = std::mem::take(&mut self.pending);
        if pending.is_empty() {
            return Ok(());
        }
        let mut tables: Vec<(String, Vec<RecordBatch>)> = Vec::new();
        for (table, batch) in pending {
            match tables.iter_mut().find(|(name, _)| *name == table) {
                Some((_, batches)) => batches.push(batch),
                None => tables.push((table, vec![batch])),
            }
        }
        let mut written = Vec::new();
        for (table, batches) in tables {
            let Some(schema) = batches.first().map(RecordBatch::schema) else {
                continue;
            };
            let rows = concat_batches(&schema, &batches)?;
            let stream = Box::new(RecordBatchIterator::new([Ok(rows.clone())], schema));
            self.adapter.write(&table, WriteMode::Append, stream)?;
            written.push((table, rows));
        }
        let version = self.adapter.commit()?;
        if !follows(self.version.as_ref(), &version) {
            self.held.forget();
        }
        self.version = Some(version);
        self.committed.append(&mut written);
        Ok(())
    }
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
        if mode != WriteMode::Append {
            return Err(AdapterError::Storage(Box::new(text!(
                "adapter-only-append"
            ))));
        }
        for batch in data {
            let batch = batch?;
            self.held.wrote(table, &batch)?;
            self.pending.push((table.to_owned(), batch));
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        if let Some(version) = &self.version {
            return Ok(version.clone());
        }
        // There is no version to give before the first commit.
        self.flush()?;
        match &self.version {
            Some(version) => Ok(version.clone()),
            None => self.adapter.commit(),
        }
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
