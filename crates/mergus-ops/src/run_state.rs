//! How a run goes, read from its journal and from operations without changing them (MG-REQ-1316.2,
//! MG-REQ-1316.4, MG-REQ-1316.5): its journal lock, then its report, its journal or its
//! row of `runs`.

use arrow::array::{Array, Int64Array, StringArray};
use mergus_contracts::generated::mergus_run_status_v1::{
    CurrentStep as StatusStep, MergusRunStatus, MergusRunStatusStatus, RunReport,
};
use mergus_contracts::{Contract, Text, Told, ValidDocument, text, validate};
use mergus_ports::{Database, FileSystem, PortError, SqlValue, sql};
use serde_json::Value;

use crate::error::OpsError;
use crate::lock::journal_locked;
use crate::report::report_of;
use crate::settings::OpsSettings;
use crate::store::OpsStore;

/// A step started and not finished yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentStep {
    /// The `step_id` of its `step_started` event.
    pub step_id: String,
    /// The model of the step.
    pub model: String,
    /// The `timestamp` of its `step_started` event.
    pub started_at: String,
}

/// What is known about one run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunState {
    /// `running`, `crashed`, `succeeded` or `failed`.
    pub status: String,
    /// The exit code, once the run ended with one.
    pub exit_code: Option<i64>,
    /// The command of its `run_started` event.
    pub command: Option<String>,
    /// The environment of its `run_started` event.
    pub environment: Option<String>,
    /// The steps started and not finished, by `started_at` then `step_id`; empty unless
    /// running.
    pub current_steps: Vec<CurrentStep>,
    /// Its run report, once written.
    pub report: Option<Value>,
}

impl RunState {
    /// The exit code of the run: none while it runs or when it crashed.
    fn ended_with(&self) -> Option<i64> {
        self.exit_code
            .filter(|_| self.status != "running" && self.status != "crashed")
    }

    /// The `mergus_run_status` document of the run `run_id`, which a person waited for until it
    /// `timed_out` or not (MG-REQ-1316.5).
    ///
    /// # Errors
    ///
    /// Fails when the state or its report does not match the schema.
    pub fn document(&self, run_id: &str, timed_out: bool) -> Result<ValidDocument, Text> {
        let status = match self.status.as_str() {
            "running" => MergusRunStatusStatus::Running,
            "crashed" => MergusRunStatusStatus::Crashed,
            "succeeded" => MergusRunStatusStatus::Succeeded,
            "failed" => MergusRunStatusStatus::Failed,
            other => return Err(text!("ops-unknown-status", status = other)),
        };
        let report = self
            .report
            .clone()
            .map(serde_json::from_value::<RunReport>)
            .transpose()
            .map_err(|error| text!("ops-invalid-report", error))?;
        let document = MergusRunStatus {
            contract: MergusRunStatus::NAME.to_owned(),
            contract_version: i64::from(MergusRunStatus::VERSION),
            run_id: run_id.to_owned(),
            status,
            command: self.command.clone(),
            environment: self.environment.clone(),
            exit_code: self.ended_with(),
            current_steps: self
                .current_steps
                .iter()
                .map(|step| StatusStep {
                    step_id: step.step_id.clone(),
                    model: step.model.clone(),
                    started_at: step.started_at.clone(),
                })
                .collect(),
            report,
            timed_out,
        };
        validate(&document).map_err(|error| error.text())
    }
}

