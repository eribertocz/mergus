//! One run of the binary: arguments in, output and exit code out.
// size: every command is dispatched here, one arm each, with the start and the end of its run

use std::io::Write;

use mergus_contracts::generated::mergus_events_v1::{Actor, ActorKind};
use mergus_ops::JournalLock;
use mergus_ports::{FileSystem, ParseOnce, ReadOnce};

use crate::args::{self, Invocation};
use crate::audit::audit_verify;
use crate::commands::{
    Command, DRY_RUN, ENV, EXCLUDE, IDEMPOTENCY_KEY, PARAMETERS, PROJECT_FILE, SELECTION,
};
use crate::diagnostic::{Diagnostic, group};
use crate::doctor::doctor;
use crate::environment::{of_environment, undeclared};
use crate::error::CliError;
use crate::execution::found::selected;
use crate::explain::explain;
use crate::idempotency::{self, Found, Tee};
use crate::init::{init, next_steps};
use crate::mode::{colors, detect};
use crate::models::Whole;
use crate::ops::Ops;
use crate::output::{Output, diagnostic_line, log_internal, parameters};
use crate::planning::plan;
use crate::project::{self, ProjectEnvironment};
use crate::scaffold::{add_source, new_model};
use crate::secret::secret_set;
use crate::selection::{listed, listing};
use crate::validate::validate_command;
use crate::{
    backup, cli_schema, diff, execution, exit, models, promote, python, rollback, run_id,
    run_status, schedule, status,
};

pub(crate) use crate::ports::{Answers, Ports, SecretInput};

/// The last exit code of an internal error (MG-REQ-1128.3).
const INTERNAL_LAST: u8 = 19;

/// How one call of a command ended.
struct Ended {
    /// Its exit code.
    code: u8,
    /// The lock of its journal, released last (MG-REQ-1102.6).
    lock: Option<JournalLock>,
    /// Whether it stopped on a refused confirmation (MG-REQ-1307.5).
    refused: bool,
    /// Its `run_id` when `--json` is given, whose standard error holds only log lines
    /// (MG-REQ-1128).
    logged: Option<String>,
}

impl Ended {
    /// Releases the journal lock and returns the exit code.
    fn release(self, files: &dyn FileSystem) -> u8 {
        if let Some(lock) = self.lock {
            lock.release(files);
        }
        self.code
    }
}

/// Runs the command of the arguments of `ports.environment` and returns its exit code
/// (MG-REQ-0262). A command given `--idempotency-key` runs at most once per key and
/// arguments (MG-REQ-1313). The journal lock of the command is released last, after its
/// idempotency result (MG-REQ-1102.6). With `--project-file` it works on the project of that
/// file, or stops with `MG-1320` (MG-REQ-1354.2). `--version` alone prints the version and
/// reads nothing (MG-REQ-1354.1); so does `--help`, which prints what the binary or a command
/// accepts.
pub(crate) fn run(ports: &Ports<'_>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let arguments = ports.environment.args();
    if args::wants_version(&arguments) {
        let line = format!("{} {}\n", crate::name::PRODUCT, env!("CARGO_PKG_VERSION"));
        return match stdout.write_all(line.as_bytes()) {
            Ok(()) => exit::SUCCESS,
            Err(_) => exit::INTERNAL,
        };
    }
    if let Some(help) = args::help(&arguments) {
        return match stdout.write_all(help.as_bytes()) {
            Ok(()) => exit::SUCCESS,
            Err(_) => exit::INTERNAL,
        };
    }
    let parsed = args::parse(&arguments).ok();
    let given = parsed.as_ref().and_then(|it| it.value(PROJECT_FILE));
    let Some(given) = given else {
        return in_project(ports, (&arguments, parsed), stdout, stderr);
    };
    let (root, refused) = match project::of_file(ports.environment, ports.files, given) {
        Ok(root) => (Some(root), None),
        Err(error) => (None, Some(error)),
    };
    let environment = ProjectEnvironment {
        inner: ports.environment,
        root,
    };
    let ports = &ports.with_environment(&environment);
    match refused {
        Some(_) => once(ports, &arguments, refused, stdout, stderr).release(ports.files),
        None => in_project(ports, (&arguments, parsed), stdout, stderr),
    }
}

