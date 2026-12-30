// What the examples of the adapters that keep rows in memory share: a store, and rows of it.

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow::array::{ArrayRef, RecordBatch, RecordBatchIterator, StringArray};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, Deferred, HeldRows, PinRecipe, Retention, RowFilter,
    StorageAdapter, VersionRef, WriteMode,
};

/// A store in memory: the rows of each version, and those the next commit adds.
#[derive(Default)]
struct Memory {
    versions: Vec<Vec<(String, RecordBatch)>>,
    pending: Vec<(String, RecordBatch)>,
}

impl StorageAdapter for Memory {
    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn write(&mut self, table: &str, _: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
        for batch in data {
            self.pending.push((table.to_owned(), batch?));
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let mut rows = self.versions.last().cloned().unwrap_or_default();
        rows.append(&mut self.pending);
        self.versions.push(rows);
        Ok(VersionRef::new(self.versions.len().to_string()))
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.pending.clear();
        Ok(())
    }

    fn pin_recipe(&self, _: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        Ok(PinRecipe::new(version.as_str().to_owned()))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let index: Option<usize> = version.as_str().parse().ok();
        let rows = index.and_then(|index| self.versions.get(index.checked_sub(1)?));
        let rows = rows.into_iter().flatten().filter(|(name, _)| name == table);
        let batches: Vec<RecordBatch> = rows.map(|(_, batch)| batch.clone()).collect();
        let Some(schema) = batches.first().map(RecordBatch::schema) else {
            return Err(AdapterError::VersionUnavailable {
                table: table.to_owned(),
                version: version.clone(),
            });
        };
        let batches = batches.into_iter().map(Ok);
        Ok(Box::new(RecordBatchIterator::new(batches, schema)))
    }

    fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
        Ok(())
    }
}

/// One row of the table `source`.
fn row(source: &str) -> Result<RecordBatch, AdapterError> {
    let source: ArrayRef = Arc::new(StringArray::from(vec![source]));
    Ok(RecordBatch::try_from_iter([("source", source)])?)
}

/// `batch` as the data of a write.
fn data(batch: RecordBatch) -> BatchStream {
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

/// The number of rows of `found`.
fn count(found: BatchStream) -> Result<usize, AdapterError> {
    let batches = found.collect::<Result<Vec<_>, _>>()?;
    Ok(batches.iter().map(RecordBatch::num_rows).sum())
}

/// What answers the questions about `erp` in the table `loads`.
fn held() -> HeldRows {
    HeldRows::new(["loads"], ["source"], BTreeSet::from([vec!["erp".to_owned()]]))
}
