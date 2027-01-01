//! The run report: a row of the table `reports` of operations, the canonical JSON of a
//! `mergus_run_report` document built from the run's journal and its plan (MG-REQ-1106).

use std::collections::BTreeMap;

use mergus_contracts::generated::mergus_run_report_v1::{
    Actor, Gate, MergusRunReport, MergusRunReportStatus, Model, ModelAction, Sample, Test,
};
use mergus_contracts::{Contract, Text, Told, ValidDocument, canonical_json, text, validate};
use mergus_ports::{Clock, Database, FileSystem, SqlValue, sql};
use serde_json::Value;

use crate::error::OpsError;
use crate::journal::LineKind;
use crate::load::JournalLines;
use crate::settings::OpsSettings;
use crate::store::OpsStore;
use crate::tables::REPORTS;

/// The cause of a run that published nothing because its environment had everything already
/// (MG-REQ-1106.2).
pub const NOTHING_TO_PUBLISH: &str = "nothing_to_publish";

/// The cause of a run interrupted under MG-REQ-0708 that published nothing (MG-REQ-1106.2).
pub const CANCELLED: &str = "cancelled";

/// The cause of a run whose stage 6 is skipped under MG-REQ-0719.5 (MG-REQ-1106.2).
pub const NO_GOLD: &str = "no_gold";

/// What the run report takes from the plan of the run and its end (MG-REQ-1106.2 to
/// MG-REQ-1106.4).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Planned {
    /// The plan executed; `None` when no plan was made.
    pub plan_id: Option<String>,
    /// One object per plan step, in plan order, without `rows` and `duration_ms`, which the
    /// journal gives.
    pub models: Vec<Model>,
    /// One object per gate checked.
    pub gates: Vec<Gate>,
    /// Why a run that reported no error published nothing: [`CANCELLED`], [`NO_GOLD`],
    /// [`NOTHING_TO_PUBLISH`], or the
    /// warning code that stopped publication.
    pub not_published: Option<String>,
}

/// The report of the run of `lines`, whose journal ends with `run_finished`, and of its plan
/// `planned` (MG-REQ-1106.2 to MG-REQ-1106.4).
///
/// # Errors
///
/// Fails with [`OpsError::Journal`] when the journal has no `run_started` with an `actor`,
/// no `run_finished`, when the run published nothing for no known cause, or when the report
/// is not a valid `mergus_run_report` document.
pub fn run_report(lines: &JournalLines, planned: &Planned) -> Result<ValidDocument, OpsError> {
    let invalid = |reason: Text| OpsError::Journal {
        path: lines.path.clone(),
        line: 1,
        reason,
    };
    let started = events(lines, "run_started")
        .next()
        .ok_or_else(|| invalid(text!("ops-no-run-started")))?;
    let finished = events(lines, "run_finished")
        .next_back()
        .ok_or_else(|| invalid(text!("ops-no-run-finished")))?;
    let actor: Actor = serde_json::from_value(started["actor"].clone())
        .map_err(|_| invalid(text!("ops-no-actor")))?;
    let succeeded = finished["status"] == "succeeded";
    let (error_code, manifest_id, not_published) =
        outcome(lines, planned, succeeded).ok_or_else(|| invalid(text!("ops-no-cause")))?;
    let report = MergusRunReport {
        contract: MergusRunReport::NAME.to_owned(),
        contract_version: i64::from(MergusRunReport::VERSION),
        run_id: lines.run_id.clone(),
        command: text(started, "command").unwrap_or_default(),
        environment: text(started, "environment").unwrap_or_default(),
        actor,
        started_at: text(started, "timestamp").unwrap_or_default(),
        finished_at: text(finished, "timestamp").unwrap_or_default(),
        status: if succeeded {
            MergusRunReportStatus::Succeeded
        } else {
            MergusRunReportStatus::Failed
        },
        exit_code: finished["exit_code"].as_i64().unwrap_or_default(),
        error_code,
        plan_id: planned.plan_id.clone(),
        models: models(lines, planned),
        gates: planned.gates.clone(),
        tests: tests(lines),
        failing_row_samples: samples(lines),
        manifest_id,
        not_published,
    };
    validate(&report).map_err(|error| invalid(error.text()))
}

/// The events of type `kind` of `lines`, in order.
fn events<'a>(
    lines: &'a JournalLines,
    kind: &'static str,
) -> impl DoubleEndedIterator<Item = &'a Value> {
    lines
        .lines
        .iter()
        .filter(move |(line, data)| *line == LineKind::Event && data["type"] == kind)
        .map(|(_, data)| data)
}

/// The `error_code`, `manifest_id` and `not_published` of the run of `lines` and `planned`
/// (MG-REQ-1106.2): the code of its first `diagnostic` of severity `error` when it failed,
/// the manifest of its last `published` event, and otherwise why it published nothing;
/// `None` when it published nothing for no known cause.
fn outcome(
    lines: &JournalLines,
    planned: &Planned,
    succeeded: bool,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let error_code = (!succeeded)
        .then(|| {
            events(lines, "diagnostic")
                .find(|event| event["severity"] == "error")
                .and_then(|event| text(event, "code"))
        })
        .flatten();
    let manifest_id = events(lines, "published")
        .next_back()
        .and_then(|event| text(event, "manifest_id"));
    let not_published = match (&manifest_id, &error_code) {
        (Some(_), _) => None,
        (None, Some(code)) => Some(code.clone()),
        (None, None) => Some(cause(planned)?),
    };
    Some((error_code, manifest_id, not_published))
}