/// Runs the command of `arguments`, `parsed` when they are valid, on the project found from
/// the current directory of `ports`.
fn in_project(
    ports: &Ports<'_>,
    (arguments, parsed): (&[String], Option<Invocation>),
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let keyed = parsed.filter(|invocation| invocation.value(IDEMPOTENCY_KEY).is_some());
    let Some(invocation) = keyed else {
        return once(ports, arguments, None, stdout, stderr).release(ports.files);
    };
    let claim = match idempotency::find(ports, &invocation) {
        Ok(Found::Claimed(claim)) => claim,
        Ok(Found::Replay(outcome)) => {
            return match idempotency::replay(&outcome, stdout, stderr) {
                Ok(()) => outcome.exit_code,
                Err(_) => {
                    if args::wants_json(arguments) {
                        log_internal(stderr, ports.clock, &run_id::draw(ports.random));
                    }
                    exit::INTERNAL
                }
            };
        }
        Ok(Found::Refused(error)) | Err(error) => {
            return once(ports, arguments, Some(error), stdout, stderr).release(ports.files);
        }
    };
    // The output streams as the command runs, and the record keeps a copy of it.
    let mut out = Tee::new(stdout);
    let mut err = Tee::new(stderr);
    let ended = once(ports, arguments, None, &mut out, &mut err);
    // MG-REQ-1313.3: neither a retryable result nor a refused confirmation is kept, and the
    // claim is released.
    if !idempotency::is_kept(ended.code) || ended.refused {
        let released = idempotency::release(ports, &claim);
        return finish(released, ended, ports, stderr);
    }
    let kept = idempotency::Outcome {
        stdout: out.copy,
        stderr: err.copy,
        exit_code: ended.code,
    };
    let kept_result = idempotency::keep(ports, &invocation, &claim.path, &kept);
    finish(kept_result, ended, ports, stderr)
}

/// Reports the failure to keep or release the record of a keyed call, if any, on `stderr`,
/// as a log line with `--json` (MG-REQ-1128.2), then releases the journal lock of `ended` and
/// returns its exit code.
fn finish(
    result: Result<(), CliError>,
    ended: Ended,
    ports: &Ports<'_>,
    stderr: &mut dyn Write,
) -> u8 {
    if let Err(error) = result {
        let written = match &ended.logged {
            Some(run_id) => {
                diagnostic_line(stderr, ports.clock, run_id, (error.code(), false)).is_ok()
            }
            None => {
                let text = format!("error[{}]: {error}\n", error.code());
                stderr.write_all(text.as_bytes()).is_ok()
            }
        };
        if !written {
            ended.release(ports.files);
            return exit::INTERNAL;
        }
    }
    ended.release(ports.files)
}

