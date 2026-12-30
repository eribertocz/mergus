//! `mergus run status <run_id> [--wait [--timeout <duration>]] [--json]` (MG-REQ-1316): how a
//! run goes, read from the ops directory without changing it; with `--wait`, it returns as
//! soon as the run ends, or at the timeout with the status at that moment. With `--json` it
//! prints one `mergus_run_status` document alone (MG-REQ-0261.1).

use std::time::Duration;

use mergus_contracts::generated::mergus_run_status_v1::{
    CurrentStep, MergusRunStatus, MergusRunStatusStatus, RunReport,
};
use mergus_ops::{OpsSettings, RunState, run_state};
use mergus_ports::Database;
use mergus_project::parse_wall_time;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::confirm::Stopped;
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{RUN_ID, TIMEOUT, WAIT};
use mergus_contracts::{Contract, Diagnostic, Told, ValidDocument, text, validate};

/// The code of a run the ops directory does not know (MG-REQ-1316.2).
const UNKNOWN: &str = "MG-1316";

/// How long `--wait` waits by default (MG-REQ-1316.6).
const DEFAULT_TIMEOUT: &str = "10m";

/// How often `--wait` looks at the journal lock: within one second of its release.
const POLL: Duration = Duration::from_millis(250);

/// How often a wait looks at its cancel token.
const TICK: Duration = Duration::from_millis(50);

/// How the reading of a run ended.
enum Read {
    /// The state of the run.
    Found(RunState),
    /// The command stops: unknown run, busy operations or Ctrl-C.
    Stop(Stopped),
}

/// Runs `run status` for `invocation` and returns its exit code and the diagnostics it
/// stopped with. It reads operations and the journal of the run, and changes nothing (MG-REQ-1316.7).
///
/// # Errors
///
/// Fails when the project cannot be found, its journal or operations cannot
/// be read, or the output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Stopped, CommandError> {
    let run_id = invocation.value(RUN_ID).unwrap_or_default();
    if !is_run_id(run_id) {
        return Ok((exit::SUCCESS, vec![unknown(run_id)]));
    }
    let root = project::find(ports.environment, ports.files)?;
    let settings = crate::commands::ops::settings(ports, &root)?;
    let database = ports.operations()?;
    let wait = invocation.flag(WAIT);
    let timeout = invocation
        .value(TIMEOUT)
        .or(Some(DEFAULT_TIMEOUT))
        .and_then(parse_wall_time)
        .unwrap_or_default();
    let deadline = elapsed(ports) + timeout;
    let reading = Reading {
        ports,
        database,
        settings: &settings,
        run_id,
    };
    loop {
        let state = match reading.read()? {
            Read::Found(state) => state,
            Read::Stop(stopped) => return Ok(stopped),
        };
        let now = elapsed(ports);
        let running = state.status == "running";
        if !wait || !running || now >= deadline {
            let timed_out = wait && running;
            let document = document(run_id, &state, timed_out)?;
            output.outcome(Outcome::Document(document))?;
            return Ok((exit::SUCCESS, Vec::new()));
        }
        if !pause(ports, POLL.min(deadline.saturating_sub(now))) {
            return Ok((exit::CANCELLED, Vec::new()));
        }
    }
}

/// What reading a run needs.
struct Reading<'r, 'p> {
    ports: &'r Ports<'p>,
    database: &'r dyn Database,
    settings: &'r OpsSettings,
    run_id: &'r str,
}

impl Reading<'_, '_> {
    /// Reads the state of the run.
    fn read(&self) -> Result<Read, CommandError> {
        let found = run_state(self.ports.files, self.database, self.settings, self.run_id)
            .map_err(|error| CommandError::Unreadable(error.text()))?;
        Ok(match found {
            Some(state) => Read::Found(state),
            None => Read::Stop((exit::SUCCESS, vec![unknown(self.run_id)])),
        })
    }
}

/// Waits `duration` on the `Clock` port; `false` when Ctrl-C came meanwhile (MG-REQ-1316.6).
fn pause(ports: &Ports<'_>, duration: Duration) -> bool {
    let mut left = duration;
    loop {
        if ports.cancel.is_cancelled() {
            return false;
        }
        if left.is_zero() {
            return true;
        }
        let step = TICK.min(left);
        ports.clock.sleep(step);
        left = left.saturating_sub(step);
    }
}

/// The monotonic time now.
fn elapsed(ports: &Ports<'_>) -> Duration {
    ports.clock.monotonic().elapsed()
}

/// Whether `run_id` has the form of a `run_id`: 32 lowercase hexadecimal characters, not all
/// zero (MG-REQ-0296.1).
fn is_run_id(run_id: &str) -> bool {
    run_id.len() == 32
        && run_id
            .chars()
            .all(|character| matches!(character, '0'..='9' | 'a'..='f'))
        && run_id.chars().any(|character| character != '0')
}

/// The `MG-1316` of `run_id`.
fn unknown(run_id: &str) -> Diagnostic {
    Diagnostic::of_code(UNKNOWN, text!("runtime-no-run", run_id))
}

/// The exit code of the run: none while it runs or when it crashed.
fn exit_code(state: &RunState) -> Option<i64> {
    state
        .exit_code
        .filter(|_| state.status != "running" && state.status != "crashed")
}

/// The `mergus_run_status` document of `state` (MG-REQ-1316.5).
///
/// # Errors
///
/// Fails with [`CommandError::Internal`] when the state or its report does not match the schema.
fn document(
    run_id: &str,
    state: &RunState,
    timed_out: bool,
) -> Result<ValidDocument, CommandError> {
    let internal = CommandError::Internal;
    let status = match state.status.as_str() {
        "running" => MergusRunStatusStatus::Running,
        "crashed" => MergusRunStatusStatus::Crashed,
        "succeeded" => MergusRunStatusStatus::Succeeded,
        "failed" => MergusRunStatusStatus::Failed,
        other => return Err(internal(text!("runtime-unknown-status", status = other))),
    };
    let report = state
        .report
        .clone()
        .map(serde_json::from_value::<RunReport>)
        .transpose()
        .map_err(|error| internal(text!("runtime-invalid-report", error)))?;
    let document = MergusRunStatus {
        contract: MergusRunStatus::NAME.to_owned(),
        contract_version: i64::from(MergusRunStatus::VERSION),
        run_id: run_id.to_owned(),
        status,
        command: state.command.clone(),
        environment: state.environment.clone(),
        exit_code: exit_code(state),
        current_steps: state
            .current_steps
            .iter()
            .map(|step| CurrentStep {
                step_id: step.step_id.clone(),
                model: step.model.clone(),
                started_at: step.started_at.clone(),
            })
            .collect(),
        report,
        timed_out,
    };
    validate(&document).map_err(|error| internal(error.text()))
}