/// Why a run that reported no error and published no manifest published nothing: the cause
/// the caller gave, or [`NOTHING_TO_PUBLISH`] when every step was skipped.
fn cause(planned: &Planned) -> Option<String> {
    planned.not_published.clone().or_else(|| {
        planned
            .models
            .iter()
            .all(|model| model.action == ModelAction::Skip)
            .then(|| NOTHING_TO_PUBLISH.to_owned())
    })
}

/// One object per `quality_result` event, in order (MG-REQ-1106.4).
fn tests(lines: &JournalLines) -> Vec<Test> {
    events(lines, "quality_result")
        .map(|event| Test {
            model: text(event, "model").unwrap_or_default(),
            test: text(event, "test").unwrap_or_default(),
            status: text(event, "status").unwrap_or_default(),
            failing_rows: event["failing_rows"].as_i64().unwrap_or_default(),
        })
        .collect()
}

/// The steps of `planned` with the `rows` and `duration_ms` of the `step_finished` events
/// of their model, absent for a step that did not run.
fn models(lines: &JournalLines, planned: &Planned) -> Vec<Model> {
    let mut ran: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for (kind, data) in &lines.lines {
        if *kind == LineKind::Event
            && data["type"] == "step_finished"
            && let Some(model) = text(data, "model")
        {
            let count = |key: &str| data[key].as_i64().unwrap_or_default();
            let entry = ran.entry(model).or_default();
            entry.0 = entry.0.saturating_add(count("rows"));
            entry.1 = entry.1.saturating_add(count("duration_ms"));
        }
    }
    planned
        .models
        .iter()
        .map(|model| {
            let done = ran.get(&model.model);
            Model {
                rows: done.map(|(rows, _)| *rows),
                duration_ms: done.map(|(_, took)| *took),
                ..model.clone()
            }
        })
        .collect()
}

/// One sample per test with failing rows, in the order of their first line, with
/// the number of its lines; never a row value (MG-REQ-1106.4).
fn samples(lines: &JournalLines) -> Vec<Sample> {
    let mut samples: Vec<Sample> = Vec::new();
    for (kind, data) in &lines.lines {
        if *kind != LineKind::FailingRow {
            continue;
        }
        let model = text(data, "model").unwrap_or_default();
        let test = text(data, "test").unwrap_or_default();
        match samples
            .iter_mut()
            .find(|sample| sample.model == model && sample.test == test)
        {
            Some(sample) => sample.rows = sample.rows.saturating_add(1),
            None => samples.push(Sample {
                model,
                test,
                rows: 1,
            }),
        }
    }
    samples
}

/// The string member `key` of `value`.
fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Writes `report` in the table `reports` of the operations of `settings`, as its canonical JSON,
/// in place of a former one of the same run (MG-REQ-1106.1).
///
/// # Errors
///
/// Fails with the error of [`OpsStore::open`], and with [`OpsError::Database`] when it cannot be
/// written.
pub fn write_report(
    (database, files, clock): (&dyn Database, &dyn FileSystem, &dyn Clock),
    settings: &OpsSettings,
    report: &ValidDocument,
) -> Result<(), OpsError> {
    let mut store = OpsStore::open(database, files, settings, clock)?;
    let member = |key: &str| {
        let value = report.value()[key].as_str();
        SqlValue::Text(value.unwrap_or_default().to_owned())
    };
    let row = [
        member("run_id"),
        member("environment"),
        SqlValue::Text(canonical_json(report.value())),
    ];
    store.transaction(|store| {
        let reports = store.table(&REPORTS);
        let former = sql!("DELETE FROM {reports} WHERE run_id = ?", reports);
        store.execute(&former, &row[..1])?;
        let insert = sql!("INSERT INTO {reports} VALUES (?, ?, ?)", reports);
        store.execute(&insert, &row).map(|_| ())
    })
}

/// The report of the run `run_id` in the operations of `settings`, `None` when there is none.
///
/// # Errors
///
/// Fails with [`OpsError::Database`] when they cannot be opened or read.
pub fn read_report(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
) -> Result<Option<Value>, OpsError> {
    match OpsStore::read(database, files, settings)? {
        Some(mut store) => report_of(&mut store, run_id),
        None => Ok(None),
    }
}

/// The report of the run `run_id`, `None` when there is none.
///
/// # Errors
///
/// Fails with [`OpsError::Database`] when it cannot be read.
pub(crate) fn report_of(store: &mut OpsStore, run_id: &str) -> Result<Option<Value>, OpsError> {
    let query = sql!("SELECT report FROM reports WHERE run_id = ?");
    let found = store.texts(&query, &[SqlValue::Text(run_id.to_owned())])?;
    Ok(found
        .first()
        .and_then(|report| serde_json::from_str(report).ok()))
}
