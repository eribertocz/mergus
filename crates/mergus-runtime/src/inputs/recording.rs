//! The rows of `ops.loads` of the ops tables (MG-REQ-1102.2, decision 0137): each row of the
//! load registry a run commits (MG-REQ-0514) is kept as the row of its `load` journal line,
//! once committed. `table_name` is the registry's `table`, `watermark` its `watermark_after`,
//! `status` `succeeded` for `ok` and `failed` for `failed`, and `finished_at` is `started_at`
//! plus `duration_ms`.

use std::sync::{Arc, Mutex, PoisonError};

use arrow::array::{
    Array, Int64Array, RecordBatch, RecordBatchIterator, StringArray, TimestampMicrosecondArray,
};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    WriteMode,
};
use mergus_catalog::rfc3339;
use mergus_ports::Timestamp;
use serde_json::{Map, Value, json};

use crate::registry::LOADS;

/// The rows of the committed registry rows, in the order they were committed.
pub(crate) type Committed = Arc<Mutex<Vec<Map<String, Value>>>>;

/// The adapter of the ops zone, keeping the rows written to the registry.
pub(crate) struct Recording<'a> {
    inner: Box<dyn StorageAdapter + 'a>,
    staged: Vec<Map<String, Value>>,
    committed: Committed,
}

impl<'a> Recording<'a> {
    /// Wraps `inner`, keeping the committed rows in `committed`.
    pub(crate) fn new(inner: Box<dyn StorageAdapter + 'a>, committed: Committed) -> Self {
        Self {
            inner,
            staged: Vec::new(),
            committed,
        }
    }
}

/// `stores`, whose ops adapter keeps the rows of the registry rows it commits, and those
/// rows.
pub(crate) fn recorded(stores: super::InputStores<'_>) -> (super::InputStores<'_>, Committed) {
    let committed = Committed::default();
    let ops = Box::new(Recording::new(stores.ops, Arc::clone(&committed)));
    (super::InputStores { ops, ..stores }, committed)
}

impl StorageAdapter for Recording<'_> {
    fn capabilities(&self) -> Capabilities {
        self.inner.capabilities()
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        if table != LOADS {
            return self.inner.write(table, mode, data);
        }
        let schema = data.schema();
        let batches: Vec<RecordBatch> = data
            .collect::<Result<_, _>>()
            .map_err(|error| AdapterError::Storage(Box::new(error)))?;
        let rows: Vec<Map<String, Value>> = batches.iter().flat_map(rows).collect();
        let stream = RecordBatchIterator::new(batches.into_iter().map(Ok), schema);
        self.inner.write(table, mode, Box::new(stream))?;
        self.staged.extend(rows);
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let committed = self.inner.commit();
        let staged = std::mem::take(&mut self.staged);
        if committed.is_ok() {
            self.committed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(staged);
        }
        committed
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.inner.pin_recipe(table, version)
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.inner.read_at(table, version)
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.inner.expire(retention)
    }
}

/// The `ops.loads` rows of a batch of the registry.
fn rows(batch: &RecordBatch) -> Vec<Map<String, Value>> {
    let text = |name: &str| {
        batch
            .column_by_name(name)
            .and_then(|column| column.as_any().downcast_ref::<StringArray>())
    };
    let integer = |name: &str| {
        batch
            .column_by_name(name)
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>())
    };
    let started = batch
        .column_by_name("started_at")
        .and_then(|column| column.as_any().downcast_ref::<TimestampMicrosecondArray>());
    let (Some(source), Some(table), Some(mode), Some(rows), Some(after), Some(result)) = (
        text("source"),
        text("table"),
        text("mode"),
        integer("rows"),
        text("watermark_after"),
        text("result"),
    ) else {
        return Vec::new();
    };
    let (Some(started), Some(duration)) = (started, integer("duration_ms")) else {
        return Vec::new();
    };
    let columns = Columns {
        source,
        table,
        mode,
        rows,
        after,
        result,
        started,
        duration,
    };
    (0..batch.num_rows()).map(|row| columns.row(row)).collect()
}

/// The columns of a batch of the registry that a row of `ops.loads` takes.
struct Columns<'c> {
    source: &'c StringArray,
    table: &'c StringArray,
    mode: &'c StringArray,
    rows: &'c Int64Array,
    after: &'c StringArray,
    result: &'c StringArray,
    started: &'c TimestampMicrosecondArray,
    duration: &'c Int64Array,
}

