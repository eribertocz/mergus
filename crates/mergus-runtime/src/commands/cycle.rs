//! The one path every command goes through: its project, its idempotency key, its journal, its
//! events, its diagnostics and its exit code.

use mergus_contracts::generated::mergus_events_v1::{Actor, ActorKind};
use mergus_ops::JournalLock;
use mergus_ports::FileSystem;

use crate::{Done, Listener, Message, Outcome};

use super::args::{self, Invocation};
use super::audit::audit_verify;
use super::diagnostic::group;
use super::doctor::doctor;
use super::environment::undeclared;
use super::error::CliError;
use super::halt::Halt;
use super::idempotency::{self, Found};
use super::init::init;
use super::ops::Ops;
use super::output::{Output, diagnostic_line, internal_line};
use super::ports::Ports;
use super::project::{self, ProjectEnvironment};
use super::scaffold::{add_source, new_model};
use super::secret::secret_set;
use super::table::{Command, DRY_RUN, ENV, IDEMPOTENCY_KEY, PROJECT_FILE};
use super::validate::validate_command;
use super::{
    backup, cli_schema, diff, exit, explain, ls, plan, preview, python, rollback, run, run_id,
    run_status, schedule, status, why,
};
use mergus_contracts::Diagnostic;

/// The last exit code of an internal error (MG-REQ-1128.3).
const INTERNAL_LAST: u8 = 19;

/// The exit code of a command and the diagnostics it ends with.
pub type Ending = (u8, Vec<Diagnostic>);

/// The commands that are not in this crate yet; `None` for any other.
pub type Rest<'r> =
    &'r dyn Fn(&Ports<'_>, &Invocation, &mut Output<'_>) -> Option<Result<Ending, CliError>>;

/// How one call of a command ended.
struct Ended {
    /// What its caller gets.
    done: Done,
    /// The lock of its journal, released last (MG-REQ-1102.6).
    lock: Option<JournalLock>,
    /// Whether it stopped on a refused confirmation (MG-REQ-1307.5).
    refused: bool,
}

impl Ended {
    /// Releases the journal lock and returns what the caller gets.
    fn release(self, files: &dyn FileSystem) -> Done {
        if let Some(lock) = self.lock {
            lock.release(files);
        }
        self.done
    }
}

/// Performs the command of `words`, heard by `listener`, and returns how it ended
/// (MG-REQ-0262). A command given `--idempotency-key` runs at most once per key and
/// arguments (MG-REQ-1313). The journal lock of the command is released last, after its
/// idempotency result (MG-REQ-1102.6). With `--project-file` it works on the project of that
/// file, or stops with `MG-1320` (MG-REQ-1354.2).
pub fn perform(
    ports: &Ports<'_>,
    words: &[String],
    listener: &mut dyn Listener,
    rest: Rest<'_>,
) -> Done {
    let parsed = args::parse(words).ok();
    let given = parsed.as_ref().and_then(|it| it.value(PROJECT_FILE));
    let Some(given) = given else {
        return in_project(ports, (words, parsed), listener, rest);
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
        Some(_) => once(ports, words, refused, listener, rest).release(ports.files),
        None => in_project(ports, (words, parsed), listener, rest),
    }
}

/// Performs the command of `words`, `parsed` when they are valid, on the project found from
/// the current directory of `ports`.
fn in_project(
    ports: &Ports<'_>,
    (words, parsed): (&[String], Option<Invocation>),
    listener: &mut dyn Listener,
    rest: Rest<'_>,
) -> Done {
    let keyed = parsed.filter(|invocation| invocation.value(IDEMPOTENCY_KEY).is_some());
    let Some(invocation) = keyed else {
        return once(ports, words, None, listener, rest).release(ports.files);
    };
    let claim = match idempotency::find(ports, &invocation) {
        Ok(Found::Claimed(claim)) => claim,
        Ok(Found::Replay(kept)) => {
            let mut done = Done::default();
            if listener.replay(&kept.transcript).is_ok() {
                done.exit_code = kept.exit_code;
                return done;
            }
            if let Ok(line) = internal_line(ports.clock, &run_id::draw(ports.random)) {
                // Nothing is left to report a failure to say it to.
                let _ = listener.hear(Message::Log(&line));
            }
            done.exit_code = exit::INTERNAL;
            return done;
        }
        Ok(Found::Refused(error)) | Err(error) => {
            return once(ports, words, Some(error), listener, rest).release(ports.files);
        }
    };
    let ended = once(ports, words, None, listener, rest);
    // MG-REQ-1313.3: neither a retryable result nor a refused confirmation is kept, and the
    // claim is released.
    let settled = if !idempotency::is_kept(ended.done.exit_code) || ended.refused {
        idempotency::release(ports, &claim)
    } else {
        let kept = idempotency::Kept {
            transcript: listener.transcript(),
            exit_code: ended.done.exit_code,
        };
        idempotency::keep(ports, &invocation, &claim.path, &kept)
    };
    finish(settled, ended, ports, listener)
}

