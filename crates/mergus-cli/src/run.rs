//! One run of the binary: arguments in, output and exit code out.

use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::path::Path;

use mergus_contracts::generated::mergus_events_v1::{Actor, ActorKind};
use mergus_ports::{
    Clock, Database, Environment, FileSystem, Keychain, PortError, Process, Python, Random,
    SqlParser,
};
use mergus_runtime::CancelToken;
use mergus_security::Witness;

use crate::args::{self, Invocation};
use crate::audit::audit_verify;
use crate::commands::{Command, DRY_RUN, ENV, EXCLUDE, IDEMPOTENCY_KEY, SELECTION};
use crate::diagnostic::{Diagnostic, group};
use crate::doctor::doctor;
use crate::environment::undeclared;
use crate::error::CliError;
use crate::explain::explain;
use crate::idempotency::{self, Found, Tee};
use crate::init::{init, next_steps};
use crate::mode::{colors, detect};
use crate::ops::Ops;
use crate::output::Output;
use crate::planning::plan;
use crate::scaffold::{add_source, new_model};
use crate::secret::secret_set;
use crate::selection::{listing, select};
use crate::validate::validate;
use crate::{cli_schema, diff, execution, exit, models, promote, rollback, status};

/// What the user types on a terminal, one line at a time.
pub(crate) trait Answers {
    /// The next line typed, without its line ending; `None` at the end of the input or when
    /// it cannot be read.
    fn line(&self) -> Option<String>;
}

impl<R: BufRead> Answers for RefCell<R> {
    fn line(&self) -> Option<String> {
        let mut line = String::new();
        match self.borrow_mut().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        }
    }
}

/// Standard input as `secret set` reads it (MG-REQ-1007).
pub(crate) trait SecretInput {
    /// Whether standard input is a terminal.
    fn is_terminal(&self) -> bool;

    /// The next line typed on the terminal, not echoed, without its line ending; `None` when
    /// it cannot be read.
    fn hidden_line(&self) -> Option<String>;

    /// All of standard input; `None` when it cannot be read or is not UTF-8.
    fn all(&self) -> Option<String>;
}

/// Finds the Python interpreter of a project (MG-REQ-0617.1).
pub(crate) trait Interpreters {
    /// The interpreter of the project at `root`, whose children get exactly `env`.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::PythonNotFound`] when there is none.
    fn locate(&self, root: &Path, env: Vec<(String, String)>)
    -> Result<Box<dyn Python>, PortError>;
}

/// The ports a run uses, created by `main` or by a test.
pub(crate) struct Ports<'a> {
    pub(crate) environment: &'a dyn Environment,
    pub(crate) files: &'a dyn FileSystem,
    pub(crate) clock: &'a dyn Clock,
    pub(crate) random: &'a dyn Random,
    /// DuckDB's SQL parser, which `validate` checks `.sql` models with (MG-REQ-0193).
    pub(crate) sql_parser: &'a dyn SqlParser,
    /// Whether standard output is a terminal (MG-REQ-1321).
    pub(crate) terminal: bool,
    /// Standard input when it is a terminal, which `init` asks its questions on
    /// (MG-REQ-1349.1).
    pub(crate) input: Option<&'a dyn Answers>,
    /// Standard input, which `secret set` reads the value from (MG-REQ-1007).
    pub(crate) secret_input: &'a dyn SecretInput,
    /// The keychain `secret set` writes into (MG-REQ-1007) and `doctor` reads (MG-REQ-1004).
    pub(crate) keychain: &'a dyn Keychain,
    /// The DuckDB `doctor --source` and `plan` attach database sources to (MG-REQ-0431,
    /// MG-REQ-0432); `None` when there is no user cache directory for its extensions.
    pub(crate) database: Option<&'a dyn Database>,
    /// The cancel token of `run` and `backfill`, which Ctrl-C sets (MG-REQ-0710.4).
    pub(crate) cancel: CancelToken,
    /// Where `run` and `backfill` find the Python of the Polars steps, once per run.
    pub(crate) python: &'a dyn Interpreters,
    /// The child processes of a run: Menura, which stage 6 runs (MG-REQ-0719.4).
    pub(crate) process: &'a dyn Process,
    /// The witness of the secret values the run read, which checks what the run writes to
    /// ops, the catalog and the manifest (MG-REQ-0145); `None` checks nothing.
    pub(crate) witness: Option<&'a Witness>,
    /// The DuckDB that opens `ops.duckdb` (MG-REQ-0278); `None` keeps every journal and
    /// warns `MG-1101` (MG-REQ-0277.1).
    pub(crate) ops_database: Option<&'a dyn Database>,
    /// The environment the command works on: `prod` until `--env` selects another
    /// (MG-REQ-1206.3).
    pub(crate) env: &'a str,
}

impl<'a> Ports<'a> {
    /// These ports, working on the environment `env`.
    pub(crate) fn on_environment<'b>(&self, env: &'b str) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            environment: self.environment,
            files: self.files,
            clock: self.clock,
            random: self.random,
            sql_parser: self.sql_parser,
            terminal: self.terminal,
            input: self.input,
            secret_input: self.secret_input,
            keychain: self.keychain,
            database: self.database,
            cancel: self.cancel.clone(),
            python: self.python,
            process: self.process,
            witness: self.witness,
            ops_database: self.ops_database,
            env,
        }
    }
}