/// Reads the state of the run `run_id` of the project of `settings`, creating nothing: `running`
/// while its journal lock is held; otherwise from its report, else its journal, else its row of
/// `runs`. `None` when none of them knows the run.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when a file exists but cannot be read, and with
/// [`OpsError::Database`] when operations cannot be opened or read.
pub fn run_state(
    files: &dyn FileSystem,
    database: &dyn Database,
    settings: &OpsSettings,
    run_id: &str,
) -> Result<Option<RunState>, OpsError> {
    let journal = || read_optional(files, &settings.journal(run_id));
    if journal_locked(files, settings, run_id)? {
        let events = journal()?.as_deref().map(events).unwrap_or_default();
        let mut state = started(&events);
        "running".clone_into(&mut state.status);
        state.current_steps = current_steps(&events);
        return Ok(Some(state));
    }
    let mut store = OpsStore::read(database, files, settings)?;
    let report = match store.as_mut() {
        Some(store) => report_of(store, run_id)?,
        None => None,
    };
    if let Some(report) = report {
        let text = |key: &str| report.get(key).and_then(Value::as_str).map(str::to_owned);
        return Ok(Some(RunState {
            status: text("status").unwrap_or_default(),
            exit_code: report.get("exit_code").and_then(Value::as_i64),
            command: text("command"),
            environment: text("environment"),
            current_steps: Vec::new(),
            report: Some(report),
        }));
    }
    if let Some(bytes) = journal()? {
        let events = events(&bytes);
        let mut state = started(&events);
        match events.iter().find(|event| event["type"] == "run_finished") {
            Some(finished) => {
                finished["status"]
                    .as_str()
                    .unwrap_or_default()
                    .clone_into(&mut state.status);
                state.exit_code = finished["exit_code"].as_i64();
            }
            None => "crashed".clone_into(&mut state.status),
        }
        return Ok(Some(state));
    }
    match store.as_mut() {
        Some(store) => runs_row(store, run_id),
        None => Ok(None),
    }
}

/// The contents of the file at `path`, `None` when it does not exist.
fn read_optional(
    files: &dyn FileSystem,
    path: &std::path::Path,
) -> Result<Option<Vec<u8>>, OpsError> {
    match files.read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(PortError::NotFound(_)) => Ok(None),
        Err(source) => Err(OpsError::File {
            path: path.display().to_string(),
            source,
        }),
    }
}

/// The events of a journal, in order; a line that is not complete, such as the last one of
/// a journal being written, is ignored.
fn events(bytes: &[u8]) -> Vec<Value> {
    let text = String::from_utf8_lossy(bytes);
    let complete = text.rfind('\n').map_or("", |end| &text[..end]);
    complete
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|line| line["kind"] == "event")
        .map(|line| line["data"].clone())
        .collect()
}

/// The state its `run_started` event gives: its command and environment.
fn started(events: &[Value]) -> RunState {
    let started = events.iter().find(|event| event["type"] == "run_started");
    let text = |key: &str| {
        started
            .and_then(|event| event[key].as_str())
            .map(str::to_owned)
    };
    RunState {
        command: text("command"),
        environment: text("environment"),
        ..RunState::default()
    }
}

/// Each `step_started` with no `step_finished` yet, by `started_at` then `step_id`.
fn current_steps(events: &[Value]) -> Vec<CurrentStep> {
    let text = |event: &Value, key: &str| event[key].as_str().unwrap_or_default().to_owned();
    let mut steps: Vec<CurrentStep> = events
        .iter()
        .filter(|event| event["type"] == "step_started")
        .filter(|started| {
            // Two models with the same code and the same inputs have one step id.
            !events.iter().any(|event| {
                event["type"] == "step_finished"
                    && event["step_id"] == started["step_id"]
                    && event["model"] == started["model"]
            })
        })
        .map(|event| CurrentStep {
            step_id: text(event, "step_id"),
            model: text(event, "model"),
            started_at: text(event, "timestamp"),
        })
        .collect();
    steps.sort_by(|a, b| (&a.started_at, &a.step_id).cmp(&(&b.started_at, &b.step_id)));
    steps
}

/// The status, exit code, command and environment of `run_id` in `runs`; `None` when it has no row.
fn runs_row(store: &mut OpsStore, run_id: &str) -> Result<Option<RunState>, OpsError> {
    let sql = sql!(
        "SELECT status, CAST(exit_code AS BIGINT), command, environment FROM runs WHERE run_id = ?"
    );
    let batches = store.query(&sql, &[SqlValue::Text(run_id.to_owned())])?;
    Ok(batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .map(row_state))
}

/// The state the first row of `batch`, a row of `runs`, gives.
fn row_state(batch: &arrow::record_batch::RecordBatch) -> RunState {
    let text = |index: usize| {
        batch
            .column(index)
            .as_any()
            .downcast_ref::<StringArray>()
            .filter(|column| column.is_valid(0))
            .map(|column| column.value(0).to_owned())
    };
    let exit_code = batch
        .column(1)
        .as_any()
        .downcast_ref::<Int64Array>()
        .filter(|column| column.is_valid(0))
        .map(|column| column.value(0));
    RunState {
        status: text(0).unwrap_or_default(),
        exit_code,
        command: text(2),
        environment: text(3),
        current_steps: Vec::new(),
        report: None,
    }
}
