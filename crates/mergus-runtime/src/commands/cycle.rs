//! The one path every command goes through: its project, its idempotency key, its journal, its
//! events, its diagnostics and its exit code.

use mergus_contracts::generated::mergus_events_v1::{Actor, ActorKind};
use mergus_ops::JournalLock;
use mergus_ports::{FileSystem, ParseOnce, ReadOnce};

use crate::{Done, Listener, Message, Outcome};

use super::args::{self, Invocation, Presentation};
use super::audit::audit_verify;
use super::diagnostic::group;
use super::doctor::doctor;
use super::environment::undeclared;
use super::error::{CommandError, unexpected};
use super::halt::Halt;
use super::idempotency::{self, Found};
use super::init::init;
use super::name::VERSION;
use super::ops::Ops;
use super::output::{Output, diagnostic_line, internal_line};
use super::ports::Ports;
use super::project::{self, ProjectEnvironment};
use super::scaffold::{add_source, new_model};
use super::secret::secret_set;
use super::table::{Command, DRY_RUN, ENV, IDEMPOTENCY_KEY, PROJECT_FILE};
use super::validate::validate_command;
use super::{
    backup, cli_schema, dev, diff, exit, explain, language, ls, plan, preview, promote, python,
    rollback, run, run_id, run_status, schedule, status, trace, ui, why,
};
use mergus_contracts::{Diagnostic, Text, text};

/// The last exit code of an internal error (MG-REQ-1128.3).
const INTERNAL_LAST: u8 = 19;

/// The exit code of a command and the diagnostics it ends with.
pub(crate) type Ending = (u8, Vec<Diagnostic>);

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
/// file, or stops with `MG-1320` (MG-REQ-1354.2). `--version` alone says the version
/// (MG-REQ-1354.1), and `--help` what the binary or a command accepts (MG-REQ-1356).
pub(crate) fn perform(ports: &Ports<'_>, words: &[String], listener: &mut dyn Listener) -> Done {
    let asked = if args::wants_version(words) {
        Some(Outcome::Version(VERSION))
    } else {
        args::help(words).map(Outcome::Help)
    };
    if let Some(asked) = asked {
        return only(asked, listener);
    }
    let parsed = args::parse(words).ok();
    let given = parsed.as_ref().and_then(|it| it.value(PROJECT_FILE));
    let Some(given) = given else {
        return in_project(ports, (words, parsed), listener);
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
        Some(_) => once(ports, words, refused, listener).release(ports.files),
        None => in_project(ports, (words, parsed), listener),
    }
}

/// Says only `outcome`, the version or the help, which read nothing and have no event
/// (MG-REQ-1354.1).
fn only(outcome: Outcome, listener: &mut dyn Listener) -> Done {
    let mut done = Done::default();
    if listener.hear(Message::Outcome(&outcome)).is_err() {
        done.exit_code = exit::INTERNAL;
    }
    done.outcome = Some(outcome);
    done
}

