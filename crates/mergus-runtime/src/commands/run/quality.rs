//! The quality outputs of stage 6: each emitted as a `quality_result` event and journaled as
//! a row of its ops table before stage 6 goes on (MG-REQ-0813, MG-REQ-0815, MG-REQ-0817,
//! MG-REQ-0818, MG-REQ-1102.2).

use mergus_contracts::{Text, Told};
use std::cell::RefCell;

use mergus_contracts::generated::mergus_events_v1::MergusEventsType;
use mergus_plan::GateError;
use mergus_publish::{MonitorHistory, QualityRecord, QualityRecorder, SchemaForce};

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

    /// Emits the `quality_result` event of `record`, when it has one, then journals its rows, when
    /// the run has a journal.
    pub(super) fn report(
        output: &mut Output<'_>,
        record: QualityRecord<'_>,
    ) -> Result<(), CommandError> {
        if let Some(ended) = record.ended() {
            let mut event = output.event(MergusEventsType::QualityResult);
            event.model = Some(ended.model.to_owned());
            event.test = Some(ended.test.to_owned());
            event.status = Some(ended.status.to_owned());
            event.failing_rows = Some(ended.failing_rows);
            output.emit(&event)?;
        }
        if let Some(ops) = output.ops() {
            for (kind, row) in record.rows() {
                ops.row(kind, row)?;
            }
        }
        Ok(())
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
