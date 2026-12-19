//! `mergus schedule`, `schedule status`, `schedule pause` and `schedule resume`
//! (MG-REQ-0748, MG-REQ-0750): the scheduler of one environment, and what reads and changes
//! its state with or without a scheduler running.

mod sources;
mod world;

use mergus_ops::OpsSettings;
use mergus_ops::alerts::{AlertKind, Findings, Resolved};
use mergus_project::{Configuration, read_configuration};
use mergus_runtime::{
    NOT_SCHEDULED, SCHEDULED, ScheduleError, ScheduleFiles, ScheduleOutput, ScheduleWorld,
    Scheduler, SchedulerPorts, Signals, StatusFacts, child_environment, schedule_status,
    scratch_dir,
};

use world::World;
pub(crate) use world::breach_findings;

use crate::args::Invocation;
use crate::commands::Command;
use crate::diagnostic::Diagnostic;
use crate::error::CliError;
use crate::exit;
use crate::ops::alerts::Alerts;
use crate::output::Output;
use crate::project;
use crate::run::Ports;
use crate::validate::collect;

/// The reason `schedule pause` gives.
const PAUSED: &str = "paused by `mergus schedule pause`";

/// The exit code and the diagnostics of a command.
type Ended = (u8, Vec<Diagnostic>);

/// Runs `schedule` or one of its subcommands for `invocation` on the environment of `ports`,
/// which the caller checked is declared (MG-REQ-1206.3).
///
/// # Errors
///
/// Fails when the project cannot be found or read, or the output cannot be written.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    // MG-REQ-0748.1 and MG-REQ-1227: only `prod` and `staging` are scheduled.
    if !SCHEDULED.contains(&ports.env) {
        let message = format!(
            "`{}` is not scheduled: `mergus schedule` runs only `prod` and `staging`",
            ports.env
        );
        return Ok((
            exit::SUCCESS,
            vec![Diagnostic::of_code(NOT_SCHEDULED, message)],
        ));
    }
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let settings = OpsSettings::of_project(&root, Some(&configuration.project.value));
    let files = ScheduleFiles::new(&settings.dir, ports.env);
    let world = World {
        ports,
        root: root.clone(),
        python: python(ports, &root, output.run_id()),
        host: ports.environment.host_name().unwrap_or_default(),
    };
    match invocation.command {
        Command::ScheduleStatus => status(ports, &world, &files, output),
        Command::SchedulePause => {
            change(ports, &files, true, output).map(|()| (exit::SUCCESS, Vec::new()))
        }
        Command::ScheduleResume => resume(ports, &configuration, &settings, &files, output),
        _ => run(ports, world, files, output),
    }
}

/// The Python of the project's `.py` models, located once; `None` when there is none.
fn python(
    ports: &Ports<'_>,
    root: &std::path::Path,
    run_id: &str,
) -> Option<Box<dyn mergus_ports::Python>> {
    let scratch = scratch_dir(root, run_id);
    let env = child_environment(&scratch.display().to_string(), ports.environment);
    ports.python.locate(root, env).ok()
}

/// `schedule status` (MG-REQ-0750.1).
fn status(
    ports: &Ports<'_>,
    world: &World<'_, '_>,
    files: &ScheduleFiles,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let unreadable = |error: String| CliError::Unreadable(error);
    let state = files
        .read(ports.files)
        .map_err(|error| unreadable(error.to_string()))?;
    let schedule = world.schedule().map_err(unreadable)?;
    let now = ports.clock.now();
    let fresh = world.freshness(now).map_err(unreadable)?;
    let lease = world.live_lease(now);
    let scheduler_running = matches!(ports.files.lock_existing(&files.scheduler_lock()), Ok(None));
    let facts = StatusFacts {
        environment: ports.env,
        scheduler_running,
        state: &state,
        lease: lease.as_ref(),
        schedule: &schedule,
        fresh: &fresh,
        now,
    };
    let document = schedule_status(&facts).map_err(CliError::Internal)?;
    if output.json() {
        output.hold_document(&document);
    } else {
        output.report(&lines(document.value()))?;
    }
    Ok((exit::SUCCESS, Vec::new()))
}

