//! What stage 6 reports of the quality of a run as it goes, for the caller to emit and
//! journal before anything else is done with it (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
//! MG-REQ-0818).

use mergus_contracts::Text;
use mergus_ops::LineKind;
use mergus_quality::{MonitorResult, TestResult};
use serde_json::{Map, Value, json};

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

    /// Its row of `profiles` (MG-REQ-0818).
    fn row(&self) -> Map<String, Value> {
        object(json!({
            "model": self.model,
            "column_name": self.column,
            "scope": self.scope,
            "row_count": self.row_count,
            "null_count": self.null_count,
            "null_ratio": self.null_ratio(),
            "distinct_count": self.distinct_count,
            "min_value": self.min_value,
            "max_value": self.max_value,
        }))
    }
}

/// One quality output of stage 6, in the order the checks end.
#[derive(Clone, Copy, Debug)]
pub enum QualityRecord<'r> {
    /// A test ended: its `quality_result` event, then its `quality` row (MG-REQ-0813).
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

/// How a test, an integrity check or a monitor ended: the content of its `quality_result` event
/// (MG-REQ-0813.1, MG-REQ-0817.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckEnded<'r> {
    /// The model.
    pub model: &'r str,
    /// The test, as it is named.
    pub test: &'r str,
    /// Its status.
    pub status: &'r str,
    /// The rows that fail it.
    pub failing_rows: i64,
}

impl<'r> QualityRecord<'r> {
    /// How the check ended, when the output is of one that did.
    #[must_use]
    pub fn ended(&self) -> Option<CheckEnded<'r>> {
        self.checked().map(|(ended, ..)| ended)
    }

    /// How the check ended, with its kind and what a monitor measured.
    fn checked(&self) -> Option<(CheckEnded<'r>, &'static str, Option<i64>)> {
        Some(match *self {
            Self::Test(result) => {
                let ended = CheckEnded {
                    model: &result.model,
                    test: &result.test,
                    status: result.outcome().as_str(),
                    failing_rows: result.failing_rows,
                };
                (ended, "test", None)
            }
            Self::Integrity(result) => {
                let ended = CheckEnded {
                    model: &result.target,
                    test: &result.check_id,
                    status: result.status.name(),
                    failing_rows: result.failing_rows,
                };
                (ended, "integrity", None)
            }
            Self::Monitor(result) => {
                let ended = CheckEnded {
                    model: &result.model,
                    test: result.monitor.name(),
                    status: result.status.as_str(),
                    failing_rows: result.failing_rows(),
                };
                (ended, "monitor", result.measured)
            }
            Self::FailingRows { .. } | Self::Profile(_) => return None,
        })
    }

    /// The rows of the ops tables that hold the output, each with its kind (MG-REQ-0813.4,
    /// MG-REQ-0815, MG-REQ-0818).
    #[must_use]
    pub fn rows(&self) -> Vec<(LineKind, Map<String, Value>)> {
        if let Some((ended, kind, measured)) = self.checked() {
            let row = json!({
                "model": ended.model,
                "test": ended.test,
                "kind": kind,
                "status": ended.status,
                "failing_rows": ended.failing_rows,
                "measured": measured,
            });
            return vec![(LineKind::Quality, object(row))];
        }
        match self {
            Self::FailingRows { model, test, rows } => (1_i64..)
                .zip(*rows)
                .map(|(number, row)| {
                    let line = json!({
                        "model": model,
                        "test": test,
                        "row_number": number,
                        "row": row,
                    });
                    (LineKind::FailingRow, object(line))
                })
                .collect(),
            Self::Profile(profile) => vec![(LineKind::Profile, profile.row())],
            _ => Vec::new(),
        }
    }
}

/// The members of `value`, an object.
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(members) => members,
        _ => Map::new(),
    }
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
