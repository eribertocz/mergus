//! What `mergus diff` reads from the ops tables: the status of each test in the run that
//! published each manifest (MG-REQ-1221.6), and the duration of each model's steps in the run
//! that published `to` (MG-REQ-1221.7).

use mergus_contracts::{Text, Told};
use std::collections::BTreeMap;

use arrow::array::{Array, Int64Array, StringArray};
use arrow::record_batch::RecordBatch;
use mergus_ops::OpsStore;
use mergus_ports::{SqlText, SqlValue, sql};

use super::{Compared, DiffError, DiffPorts, DiffProject, unreadable};

/// The status of each test of the run bound first, by model and test; a test recorded twice
/// keeps its last row.
const QUALITY: SqlText = sql!(
    "SELECT model, test, status FROM quality WHERE run_id = ? \
 ORDER BY recorded_at, model, test"
);

/// The sum of the `duration_ms` of the steps of each model in the run bound first.
const DURATIONS: SqlText = sql!(
    "SELECT model, CAST(sum(duration_ms) AS BIGINT) FROM steps \
 WHERE run_id = ? AND duration_ms IS NOT NULL GROUP BY model ORDER BY model"
);

/// The ops rows of the runs that published the two manifests.
#[derive(Debug, Default)]
pub(super) struct OpsRuns {
    /// The status of each test in the run that published `from`, by model and test.
    pub(super) from_quality: BTreeMap<(String, String), String>,
    /// The status of each test in the run that published `to`, by model and test.
    pub(super) to_quality: BTreeMap<(String, String), String>,
    /// The duration of the steps of each model in the run that published `to`, in
    /// milliseconds.
    pub(super) to_durations: BTreeMap<String, i64>,
}

impl OpsRuns {
    /// Reads the rows of the runs of `older` and `newer`; none without an ops database,
    /// which is then not created.
    pub(super) fn read(
        ports: &DiffPorts<'_>,
        project: &DiffProject<'_>,
        older: &Compared,
        newer: &Compared,
    ) -> Result<Self, DiffError> {
        let failed = |reason: Text| unreadable(&newer.environment, reason);
        let path = project.ops.database();
        if !ports
            .files
            .exists(&path)
            .map_err(|error| failed(error.text()))?
        {
            return Ok(Self::default());
        }
        let mut store = OpsStore::open(ports.ops_database, ports.files, project.ops)
            .map_err(|error| failed(error.text()))?;
        let mut query = |sql: &SqlText, run_id: &str| {
            store
                .connection()
                .query_arrow(sql, &[SqlValue::Text(run_id.to_owned())])
                .map_err(|error| failed(error.text()))
        };
        let from_quality = statuses(&query(&QUALITY, &older.manifest.run_id)?);
        let to_quality = statuses(&query(&QUALITY, &newer.manifest.run_id)?);
        let to_durations = durations(&query(&DURATIONS, &newer.manifest.run_id)?);
        Ok(Self {
            from_quality,
            to_quality,
            to_durations,
        })
    }
}

/// The text column `index` of `batch`.
fn text(batch: &RecordBatch, index: usize) -> Option<&StringArray> {
    batch
        .columns()
        .get(index)
        .and_then(|column| column.as_any().downcast_ref::<StringArray>())
}

/// The status of each test of the rows of [`QUALITY`], by model and test.
fn statuses(batches: &[RecordBatch]) -> BTreeMap<(String, String), String> {
    let mut found = BTreeMap::new();
    for batch in batches {
        let (Some(models), Some(tests), Some(statuses)) =
            (text(batch, 0), text(batch, 1), text(batch, 2))
        else {
            continue;
        };
        for row in 0..batch.num_rows() {
            let key = (models.value(row).to_owned(), tests.value(row).to_owned());
            found.insert(key, statuses.value(row).to_owned());
        }
    }
    found
}

/// The duration of each model of the rows of [`DURATIONS`].
fn durations(batches: &[RecordBatch]) -> BTreeMap<String, i64> {
    let mut found = BTreeMap::new();
    for batch in batches {
        let models = text(batch, 0);
        let sums = batch
            .columns()
            .get(1)
            .and_then(|column| column.as_any().downcast_ref::<Int64Array>());
        let (Some(models), Some(sums)) = (models, sums) else {
            continue;
        };
        for row in (0..batch.num_rows()).filter(|row| sums.is_valid(*row)) {
            found.insert(models.value(row).to_owned(), sums.value(row));
        }
    }
    found
}
