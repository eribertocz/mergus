//! The rows of `mergus.loads` of operations (MG-REQ-1102.2): each row of the
//! load registry a run commits (MG-REQ-0514) is kept as the row of its `load` journal line,
//! taken from what was written once it is committed. `table_name` is the registry's `table`,
//! `watermark` its `watermark_after`, `status` `succeeded` for `ok` and `failed` for `failed`,
//! and `finished_at` is `started_at` plus `duration_ms`.

use std::sync::{Arc, Mutex, PoisonError};

use arrow::array::{Array, Int64Array, RecordBatch, StringArray, TimestampMicrosecondArray};
use arrow::error::ArrowError;
use mergus_catalog::rfc3339;
use mergus_ports::Timestamp;
use serde_json::{Map, Value, json};

use crate::LoadRecord;
use crate::registry::row;

/// The rows of the committed registry rows, in the order they were committed.
pub(crate) type Committed = Arc<Mutex<Vec<Map<String, Value>>>>;

/// Adds to `committed` the rows of `batches`, registry rows a commit of the run wrote.
pub(crate) fn keep(committed: &Committed, batches: &[RecordBatch]) {
    let rows = batches.iter().flat_map(rows).map(|(_, row)| row);
    committed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend(rows);
}

/// Adds to `committed` the row of `record`, a load of which the store keeps none.
pub(crate) fn keep_record(committed: &Committed, record: &LoadRecord) -> Result<(), ArrowError> {
    keep(committed, &[row(record)?]);
    Ok(())
}

/// The `mergus.loads` rows of a batch of the registry, each with its `load_id`.
pub(crate) fn rows(batch: &RecordBatch) -> Vec<(String, Map<String, Value>)> {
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
    let (Some(ids), Some(source), Some(table), Some(mode), Some(after), Some(result)) = (
        text("load_id"),
        text("connection"),
        text("table"),
        text("mode"),
        text("watermark_after"),
        text("result"),
    ) else {
        return Vec::new();
    };
    let (Some(rows), Some(started), Some(duration)) =
        (integer("rows"), started, integer("duration_ms"))
    else {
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
    (0..batch.num_rows())
        .map(|row| (ids.value(row).to_owned(), columns.row(row)))
        .collect()
}

/// The columns of a batch of the registry that a row of `mergus.loads` takes.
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
    /// The `mergus.loads` row of the row `row`.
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
    use mergus_ports::Timestamp;
    use serde_json::json;

    use super::rows;
    use crate::registry::row;
    use crate::{LoadMode, LoadRecord, LoadResult};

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
    fn mg_req_0731_registry_rows_are_ops_loads_rows() {
        let found = rows(&row(&record(LoadResult::Ok)).unwrap());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "0190f5a0-0000-7000-8000-000000000000");
        assert_eq!(
            serde_json::Value::Object(found[0].1.clone()),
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
        let failed = rows(&row(&record(LoadResult::Failed)).unwrap());
        assert_eq!(failed[0].1["status"], "failed");
    }
}