/// Performs the command of `words`, `parsed` when they are valid, on the project found from
/// the current directory of `ports`.
fn in_project(
    ports: &Ports<'_>,
    (words, parsed): (&[String], Option<Invocation>),
    listener: &mut dyn Listener,
) -> Done {
    let trace = trace::of(ports.environment);
    let keyed = parsed.filter(|invocation| invocation.value(IDEMPOTENCY_KEY).is_some());
    let Some(invocation) = keyed else {
        return once(ports, words, None, listener).release(ports.files);
    };
    let claim = match idempotency::find(ports, &invocation) {
        Ok(Found::Claimed(claim)) => claim,
        Ok(Found::Replay(kept)) => {
            let mut done = Done::default();
            if listener.replay(&kept.transcript).is_ok() {
                done.exit_code = kept.exit_code;
                return done;
            }
            if let Ok(line) =
                internal_line(ports.clock, (&run_id::draw(ports.random), trace.as_ref()))
            {
                // Nothing is left to report a failure to say it to.
                let _ = listener.hear(Message::Log(&line));
            }
            done.exit_code = exit::INTERNAL;
            return done;
        }
        Ok(Found::Refused(error)) | Err(error) => {
            return once(ports, words, Some(error), listener).release(ports.files);
        }
    };
    let ended = once(ports, words, None, listener);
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
    settled: Result<(), CommandError>,
    mut ended: Ended,
    ports: &Ports<'_>,
    listener: &mut dyn Listener,
) -> Done {
    if let Err(error) = settled {
        let run_id = ended.done.run_id.as_deref().unwrap_or_default();
        let trace = trace::of(ports.environment);
        let line = diagnostic_line(ports.clock, (run_id, trace.as_ref()), (error.code(), false));
        let text = unexpected(&error);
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
    failure: Option<CommandError>,
    listener: &mut dyn Listener,
) -> Ended {
    // MG-REQ-1355.1: these commands read and parse each file of the project once.
    let files = ReadOnce::new(ports.files, project::is_project_file);
    let parser = ParseOnce::new(ports.sql_parser);
    let reading = ports.reading_with(&files, &parser);
    let reads_once = args::parse(words).is_ok_and(|it| it.command.reads_project_once());
    let ports = if reads_once { &reading } else { ports };
    reported(ports, words, failure, listener)
}

/// Performs the command of `words`, or reports `failure` in its place, and logs an internal
/// error.
fn reported(
    ports: &Ports<'_>,
    words: &[String],
    failure: Option<CommandError>,
    listener: &mut dyn Listener,
) -> Ended {
    let asked = Presentation::of(words);
    let mut output = Output::new(
        Box::new(listener),
        asked.json,
        (ports.clock, ports.files),
        ports.random,
    )
    .traced(trace::of(ports.environment))
    .spoken(asked.language);
    output.hide(words);
    // MG-REQ-1541.2, MG-REQ-1541.3: state of another version stops a command that needs it.
    let failure = failure.or_else(|| super::migrate::refused(ports, words));
    let code = match drive(ports, words, failure, &mut output) {
        Ok(code) => code,
        Err(error) => {
            output.internal(&error);
            output.abandoned();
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
    failure: Option<CommandError>,
    output: &mut Output<'a>,
) -> Result<u8, CommandError> {
    let mut code = exit::SUCCESS;
    let language = language::invalid(arguments, ports.environment);
    // MG-REQ-1319.1: a variable never breaks `--json`.
    if let Some(warning) = language.as_ref().filter(|found| found.warning) {
        output.aside(warning)?;
    }
    let diagnostics = match args::parse(arguments) {
        Ok(_) if let Some(invalid) = language.filter(|found| !found.warning) => vec![invalid],
        Err(error) => vec![Diagnostic::from(&CommandError::from(error))],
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
                    let (ended, mut found) = dispatch(ports, &invocation, output)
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
) -> Result<Ending, CommandError> {
    match invocation.command {
        Command::Promote => promote::command(ports, invocation, output),
        Command::Run | Command::Backfill => run::command(ports, invocation, output),
        Command::Rollback => rollback::command(ports, invocation, output),
        Command::RunStatus => run_status::command(ports, invocation, output),
        Command::Schedule
        | Command::SchedulePause
        | Command::ScheduleResume
        | Command::ScheduleStatus => schedule::command(ports, invocation, output),
        Command::Fmt => super::fmt::command(ports, invocation, output),
        Command::Migrate => super::migrate::command(ports, invocation, output),
        _ => {
            let found = match invocation.command {
                Command::Ls => ls::command(ports, invocation, output),
                Command::Explain => explain::command(ports, invocation, output),
                Command::Plan => plan::command(ports, invocation, output),
                Command::Preview => preview::command(ports, invocation, output),
                Command::Dev => dev::command(ports, invocation, output),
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
/// Fails with [`CommandError::Internal`] when the system cannot say: a run with no actor is not
/// possible.
fn actor(ports: &Ports<'_>) -> Result<Actor, CommandError> {
    let id = ports.environment.account().map_err(|error| {
        CommandError::Internal(text!(
            "runtime-unknown-actor",
            error = error.text::<Text, _>()
        ))
    })?;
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
    failure: Option<CommandError>,
) -> Result<Option<Diagnostic>, CommandError> {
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
) -> Result<Vec<Diagnostic>, CommandError> {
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
        Command::Ui => return ui::command(ports, invocation, output),
        Command::Init => init(ports, invocation, output)?,
        Command::NewModel => new_model(ports, invocation)?,
        Command::AddSource => add_source(ports, invocation)?,
        // `schema` and the others are performed by [`drive`] and [`dispatch`].
        command => {
            return Err(CommandError::Internal(text!(
                "runtime-not-run-here",
                command = command.name()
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