/// Runs the command of `arguments` once, or reports `failure` in its place.
fn once(
    ports: &Ports<'_>,
    arguments: &[String],
    failure: Option<CliError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Ended {
    // MG-REQ-1355.1: these commands read and parse each file of the project once.
    let files = ReadOnce::new(ports.files, project::is_project_file);
    let parser = ParseOnce::new(ports.sql_parser);
    let reading = ports.reading_with(&files, &parser);
    let reads_once = args::parse(arguments).is_ok_and(|it| it.command.reads_project_once());
    let ports = if reads_once { &reading } else { ports };
    reported(ports, arguments, failure, stdout, stderr)
}

/// Runs the command of `arguments`, or reports `failure` in its place, and logs an internal
/// error.
fn reported(
    ports: &Ports<'_>,
    arguments: &[String],
    failure: Option<CliError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Ended {
    let mode = detect(
        args::wants_json(arguments),
        ports.terminal,
        ports.environment,
    );
    let color = colors(mode, ports.environment);
    let mut output = Output::new(
        mode,
        color,
        (ports.clock, ports.files),
        ports.random,
        stdout,
        stderr,
    );
    output.hide(arguments);
    // MG-REQ-1541.2, MG-REQ-1541.3: state of another version stops a command that needs it.
    let failure = failure.or_else(|| crate::migrate::refused(ports, arguments));
    let failed = failure.is_some();
    let ended = status::alone(ports, arguments, failed, &mut output)
        .and_then(|alone| match alone {
            Some(code) => Ok(Some(code)),
            None => diff::alone(ports, arguments, failed, &mut output),
        })
        .and_then(|alone| match alone {
            Some(code) => Ok(code),
            None => drive(ports, arguments, failure, &mut output),
        });
    let code = match ended {
        Ok(code) => code,
        Err(error) => {
            output.internal(&error);
            exit::INTERNAL
        }
    };
    log_if_internal(code, &mut output);
    Ended {
        code,
        logged: output.json().then(|| output.run_id().to_owned()),
        lock: output.take_journal_lock(),
        refused: output.refused(),
    }
}

/// Writes the log line of an internal error when `code` is one (MG-REQ-1128.3).
fn log_if_internal(code: u8, output: &mut Output<'_>) {
    if (exit::INTERNAL..=INTERNAL_LAST).contains(&code) {
        output.log_internal();
    }
}

/// Parses `arguments`, runs the command, or reports `failure` in its place, and reports every
/// diagnostic, grouped by file (MG-REQ-1323). An invalid command line reports its diagnostic
/// without `run_started` (MG-REQ-0297). `schema` prints its document alone (MG-REQ-1348). A
/// cancelled run ends with exit code 7 (MG-REQ-0710.2). A command that reads `project.toml`
/// works on the environment `--env` selects, and stops with `MG-1201` when it is not
/// declared (MG-REQ-1206.3).
fn drive<'a>(
    ports: &Ports<'a>,
    arguments: &[String],
    failure: Option<CliError>,
    output: &mut Output<'a>,
) -> Result<u8, CliError> {
    let mut code = exit::SUCCESS;
    let diagnostics = match args::parse(arguments) {
        Err(error) => vec![Diagnostic::of_cli(&error)],
        Ok(invocation) if invocation.command == Command::Schema => {
            output.document(&cli_schema::document(&invocation)?)?;
            return Ok(exit::SUCCESS);
        }
        Ok(invocation) => {
            let env = invocation.value(ENV).unwrap_or(mergus_project::PROD);
            output.set_verbosity(invocation.verbosity);
            // MG-REQ-1102.1 and MG-REQ-1222.4: only `run`, `backfill` and `promote` journal.
            // MG-REQ-1102.4: the journals other runs left are loaded before anything else.
            // MG-REQ-1108.1: who started them is the account of the process.
            if invocation.command.journals() {
                let retries_left = crate::limits::retries_of(&invocation);
                let ops = Ops::open(ports, output.run_id())
                    .map(|ops| ops.with_retries_left(retries_left));
                output.attach(ops, actor(ports)?);
            }
            let ports = &ports.on_environment(env);
            output.set_environment(env);
            output.started(invocation.command, arguments)?;
            output.ops_warnings()?;
            match refused(ports, &invocation, failure)? {
                Some(diagnostic) => vec![diagnostic],
                None => {
                    let (ended, mut found) = dispatch(ports, &invocation, output)
                        .unwrap_or_else(|error| (exit::SUCCESS, vec![Diagnostic::of_cli(&error)]));
                    code = ended;
                    found.extend(crate::migrate::deprecated(ports, invocation.command));
                    found
                }
            }
        }
    };
    for diagnostic in &group(diagnostics) {
        code = code.max(output.diagnostic(diagnostic)?);
    }
    output.print_after_diagnostics()?;
    output.finished(code)?;
    Ok(code)
}

/// Runs the command of `invocation` and returns the exit code it ends with and its
/// diagnostics.
fn dispatch(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<(u8, Vec<Diagnostic>), CliError> {
    match invocation.command {
        Command::Run | Command::Backfill => execution::run(ports, invocation, output),
        Command::Preview => crate::preview::command(ports, invocation, output),
        Command::Dev => {
            let preview = crate::preview::LastStep::new(invocation);
            if let Some(refused) = preview.refused(ports)? {
                return Ok((exit::SUCCESS, vec![refused]));
            }
            crate::dev::dev(ports, invocation, &preview, output)
                .map(|()| (exit::SUCCESS, Vec::new()))
        }
        Command::Promote => promote::command(ports, invocation, output),
        Command::Rollback => rollback::command(ports, invocation, output),
        Command::RunStatus => run_status::command(ports, invocation, output),
        command if command.schedules() => schedule::command(ports, invocation, output),
        Command::Why => crate::why::command(ports, invocation, output),
        Command::Fmt => crate::fmt::command(ports, invocation, output),
        Command::Migrate => crate::migrate::command(ports, invocation, output),
        // MG-REQ-0708: a plan may create the Python environment, which Ctrl-C stops.
        _ => match execute(ports, invocation, output) {
            Err(_) if invocation.command == Command::Plan && ports.cancel.is_cancelled() => {
                Ok((exit::CANCELLED, Vec::new()))
            }
            found => found.map(|found| (exit::SUCCESS, found)),
        },
    }
}

/// The person who started the command: the account the operating system reports for the
/// process, never a variable, an argument or a project file (MG-REQ-1108.1).
///
/// # Errors
///
/// Fails with [`CliError::Internal`] when the system cannot say: a run with no actor is not
/// possible.
fn actor(ports: &Ports<'_>) -> Result<Actor, CliError> {
    let id = ports
        .environment
        .account()
        .map_err(|error| CliError::Internal(format!("who started the run is unknown: {error}")))?;
    Ok(Actor {
        id,
        kind: ActorKind::Person,
        on_behalf_of: None,
    })
}

/// The diagnostic that stops `invocation` before it runs: `failure`, else, for a command
/// that reads `project.toml`, an undeclared environment (MG-REQ-1206.3).
fn refused(
    ports: &Ports<'_>,
    invocation: &Invocation,
    failure: Option<CliError>,
) -> Result<Option<Diagnostic>, CliError> {
    match failure {
        Some(error) => Ok(Some(Diagnostic::of_cli(&error))),
        None if invocation.command.has_environment() => undeclared(ports),
        None => Ok(None),
    }
}

/// Runs the command of `invocation` and returns the diagnostics it found.
fn execute(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let plan = match invocation.command {
        Command::PythonInstall | Command::PythonRemove | Command::PythonStatus => {
            return python::command(ports, invocation.command, output);
        }
        Command::Validate => return validate_command(ports, output),
        Command::AuditVerify => return audit_verify(ports, output),
        Command::BackupVerify => return backup::verify(ports, invocation, output),
        Command::Ls => return ls(ports, invocation, output),
        Command::Doctor => return doctor(ports, invocation, output),
        Command::SecretSet => return secret_set(ports, invocation, output),
        Command::Plan => return plan(ports, invocation, output),
        Command::Status | Command::Lineage | Command::Audit => {
            return status::report(ports, invocation, output);
        }
        Command::Diff => return diff::command(ports, invocation, output),
        Command::Explain => {
            let argument = invocation.value("argument").unwrap_or_default();
            return explain(ports, argument, output);
        }
        Command::Init => init(ports, invocation, output)?,
        Command::NewModel => new_model(ports, invocation)?,
        Command::AddSource => add_source(ports, invocation)?,
        // `schema`, `run`, `backfill`, `preview`, `dev`, `promote`, `rollback`, `run status` and
        // `schedule` are run by [`drive`] and [`dispatch`].
        command => {
            return Err(CliError::Internal(format!(
                "`{}` is not run here",
                command.name()
            )));
        }
    };
    if invocation.flag(DRY_RUN) {
        output.report(&plan.listing(ports.files)?)?;
        return Ok(Vec::new());
    }
    plan.apply(ports.files, ports.database)?;
    if invocation.command == Command::Init {
        output.report(&next_steps())?;
    }
    Ok(Vec::new())
}

/// `mergus ls [<selection>]`: every selected model and why (MG-REQ-1305).
fn ls(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    if invocation.flag(PARAMETERS) {
        return ls_parameters(ports, output);
    }
    let Whole {
        project,
        read,
        warnings,
    } = match models::read(ports, output.run_id())? {
        Ok(whole) => whole,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let words = invocation.values(SELECTION);
    let asked = (words.as_slice(), invocation.value(EXCLUDE));
    let selected = match selected(ports, &project, &read.configuration, asked)? {
        Ok(selected) => selected,
        Err(diagnostics) => return Ok([warnings, diagnostics].concat()),
    };
    output.set_result(listed(&selected));
    output.report(&listing(&selected)).map(|()| warnings)
}

/// `mergus ls --parameters`: every parameter a step may use, with its value for the selected
/// environment and the models that read it (MG-REQ-0698). Without the project's Python, the
/// `.py` models that read one are not known, which `MG-0719` says.
fn ls_parameters(ports: &Ports<'_>, output: &mut Output<'_>) -> Result<Vec<Diagnostic>, CliError> {
    let Whole {
        project,
        read,
        warnings,
    } = match models::read(ports, output.run_id())? {
        Ok(whole) => whole,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let selected = of_environment(ports, &read.configuration)?;
    let listed = parameters::declared_parameters(&project, &selected.parameters);
    output.report(&parameters::text(&listed))?;
    output.set_result(parameters::result(listed));
    Ok(warnings)
}
