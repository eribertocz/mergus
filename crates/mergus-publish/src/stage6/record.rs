//! What stage 6 reports of the quality of a run as it goes, for the caller to emit and
//! journal before anything else is done with it (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
//! MG-REQ-0818).

use mergus_contracts::Text;
use mergus_quality::{MonitorResult, TestResult};
use serde_json::{Map, Value};

use crate::CheckResult;

/// The profile of one column of a gold table the run computes (MG-REQ-0818).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnProfile {
    /// The model.
    pub model: String,
    /// The column.
    pub column: String,
    /// `full`, or `periods` when the tests read only the periods the run computed.
    pub scope: &'static str,
    /// The rows profiled.
    pub row_count: i64,
    /// The null values among them.
    pub null_count: i64,
    /// DuckDB's `approx_count_distinct` of the column.
    pub distinct_count: i64,
    /// DuckDB's `min` cast to `VARCHAR`; `None` when the column gets none.
    pub min_value: Option<String>,
    /// DuckDB's `max` cast to `VARCHAR`; `None` when the column gets none.
    pub max_value: Option<String>,
}

impl ColumnProfile {
    /// `null_count / row_count`, 0 for an empty table (MG-REQ-0818.2).
    #[must_use]
    pub fn null_ratio(&self) -> f64 {
        if self.row_count == 0 {
            return 0.0;
        }
        self.null_count as f64 / self.row_count as f64
    }
}

/// One quality output of stage 6, in the order the checks end.
#[derive(Clone, Copy, Debug)]
pub enum QualityRecord<'r> {
    /// A test ended: its `quality_result` event, then its `ops.quality` row (MG-REQ-0813).
    Test(&'r TestResult),
    /// A Menura integrity check ended (MG-REQ-0813.3).
    Integrity(&'r CheckResult),
    /// The sample of the rows that fail the test `test` of `model`, from the first, each a
    /// JSON object with one member per column, its members sorted by name (MG-REQ-0815.3).
    FailingRows {
        /// The model.
        model: &'r str,
        /// The `checks` entry, as written.
        test: &'r str,
        /// The rows.
        rows: &'r [Map<String, Value>],
    },
    /// The profile of a column (MG-REQ-0818).
    Profile(&'r ColumnProfile),
    /// A monitor ended (MG-REQ-0817.1).
    Monitor(&'r MonitorResult),
}

/// The run history of the monitors of one table (MG-REQ-0817).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MonitorHistory {
    /// The `measured` of its last 10 `volume` rows.
    pub volume: Vec<i64>,
    /// The non-null `measured` of its last 10 `freshness` rows.
    pub freshness: Vec<i64>,
    /// The seconds from its previous publication to the start of this run; `None` without
    /// one.
    pub since_publication: Option<i64>,
}

/// Where stage 6 reports its quality outputs.
pub trait QualityRecorder {
    /// Emits and journals `record` before stage 6 goes on.
    ///
    /// # Errors
    ///
    /// Fails, with the reason, when it cannot be recorded; stage 6 then fails.
    fn record(&self, record: QualityRecord<'_>) -> Result<(), Text>;

    /// The run history of the monitors of `model`; empty when there is none to read.
    fn history(&self, model: &str) -> MonitorHistory;
}

/// A recorder that keeps nothing and has no history.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoRecorder;

impl QualityRecorder for NoRecorder {
    fn record(&self, _: QualityRecord<'_>) -> Result<(), Text> {
        Ok(())
    }

    fn history(&self, _: &str) -> MonitorHistory {
        MonitorHistory::default()
    }
}