/// The human output of `schedule status`: one line per fact.
fn lines(document: &serde_json::Value) -> String {
    let text = |value: &serde_json::Value| value.as_str().unwrap_or("-").to_owned();
    let mut lines = vec![
        format!(
            "scheduler: {}",
            if document["scheduler_running"] == true {
                "running"
            } else {
                "not running"
            }
        ),
        match document["paused"].as_bool() {
            Some(true) => format!("paused: {}", text(&document["paused_reason"])),
            _ => "paused: no".to_owned(),
        },
        format!("failed runs: {}", document["failed_runs"]),
    ];
    if let Some(lease) = document.get("lease") {
        lines.push(format!(
            "lease: `{}` run {} on `{}` until {}",
            text(&lease["command"]),
            text(&lease["run_id"]),
            text(&lease["host"]),
            text(&lease["expires_at"])
        ));
    }
    if let Some(run) = document.get("run_in_progress") {
        lines.push(format!("run in progress: {}", text(&run["run_id"])));
    }
    if let Some(pending) = document.get("pending") {
        let reasons: Vec<String> = pending["reasons"]
            .as_array()
            .map(|reasons| reasons.iter().map(text).collect())
            .unwrap_or_default();
        lines.push(format!(
            "pending since {}: {}",
            text(&pending["since"]),
            reasons.join("; ")
        ));
    }
    if let Some(retry) = document.get("retry") {
        lines.push(format!(
            "retry at {}, {} left",
            text(&retry["at"]),
            retry["retries_left"]
        ));
    }
    for trigger in document["triggers"].as_array().into_iter().flatten() {
        lines.push(format!(
            "trigger {} ({}): next {}, last fired {}",
            text(&trigger["name"]),
            text(&trigger["kind"]),
            text(&trigger["next_at"]),
            text(&trigger["last_fired_at"])
        ));
    }
    for table in document["tables"].as_array().into_iter().flatten() {
        let age = table["age_seconds"]
            .as_i64()
            .map_or_else(|| "-".to_owned(), |age| format!("{age}s"));
        lines.push(format!(
            "table {} (fresh {}): age {age}, due at {}",
            text(&table["model"]),
            text(&table["fresh"]),
            text(&table["due_at"])
        ));
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// `schedule pause` or, with `paused` false, the state change of `schedule resume`
/// (MG-REQ-0750.2).
fn change(
    ports: &Ports<'_>,
    files: &ScheduleFiles,
    paused: bool,
    output: &mut Output<'_>,
) -> Result<(), CliError> {
    let changed = files.update(ports.files, ports.clock, |state| {
        state.paused = paused;
        if paused {
            state.paused_reason = Some(PAUSED.to_owned());
        } else {
            state.paused_reason = None;
            state.failed_runs = 0;
        }
    });
    let ((), warning) = changed.map_err(|error| CliError::Unreadable(error.to_string()))?;
    if let Some(warning) = warning {
        output.report(&format!("{warning}\n"))?;
    }
    let verb = if paused { "paused" } else { "resumed" };
    output.report(&format!("the schedule of `{}` is {verb}\n", ports.env))
}

/// `schedule resume`: the state, then the resolution of the `emergency_brake` incident
/// (MG-REQ-0750.2, MG-REQ-1125.3).
fn resume(
    ports: &Ports<'_>,
    configuration: &Configuration,
    settings: &OpsSettings,
    files: &ScheduleFiles,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    change(ports, files, false, output)?;
    let findings = Findings {
        opened: Vec::new(),
        resolved: vec![Resolved {
            kind: AlertKind::EmergencyBrake,
            model: None,
        }],
        duration_ms: None,
    };
    let alerts = Alerts::of_project(ports, Some(&configuration.project.value));
    let warnings = match alerts.record(ports, settings, output.run_id(), findings) {
        Ok(messages) => messages
            .into_iter()
            .map(|message| Diagnostic::warning_of_code(mergus_ops::alerts::ALERT_NOT_SENT, message))
            .collect(),
        Err(message) => vec![Diagnostic::warning_of_code(
            mergus_ops::LOAD_FAILED,
            format!("the `emergency_brake` incident was not resolved: {message}"),
        )],
    };
    Ok((exit::SUCCESS, warnings))
}

/// Where the scheduler prints: its decisions without `--json`, the event streams of its runs
/// with it (MG-REQ-0748.5).
struct Printing<'o, 'a> {
    output: &'o mut Output<'a>,
    failed: Option<CliError>,
}

impl ScheduleOutput for Printing<'_, '_> {
    fn decision(&mut self, line: &str) {
        if !self.output.json()
            && let Err(error) = self.output.report(&format!("{line}\n"))
        {
            self.failed.get_or_insert(error);
        }
    }

    fn event(&mut self, line: &str) {
        if let Err(error) = self.output.passthrough(line) {
            self.failed.get_or_insert(error);
        }
    }
}

/// `schedule`: runs the scheduler until it is stopped (MG-REQ-0748).
fn run(
    ports: &Ports<'_>,
    world: World<'_, '_>,
    files: ScheduleFiles,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let signals = Signals {
        interrupt: ports.cancel.clone(),
        interrupt_again: ports.cancel_again.clone(),
        terminate: mergus_runtime::CancelToken::new(),
    };
    ports.spawner.on_termination(signals.terminate.clone());
    let root = world.root.clone();
    let host = world.host.clone();
    let scheduler = Scheduler {
        ports: SchedulerPorts {
            files: ports.files,
            clock: ports.clock,
            spawner: ports.spawner,
        },
        world: &world,
        files,
        root,
        host,
        json: output.json(),
        run_options: Vec::new(),
    };
    let json = output.json();
    let mut printing = Printing {
        output: &mut *output,
        failed: None,
    };
    match scheduler.run(&signals, &mut printing) {
        Ok(code) => {
            if let Some(error) = printing.failed {
                return Err(error);
            }
            if json {
                output.discard_held();
            }
            Ok((code, Vec::new()))
        }
        Err(error @ ScheduleError::Running { .. }) => {
            let code = error.code().unwrap_or_default();
            Ok((
                exit::SUCCESS,
                vec![Diagnostic::of_code(code, error.to_string())],
            ))
        }
        Err(error) => Err(CliError::Unreadable(error.to_string())),
    }
}