impl Columns<'_> {
    /// The `ops.loads` row of the row `row`.
    fn row(&self, row: usize) -> Map<String, Value> {
        let at = |micros: i64| rfc3339(Timestamp::from_unix_nanos(i128::from(micros) * 1_000));
        let status = if self.result.value(row) == "ok" {
            "succeeded"
        } else {
            "failed"
        };
        let started_at = self.started.value(row);
        let finished_at = started_at.saturating_add(self.duration.value(row).saturating_mul(1_000));
        let watermark = self
            .after
            .is_valid(row)
            .then(|| self.after.value(row).to_owned());
        let value = json!({
            "source": self.source.value(row),
            "table_name": self.table.value(row),
            "mode": self.mode.value(row),
            "rows": self.rows.value(row),
            "watermark": watermark,
            "status": status,
            "started_at": at(started_at),
            "finished_at": at(finished_at),
        });
        match value {
            Value::Object(map) => map,
            _ => Map::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use mergus_adapter::{
        AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
        Versioning, WriteMode,
    };
    use mergus_ports::Timestamp;
    use serde_json::json;

    use super::{Committed, Recording};
    use crate::{LoadMode, LoadRecord, LoadResult, record_load};

    /// An adapter that takes every write and fails the commits `fail` says.
    struct Taking {
        fail: bool,
    }

    impl StorageAdapter for Taking {
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                versioning: Versioning::Native,
                multi_table_transactions: true,
                concurrent_clients: false,
                exact_types: Vec::new(),
                write_modes: Vec::new(),
            }
        }

        fn write(&mut self, _: &str, _: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
            data.for_each(drop);
            Ok(())
        }

        fn commit(&mut self) -> Result<VersionRef, AdapterError> {
            if self.fail {
                Err(AdapterError::Storage("refused".into()))
            } else {
                Ok(VersionRef::new("1"))
            }
        }

        fn pin_recipe(&self, _: &str, _: &VersionRef) -> Result<PinRecipe, AdapterError> {
            Err(AdapterError::Storage("unused".into()))
        }

        fn read_at(&self, _: &str, _: &VersionRef) -> Result<BatchStream, AdapterError> {
            Err(AdapterError::Storage("unused".into()))
        }

        fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
            Ok(())
        }
    }

    fn record(result: LoadResult) -> LoadRecord {
        LoadRecord {
            load_id: "0190f5a0-0000-7000-8000-000000000000".to_owned(),
            source: "erp".to_owned(),
            table: "orders".to_owned(),
            mode: LoadMode::Incremental,
            rows: 0,
            watermark_before: Some("5".to_owned()),
            watermark_after: Some("9".to_owned()),
            started_at: Timestamp::from_unix_nanos(1_800_000_000_000_000_000),
            duration_ms: 1_500,
            result,
            error_code: None,
            deletes_checked_at: None,
        }
    }

    #[test]
    fn mg_req_0731_committed_registry_rows_are_ops_loads_rows() {
        let committed = Committed::default();
        let mut ops = Recording::new(Box::new(Taking { fail: false }), Arc::clone(&committed));
        record_load(&mut ops, &record(LoadResult::Ok)).unwrap();
        record_load(&mut ops, &record(LoadResult::Failed)).unwrap();
        let rows = committed.lock().unwrap().clone();
        assert_eq!(
            serde_json::Value::Object(rows[0].clone()),
            json!({
                "source": "erp",
                "table_name": "orders",
                "mode": "incremental",
                "rows": 0,
                "watermark": "9",
                "status": "succeeded",
                "started_at": "2027-01-15T08:00:00.000Z",
                "finished_at": "2027-01-15T08:00:01.500Z",
            })
        );
        assert_eq!(rows[1]["status"], "failed");
        // A row whose commit fails is not a row of `ops.loads`.
        let refused = Committed::default();
        let mut ops = Recording::new(Box::new(Taking { fail: true }), Arc::clone(&refused));
        assert!(record_load(&mut ops, &record(LoadResult::Ok)).is_err());
        assert!(refused.lock().unwrap().is_empty());
    }
}