/// Says the failure to keep or release the record of a keyed call, if any, and as a log line
/// (MG-REQ-1128.2), then releases the journal lock of `ended` and returns what the caller gets.
fn finish(
    settled: Result<(), CliError>,
    mut ended: Ended,
    ports: &Ports<'_>,
    listener: &mut dyn Listener,
) -> Done {
    if let Err(error) = settled {
        let run_id = ended.done.run_id.as_deref().unwrap_or_default();
        let line = diagnostic_line(ports.clock, run_id, (error.code(), false));
        let text = format!("error[{}]: {error}\n", error.code());
        let said = line
            .and_then(|line| listener.hear(Message::Log(&line)))
            .and_then(|()| listener.hear(Message::Unexpected(&text)));
        if said.is_err() {
            ended.done.exit_code = exit::INTERNAL;
        }
    }
    ended.release(ports.files)
}

/// Performs the command of `words` once, or reports `failure` in its place.
fn once(
    ports: &Ports<'_>,
    words: &[String],
    failure: Option<CliError>,
    listener: &mut dyn Listener,
    rest: Rest<'_>,
) -> Ended {
    let mut output = Output::new(
        Box::new(listener),
        args::wants_json(words),
        (ports.clock, ports.files),
        ports.random,
    );
    // MG-REQ-1541.2, MG-REQ-1541.3: state of another version stops a command that needs it.
    let failure = failure.or_else(|| super::migrate::refused(ports, words));
    let code = match drive(ports, words, failure, &mut output, rest) {
        Ok(code) => code,
        Err(error) => {
            output.internal(&error);
            exit::INTERNAL
        }
    };
    log_if_internal(code, &mut output);
    Ended {
        done: output.done(code),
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
    rest: Rest<'_>,
) -> Result<u8, CliError> {
    let mut code = exit::SUCCESS;
    let diagnostics = match args::parse(arguments) {
        Err(error) => vec![Diagnostic::from(&error)],
        Ok(invocation) if invocation.command == Command::Schema => {
            output.outcome(Outcome::Document(cli_schema::document(&invocation)?))?;
            return Ok(exit::SUCCESS);
        }
        Ok(invocation) => {
            let env = invocation.value(ENV).unwrap_or(mergus_project::PROD);
            // MG-REQ-1102.1 and MG-REQ-1222.4: only `run`, `backfill` and `promote` journal.
            // MG-REQ-1102.4: the journals other runs left are loaded before anything else.
            // MG-REQ-1108.1: who started them is the account of the process.
            if invocation.command.journals() {
                let retries_left = super::limits::retries_of(&invocation);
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
                    let (ended, mut found) = dispatch(ports, &invocation, output, rest)
                        .unwrap_or_else(|error| (exit::SUCCESS, vec![Diagnostic::from(&error)]));
                    code = ended;
                    found.extend(super::migrate::deprecated(ports, invocation.command));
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

/// Performs the command of `invocation` and returns the exit code it ends with and its
/// diagnostics.
fn dispatch(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
    rest: Rest<'_>,
) -> Result<Ending, CliError> {
    if let Some(ended) = rest(ports, invocation, output) {
        return ended;
    }
    match invocation.command {
        Command::Run | Command::Backfill => run::command(ports, invocation, output),
        Command::Rollback => rollback::command(ports, invocation, output),
        Command::RunStatus => run_status::command(ports, invocation, output),
        command if command.schedules() => schedule::command(ports, invocation, output),
        Command::Fmt => super::fmt::command(ports, invocation, output),
        Command::Migrate => super::migrate::command(ports, invocation, output),
        _ => {
            let found = match invocation.command {
                Command::Ls => ls::command(ports, invocation, output),
                Command::Explain => explain::command(ports, invocation, output),
                Command::Plan => plan::command(ports, invocation, output),
                Command::Preview => preview::command(ports, invocation, output),
                Command::Why => why::command(ports, invocation, output),
                _ => execute(ports, invocation, output).map_err(Halt::from),
            };
            found.map_or_else(Halt::ending, |found| Ok((exit::SUCCESS, found)))
        }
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
        Some(error) => Ok(Some(Diagnostic::from(&error))),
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
        Command::Doctor => return doctor(ports, invocation, output),
        Command::SecretSet => return secret_set(ports, invocation, output),
        Command::Status | Command::Lineage | Command::Audit => {
            return status::report(ports, invocation, output);
        }
        Command::Diff => return diff::command(ports, invocation, output),
        Command::Init => init(ports, invocation, output)?,
        Command::NewModel => new_model(ports, invocation)?,
        Command::AddSource => add_source(ports, invocation)?,
        // `schema` and the others are performed by [`drive`] and [`dispatch`].
        command => {
            return Err(CliError::Internal(format!(
                "`{}` is not run here",
                command.name()
            )));
        }
    };
    let dry_run = invocation.flag(DRY_RUN);
    let paths = plan.paths(ports.files)?;
    if !dry_run {
        plan.apply(ports.files, ports.database)?;
    }
    output.outcome(Outcome::Created { paths, dry_run })?;
    Ok(Vec::new())
}
