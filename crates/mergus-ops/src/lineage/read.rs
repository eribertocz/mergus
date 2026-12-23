//! What `mergus lineage` reads from the ops tables: the `ops.lineage` rows of the run that
//! published each model's entry, and the newest succeeded load of a raw table before a run
//! (MG-REQ-1122.2, MG-REQ-1122.3).

use std::collections::BTreeMap;

use arrow::array::{Array, Int64Array, RecordBatch, StringArray};
use mergus_contracts::generated::mergus_lineage_v1::Version;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{SqlText, SqlValue, sql};

use crate::error::OpsError;
use crate::store::OpsStore;

/// The `ops.lineage` rows of the newest run of an environment that published, not started
/// after the run of a manifest, and recorded lineage for each model (MG-REQ-1122.2): its
/// model, its run and when it started, then each row. A run the ops tables no longer hold is
/// replaced by the given instant.
const READINGS: SqlText = sql!(
    "WITH reading AS (SELECT model, run_id, started_at FROM (\
 SELECT l.model, l.run_id, r.started_at, row_number() OVER (PARTITION BY l.model \
 ORDER BY r.started_at DESC, l.run_id DESC) AS newest \
 FROM (SELECT DISTINCT model, run_id FROM lineage) l JOIN runs r ON r.run_id = l.run_id \
 WHERE r.environment = ? AND r.manifest_id IS NOT NULL AND r.started_at <= coalesce(\
 (SELECT started_at FROM runs WHERE run_id = ?), CAST(? AS TIMESTAMP))) AS c \
 WHERE newest = 1) \
 SELECT l.model, l.run_id, strftime(g.started_at, '%Y-%m-%d %H:%M:%S.%f'), l.column_name, \
 l.input_table, l.input_column FROM lineage l \
 JOIN reading g ON g.model = l.model AND g.run_id = l.run_id \
 ORDER BY l.model, l.column_name, l.input_table, l.input_column"
);

/// The newest `ops.loads` row with status `succeeded` of the raw table `<source>__<table>`
/// that a run wrote or that finished before that run started: its run, when it finished, its
/// rows (MG-REQ-1122.3).
const NEWEST_LOAD: SqlText = sql!(
    "SELECT run_id, strftime(finished_at, '%Y-%m-%dT%H:%M:%S.%gZ'), rows \
 FROM loads WHERE status = 'succeeded' AND source || '__' || table_name = ? \
 AND (run_id = ? OR finished_at < CAST(? AS TIMESTAMP)) \
 ORDER BY finished_at DESC, run_id DESC LIMIT 1"
);

/// The prefix of a raw table, as a model's references name it.
pub(super) const RAW: &str = "raw.";

/// One `ops.lineage` row: a column of the model, or the whole model, reads an input table or
/// one of its columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    /// The column of the model; `None` for the whole model.
    pub(super) column: Option<String>,
    /// The input table: a model, or a raw table as `raw.<table>`.
    pub(super) input: String,
    /// The column of the input; `None` for the whole input.
    pub(super) input_column: Option<String>,
}

/// The run that reads a table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Reader {
    /// The run.
    pub(super) run_id: String,
    /// When it started, as DuckDB reads a timestamp back.
    pub(super) started_at: String,
}

/// The lineage a model's entry was published with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Reading {
    /// Its run.
    pub(super) reader: Reader,
    /// Its rows.
    pub(super) rows: Vec<Row>,
}

/// The reading of each model, by model, for the environment and the run of `manifest`.
pub(super) fn readings(
    store: &mut OpsStore,
    manifest: &MergusManifest,
) -> Result<BTreeMap<String, Reading>, OpsError> {
    let params = [
        SqlValue::Text(manifest.environment.clone()),
        SqlValue::Text(manifest.run_id.clone()),
        SqlValue::Text(manifest.published_at.clone()),
    ];
    let batches = store
        .connection()
        .query_arrow(&READINGS, &params)
        .map_err(|source| store.failed(source))?;
    let mut readings: BTreeMap<String, Reading> = BTreeMap::new();
    for batch in &batches {
        let columns: Vec<&StringArray> = (0..6).filter_map(|index| text(batch, index)).collect();
        let [models, runs, started, column, input, input_column] = columns.as_slice() else {
            continue;
        };
        for row in (0..batch.num_rows()).filter(|row| models.is_valid(*row)) {
            let reading = readings.entry(models.value(row).to_owned()).or_default();
            reading.reader = Reader {
                run_id: runs.value(row).to_owned(),
                started_at: started.value(row).to_owned(),
            };
            reading.rows.push(Row {
                column: value(column, row),
                input: input.value(row).to_owned(),
                input_column: value(input_column, row),
            });
        }
    }
    Ok(readings)
}

/// The version of the raw table `raw.<table>` that the run `reader` read: the newest succeeded
/// load that it wrote or that finished before it started, or `None`.
pub(super) fn raw_version(
    store: &mut OpsStore,
    table: &str,
    reader: &Reader,
) -> Result<Option<Version>, OpsError> {
    let params = [
        SqlValue::Text(table.strip_prefix(RAW).unwrap_or(table).to_owned()),
        SqlValue::Text(reader.run_id.clone()),
        SqlValue::Text(reader.started_at.clone()),
    ];
    let batches = store
        .connection()
        .query_arrow(&NEWEST_LOAD, &params)
        .map_err(|source| store.failed(source))?;
    for batch in &batches {
        let rows = batch
            .columns()
            .get(2)
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>());
        if let (Some(runs), Some(finished), Some(rows)) = (text(batch, 0), text(batch, 1), rows)
            && batch.num_rows() > 0
        {
            return Ok(Some(Version {
                data_version: None,
                run_id: value(runs, 0),
                finished_at: value(finished, 0),
                rows: rows.is_valid(0).then(|| rows.value(0)),
            }));
        }
    }
    Ok(None)
}

/// The text column `index` of `batch`.
fn text(batch: &RecordBatch, index: usize) -> Option<&StringArray> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
}

/// The value of `column` at `row`, `None` when null.
fn value(column: &StringArray, row: usize) -> Option<String> {
    column.is_valid(row).then(|| column.value(row).to_owned())
}