/// Runs the command of the arguments of `ports.environment` and returns its exit code
/// (MG-REQ-0262). A command given `--idempotency-key` runs at most once per key and
/// arguments (MG-REQ-1313).
pub(crate) fn run(ports: &Ports<'_>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let arguments = ports.environment.args();
    let keyed = args::parse(&arguments)
        .ok()
        .filter(|invocation| invocation.value(IDEMPOTENCY_KEY).is_some());
    let Some(invocation) = keyed else {
        return once(ports, &arguments, None, stdout, stderr);
    };
    let claim = match idempotency::find(ports, &invocation) {
        Ok(Found::Claimed(claim)) => claim,
        Ok(Found::Replay(outcome)) => {
            return match idempotency::replay(&outcome, stdout, stderr) {
                Ok(()) => outcome.exit_code,
                Err(_) => exit::INTERNAL,
            };
        }
        Ok(Found::Refused(error)) | Err(error) => {
            return once(ports, &arguments, Some(error), stdout, stderr);
        }
    };
    // The output streams as the command runs, and the record keeps a copy of it.
    let mut out = Tee::new(stdout);
    let mut err = Tee::new(stderr);
    let exit_code = once(ports, &arguments, None, &mut out, &mut err);
    if !idempotency::is_kept(exit_code) {
        return exit_code;
    }
    let kept = idempotency::Outcome {
        stdout: out.copy,
        stderr: err.copy,
        exit_code,
    };
    if let Err(error) = idempotency::keep(ports, &invocation, &claim.path, &kept) {
        let text = format!("error[{}]: {error}\n", error.code());
        if stderr.write_all(text.as_bytes()).is_err() {
            return exit::INTERNAL;
        }
    }
    exit_code
}

/// Runs the command of `arguments` once, or reports `failure` in its place.
fn once(
    ports: &Ports<'_>,
    arguments: &[String],
    failure: Option<CliError>,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> u8 {
    let mode = detect(
        args::wants_json(arguments),
        ports.terminal,
        ports.environment,
    );
    let color = colors(mode, ports.environment);
    let mut output = Output::new(mode, color, ports.clock, ports.random, stdout, stderr);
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
    match ended {
        Ok(code) => code,
        Err(error) => {
            output.internal(&error);
            exit::INTERNAL
        }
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
                output.attach(Ops::open(ports, output.run_id()), actor(ports)?);
            }
            let ports = &ports.on_environment(env);
            output.set_environment(env);
            if invocation.command == Command::Rollback {
                output.hold_events();
            }
            output.started(invocation.command.name(), arguments)?;
            output.ops_warnings()?;
            match refused(ports, &invocation, failure)? {
                Some(diagnostic) => vec![diagnostic],
                None => match invocation.command {
                    Command::Run | Command::Backfill => execution::run(ports, &invocation, output),
                    Command::Promote => promote::command(ports, &invocation, output),
                    Command::Rollback => rollback::command(ports, &invocation, output),
                    _ => execute(ports, &invocation, output).map(|found| (exit::SUCCESS, found)),
                }
                .map(|(ended, diagnostics)| {
                    code = ended;
                    diagnostics
                })
                .unwrap_or_else(|error| vec![Diagnostic::of_cli(&error)]),
            }
        }
    };
    for diagnostic in &group(diagnostics) {
        code = code.max(output.diagnostic(diagnostic)?);
    }
    output.print_after_diagnostics()?;
    output.finished(code)?;
    output.release(code)?;
    Ok(code)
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
        Command::Validate => return validate_command(ports, output),
        Command::AuditVerify => return audit_verify(ports, output),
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
            return match explain(ports, argument)? {
                Ok(text) => output.report(&text).map(|()| Vec::new()),
                Err(diagnostics) => Ok(diagnostics),
            };
        }
        Command::Init => init(ports, invocation, output)?,
        Command::NewModel => new_model(ports, invocation)?,
        Command::AddSource => add_source(ports, invocation)?,
        Command::Schema
        | Command::Run
        | Command::Backfill
        | Command::Promote
        | Command::Rollback => {
            return Err(CliError::Internal(format!(
                "`{}` is not run here",
                invocation.command.name()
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

/// `mergus validate`: the diagnostics of stage 1, then the guarantee of each gold table, as
/// a line after the diagnostics or, with `--json`, as a warning when it is not Verified
/// (MG-REQ-0522).
fn validate_command(
    ports: &Ports<'_>,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let begin = ports.clock.monotonic().elapsed();
    let (mut diagnostics, guarantees) =
        validate(ports).unwrap_or_else(|error| (vec![Diagnostic::of_cli(&error)], Vec::new()));
    let end = ports.clock.monotonic().elapsed();
    output.stage(1, end.saturating_sub(begin))?;
    for table in &guarantees {
        if output.json() {
            diagnostics.extend(table.warning());
        } else {
            output.after_diagnostics(table.line());
        }
    }
    Ok(diagnostics)
}

/// `mergus ls [<selection>]`: every selected model and why (MG-REQ-1305).
fn ls(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CliError> {
    let project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let selected = select(
        &project,
        &invocation.values(SELECTION),
        invocation.value(EXCLUDE),
    )?;
    output.report(&listing(&selected))?;
    Ok(Vec::new())
}
