//! What a run says while it goes (MG-REQ-0710.2, MG-REQ-1106).
//!
//! The `step_started` and `step_finished` events of stage 5 (MG-REQ-0710.2): `step_id` is
//! the step's fingerprint, `engine` the engine of its segment, `rows` the rows written to its
//! candidate and `bytes` the size of the candidate's rows file.

use mergus_contracts::{Text, Told};
use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_plan_v1::Step;
use mergus_cycle::{Accepted, CycleError, Rows, RunProgress, StepEnd, StepEvents};
use mergus_ops::LineKind;
use mergus_plan::{GateReport, Plan};
use mergus_ports::MonotonicTime;
use mergus_project::{ReadModel, ReadProject, Trust};
use mergus_publish::ResultRecord;

use super::quality::Recorder;
use super::report;
use crate::commands::error::CommandError;
use crate::commands::output::Output;
use crate::commands::plan::steps;

/// The engine of the segment of each model: DuckDB for a `.sql` model, Polars for a `.py`
/// one (MG-REQ-0710.2).
fn engines(read: &ReadProject) -> BTreeMap<String, &'static str> {
    let engine = |model: &ReadModel| {
        let is_python = model.options.path.ends_with(".py");
        let engine = if is_python { "polars" } else { "duckdb" };
        (model.options.name.clone(), engine)
    };
    read.models.iter().map(engine).collect()
}

/// The progress of one run, written to its output.
pub(crate) struct Progress<'o, 'a> {
    output: &'o mut Output<'a>,
    /// How far the lineage of each model can be trusted, by model.
    trust: BTreeMap<String, Trust>,
    /// The engine of each model's segment, by model.
    engines: BTreeMap<String, &'static str>,
    /// When each running step started, by fingerprint.
    started: BTreeMap<String, MonotonicTime>,
    /// The first failure to write a step event; the run goes on, and reports it once its steps
    /// ended.
    failed: Option<CommandError>,
}

impl<'o, 'a> Progress<'o, 'a> {
    /// The progress of a run of `read`, written to `output`.
    pub(crate) fn new(output: &'o mut Output<'a>, read: &ReadProject) -> Self {
        Self {
            output,
            trust: BTreeMap::new(),
            engines: engines(read),
            started: BTreeMap::new(),
            failed: None,
        }
    }

    /// Journals one line of `kind` per row of `rows` (MG-REQ-1102.2).
    fn journal(&mut self, kind: LineKind, rows: &Rows) -> Result<(), CycleError> {
        if let Some(ops) = self.output.ops() {
            for row in rows {
                ops.row(kind, row.clone()).map_err(unwritten)?;
            }
        }
        Ok(())
    }

    fn keep(&mut self, written: Result<(), CommandError>) {
        if let (Err(error), None) = (written, &self.failed) {
            self.failed = Some(error);
        }
    }
}

/// `error` of the output as the run cycle carries it.
fn unwritten(error: CommandError) -> CycleError {
    match error {
        CommandError::Cycle(error) => error,
        CommandError::Internal(message) => CycleError::Internal(message),
        error => CycleError::Internal(error.text()),
    }
}

impl RunProgress for Progress<'_, '_> {
    /// Keeps `plan` and its models for the run report (MG-REQ-1106.2, MG-REQ-1106.3).
    fn planned(&mut self, plan: &Plan, read: &ReadProject) {
        self.trust = read.trust();
        self.output.planned(|planned| {
            planned.plan_id = Some(plan.plan_id().to_owned());
            planned.models = report::models(plan);
        });
    }

    /// Keeps, for the audit entry of the run, what a person accepted (MG-REQ-0668.2).
    fn accepted(&mut self, accepted: &Accepted) {
        if let Some(ops) = self.output.ops() {
            ops.accepts(accepted);
        }
    }

    /// Keeps the gates checked for the run report (MG-REQ-1106.4).
    fn gated(&mut self, gates: &GateReport) {
        self.output
            .planned(|planned| planned.gates = report::gates(gates));
    }

    fn executing(&mut self, plan: &Plan) -> Result<(), CycleError> {
        self.output
            .plan_ready(steps(plan, &self.trust))
            .map_err(unwritten)
    }

    fn executed(&mut self) -> Result<(), CycleError> {
        self.failed
            .take()
            .map_or(Ok(()), |error| Err(unwritten(error)))
    }

    fn loaded(&mut self, loads: &Rows) -> Result<(), CycleError> {
        self.journal(LineKind::Load, loads)
    }

    fn read(&mut self, lineage: &Rows) -> Result<(), CycleError> {
        self.journal(LineKind::Lineage, lineage)
    }

    fn note(&mut self, line: &Text) -> Result<(), CycleError> {
        self.output.progress(line).map_err(unwritten)
    }
}

impl StepEvents for Progress<'_, '_> {
    fn started(&mut self, step: &Step) {
        let now = self.output.clock().monotonic();
        self.started.insert(step.fingerprint.clone(), now);
        let engine = self.engines.get(&step.model).copied().unwrap_or_default();
        let written = self
            .output
            .step_started(&step.fingerprint, &step.model, engine);
        self.keep(written);
    }

    fn finished(&mut self, step: &Step, end: &StepEnd) {
        let now = self.output.clock().monotonic().elapsed();
        let since = self
            .started
            .remove(&step.fingerprint)
            .map_or(now, MonotonicTime::elapsed);
        let written = self.output.step_finished(
            &step.fingerprint,
            &step.model,
            end,
            now.saturating_sub(since),
        );
        self.keep(written);
    }

    fn tested(&mut self, record: &ResultRecord) {
        let written = Recorder::report(self.output, record.quality());
        self.keep(written);
    }
}
