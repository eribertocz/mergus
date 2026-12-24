//! `mergus schedule`, `schedule status`, `schedule pause` and `schedule resume`
//! (MG-REQ-0748, MG-REQ-0750): the scheduler of one environment, and what reads and changes
//! its state with or without a scheduler running.

mod human;
mod sources;
pub(crate) mod world;

use mergus_ops::OpsSettings;
use mergus_ops::alerts::{AlertKind, Findings, Resolved};
use mergus_ports::{ParseOnce, ReadOnce};
use mergus_project::{Configuration, read_configuration};
use mergus_runtime::{
    NOT_SCHEDULED, SCHEDULED, ScheduleError, ScheduleFiles, ScheduleOutput, ScheduleWorld,
    Scheduler, SchedulerPorts, Signals, StatusFacts, schedule_status,
};

pub(crate) use world::breach_findings;
use world::{Turn, World};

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
    // MG-REQ-1355.1: a turn of the scheduler reads and parses each file of the project once.
    let files = ReadOnce::new(ports.files, project::is_project_file);
    let parser = ParseOnce::new(ports.sql_parser);
    let ports = &ports.reading_with(&files, &parser);
    let turn = Turn::new(&files, &parser);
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
        turn,
        root: root.clone(),
        python: python(ports, &root, output)?,
        host: ports.environment.host_name().unwrap_or_default(),
        run_id: output.run_id().to_owned(),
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

/// The Python of the project's `.py` models, located once; `None` when there is none,
/// and then the warning `MG-0719` is printed for a person, as the scheduler prints only the
/// streams of its runs (MG-REQ-0731.5, MG-REQ-0748.5).
fn python(
    ports: &Ports<'_>,
    root: &std::path::Path,
    output: &mut Output<'_>,
) -> Result<Option<Box<dyn mergus_ports::Python>>, CliError> {
    match crate::freshness::project_python(ports, root, output.run_id()) {
        Ok(python) => Ok(python),
        Err(warning) => output.aside(&warning).map(|()| None),
    }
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
        output.report(&human::lines(document.value()))?;
    }
    Ok((exit::SUCCESS, Vec::new()))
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
            state.brake_unrecorded = false;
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

/// The signals of the scheduler: the first and second Ctrl-C of `ports`, and a termination
/// request (MG-REQ-0748.6).
fn signals(ports: &Ports<'_>) -> Signals {
    let signals = Signals {
        interrupt: ports.cancel.clone(),
        interrupt_again: ports.cancel_again.clone(),
        terminate: mergus_runtime::CancelToken::new(),
    };
    ports.spawner.on_termination(signals.terminate.clone());
    signals
}

/// `schedule`: runs the scheduler until it is stopped (MG-REQ-0748).
fn run(
    ports: &Ports<'_>,
    world: World<'_, '_>,
    files: ScheduleFiles,
    output: &mut Output<'_>,
) -> Result<Ended, CliError> {
    let signals = signals(ports);
    let scheduler = Scheduler {
        ports: SchedulerPorts {
            files: ports.files,
            clock: ports.clock,
            spawner: ports.spawner,
            random: ports.random,
        },
        world: &world,
        files,
        root: world.root.clone(),
        host: world.host.clone(),
        json: output.json(),
        run_options: Vec::new(),
    };
    let json = scheduler.json;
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
