//! How a run goes, read from the ops directory without changing it (MG-REQ-1316.2,
//! MG-REQ-1316.4, MG-REQ-1316.5): its journal lock, then its report, its journal or its
//! `ops.runs` row.

use arrow::array::{Array, Int64Array, StringArray};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, FileSystem, PortError, SqlValue,
    quote_identifier,
};
use serde_json::Value;

use crate::error::OpsError;
use crate::lock::journal_locked;
use crate::settings::OpsSettings;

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

/// What the ops directory says about one run.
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

/// Reads the state of the run `run_id` in the ops directory of `settings`, creating nothing:
/// `running` while its journal lock is held; otherwise from its report, else its journal,
/// else its `ops.runs` row read from `ops.duckdb` opened read-only through `database`.
/// `None` when none of them knows the run.
///
/// # Errors
///
/// Fails with [`OpsError::File`] when a file exists but cannot be read, and with
/// [`OpsError::Database`] when `ops.duckdb` cannot be opened or read; its source is
/// [`PortError::Conflict`] when another process holds it.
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
    if let Some(bytes) = read_optional(files, &settings.report(run_id))? {
        let report: Value = serde_json::from_slice(&bytes).map_err(|error| OpsError::File {
            path: settings.report(run_id).display().to_string(),
            source: PortError::Failed(error.to_string()),
        })?;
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
    runs_row(database, files, settings, run_id)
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
            !events.iter().any(|event| {
                event["type"] == "step_finished" && event["step_id"] == started["step_id"]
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

/// The quoted name of `ops.runs` in the database `connection` opened: its catalog, the schema
/// `ops` and the table.
fn runs_table(connection: &mut dyn DatabaseConnection) -> Result<String, PortError> {
    let catalog = connection
        .query_arrow("SELECT current_database()", &[])?
        .first()
        .and_then(|batch| {
            let column = batch.column(0).as_any().downcast_ref::<StringArray>()?;
            (!column.is_empty() && column.is_valid(0)).then(|| column.value(0).to_owned())
        })
        .ok_or_else(|| PortError::Failed("no current database".to_owned()))?;
    Ok(format!(
        "{}.{}.{}",
        quote_identifier(&catalog),
        quote_identifier(crate::tables::SCHEMA),
        quote_identifier(crate::tables::RUNS.name)
    ))
}

/// The status, exit code, command and environment of `run_id` in `ops.runs`, `ops.duckdb`
/// opened read-only and never created; `None` when the file or the row does not exist.
fn runs_row(
    database: &dyn Database,
    files: &dyn FileSystem,
    settings: &OpsSettings,
    run_id: &str,
) -> Result<Option<RunState>, OpsError> {
    let location = settings.database();
    let path = location.display().to_string();
    let failed = |source| OpsError::Database {
        path: path.clone(),
        source,
    };
    if !files.exists(&location).map_err(failed)? {
        return Ok(None);
    }
    let mut connection = match database.connect(&DatabaseLocation::ReadOnly(location)) {
        Ok(connection) => connection,
        Err(PortError::NotFound(_)) => return Ok(None),
        Err(source) => return Err(failed(source)),
    };
    let table = runs_table(connection.as_mut()).map_err(failed)?;
    let sql = format!(
        // sql: identifiers quoted by quote_identifier
        "SELECT status, CAST(exit_code AS BIGINT), command, environment FROM {table} \
         WHERE run_id = ?"
    );
    let batches = connection
        .query_arrow(&sql, &[SqlValue::Text(run_id.to_owned())])
        .map_err(failed)?;
    Ok(batches
        .iter()
        .find(|batch| batch.num_rows() > 0)
        .map(row_state))
}

/// The state the first row of `batch`, a row of `ops.runs`, gives.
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
