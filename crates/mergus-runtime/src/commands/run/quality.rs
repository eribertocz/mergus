//! The quality outputs of stage 6: each emitted as a `quality_result` event and journaled as
//! a row of its ops table before stage 6 goes on (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
//! MG-REQ-0818, MG-REQ-1102.2).

use mergus_contracts::{Text, Told};
use std::cell::RefCell;

use mergus_contracts::generated::mergus_events_v1::MergusEventsType;
use mergus_ops::LineKind;
use mergus_plan::GateError;
use mergus_publish::{ColumnProfile, MonitorHistory, QualityRecord, QualityRecorder, SchemaForce};
use serde_json::{Map, Value, json};

use crate::commands::error::CommandError;
use crate::commands::output::Output;

/// The recorder of the quality outputs of a run, which reports them on its output, and of
/// the findings of a schema gate the run forces (MG-REQ-0233).
pub(super) struct Recorder<'o, 'a> {
    output: RefCell<&'o mut Output<'a>>,
    /// The reason the run forces the schema gate with; `None` when it does not.
    reason: Option<&'o str>,
}

impl<'o, 'a> Recorder<'o, 'a> {
    /// The recorder that reports on `output`, for a run that forces the schema gate with
    /// `reason` when one is given.
    pub(super) fn new(output: &'o mut Output<'a>, reason: Option<&'o str>) -> Self {
        Self {
            output: RefCell::new(output),
            reason,
        }
    }

    /// The recorder of the findings of the schema gate, when the run forces it.
    pub(super) fn force_schema(&self) -> Option<&dyn SchemaForce> {
        self.reason.map(|_| self as &dyn SchemaForce)
    }

    /// Emits the `quality_result` event of `test` of `model`, then journals its `ops.quality`
    /// row of `kind` (MG-REQ-0813.1, MG-REQ-0813.4, MG-REQ-0817.1).
    fn result(
        output: &mut Output<'_>,
        (model, test, kind): (&str, &str, &str),
        status: &str,
        (failing_rows, measured): (i64, Option<i64>),
    ) -> Result<(), CommandError> {
        let mut event = output.event(MergusEventsType::QualityResult);
        event.model = Some(model.to_owned());
        event.test = Some(test.to_owned());
        event.status = Some(status.to_owned());
        event.failing_rows = Some(failing_rows);
        output.emit(&event)?;
        let row = object(json!({
            "model": model,
            "test": test,
            "kind": kind,
            "status": status,
            "failing_rows": failing_rows,
            "measured": measured,
        }));
        journal(output, LineKind::Quality, row)
    }

    /// Reports `record` on `output`.
    pub(super) fn report(
        output: &mut Output<'_>,
        record: QualityRecord<'_>,
    ) -> Result<(), CommandError> {
        match record {
            QualityRecord::Test(result) => {
                let status = result.outcome().as_str();
                let names = (result.model.as_str(), result.test.as_str(), "test");
                Self::result(output, names, status, (result.failing_rows, None))
            }
            QualityRecord::Integrity(result) => {
                let names = (
                    result.target.as_str(),
                    result.check_id.as_str(),
                    "integrity",
                );
                let counts = (result.failing_rows, None);
                Self::result(output, names, result.status.name(), counts)
            }
            QualityRecord::Monitor(result) => {
                let names = (result.model.as_str(), result.monitor.name(), "monitor");
                let counts = (result.failing_rows(), result.measured);
                Self::result(output, names, result.status.as_str(), counts)
            }
            QualityRecord::FailingRows { model, test, rows } => {
                for (number, row) in (1_i64..).zip(rows) {
                    let line = object(json!({
                        "model": model,
                        "test": test,
                        "row_number": number,
                        "row": row,
                    }));
                    journal(output, LineKind::FailingRow, line)?;
                }
                Ok(())
            }
            QualityRecord::Profile(profile) => {
                journal(output, LineKind::Profile, profile_row(profile))
            }
        }
    }
}

impl QualityRecorder for Recorder<'_, '_> {
    fn record(&self, record: QualityRecord<'_>) -> Result<(), Text> {
        let mut output = self.output.borrow_mut();
        Self::report(&mut output, record).map_err(|error| error.text())
    }

    fn history(&self, model: &str) -> MonitorHistory {
        let mut output = self.output.borrow_mut();
        let Some(ops) = output.ops() else {
            return MonitorHistory::default();
        };
        let history = ops.history(model);
        MonitorHistory {
            volume: history.volume,
            freshness: history.freshness,
            since_publication: history.since_publication,
        }
    }
}

impl SchemaForce for Recorder<'_, '_> {
    fn forced(&self, findings: &[GateError]) -> Result<(), Text> {
        let mut output = self.output.borrow_mut();
        let reason = self.reason.unwrap_or_default();
        crate::commands::force_schema::report(&mut output, findings, reason)
            .map_err(|error| error.text())
    }
}

/// The `ops.profiles` row of `profile` (MG-REQ-0818).
fn profile_row(profile: &ColumnProfile) -> Map<String, Value> {
    object(json!({
        "model": profile.model,
        "column_name": profile.column,
        "scope": profile.scope,
        "row_count": profile.row_count,
        "null_count": profile.null_count,
        "null_ratio": profile.null_ratio(),
        "distinct_count": profile.distinct_count,
        "min_value": profile.min_value,
        "max_value": profile.max_value,
    }))
}

/// Journals `row`, a row of the ops table of `kind`, when the run has a journal.
fn journal(
    output: &mut Output<'_>,
    kind: LineKind,
    row: Map<String, Value>,
) -> Result<(), CommandError> {
    match output.ops() {
        Some(ops) => ops.row(kind, row),
        None => Ok(()),
    }
}

/// The members of `value`, an object.
fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(members) => members,
        _ => Map::new(),
    }
}
