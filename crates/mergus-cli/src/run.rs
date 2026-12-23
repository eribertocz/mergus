//! One run of the binary: arguments in, output and exit code out.

use std::io::Write;

use mergus_project::read_configuration;
use mergus_runtime::commands::cycle::{Ending, perform};

use crate::args::{self, Invocation};
use crate::commands::{Command, EXCLUDE, IDEMPOTENCY_KEY, PARAMETERS, SELECTION};
use crate::diagnostic::Diagnostic;
use crate::environment::of_environment;
use crate::error::CliError;
use crate::explain::explain;
use crate::mode::{colors, detect};
use crate::output::Output;
use crate::planning::plan;
use crate::selection::{listed, listing, select};
use crate::terminal::{Style, Terminal};
use crate::validate::collect;
use crate::{execution, exit, models, parameters, promote};

pub(crate) use crate::ports::{Answers, Ports, SecretInput};

/// Runs the command of the arguments of `ports.environment` and returns its exit code
/// (MG-REQ-0262). `--version` alone prints the version and reads nothing (MG-REQ-1354.1).
pub(crate) fn run(ports: &Ports<'_>, stdout: &mut dyn Write, stderr: &mut dyn Write) -> u8 {
    let arguments = ports.environment.args();
    if args::wants_version(&arguments) {
        let line = format!("{} {}\n", crate::name::PRODUCT, env!("CARGO_PKG_VERSION"));
        return match stdout.write_all(line.as_bytes()) {
            Ok(()) => exit::SUCCESS,
            Err(_) => exit::INTERNAL,
        };
    }
    let mode = detect(
        args::wants_json(&arguments),
        ports.terminal,
        ports.environment,
    );
    let parsed = args::parse(&arguments).ok();
    let style = Style {
        mode,
        color: colors(mode, ports.environment),
        verbosity: parsed.as_ref().map(|it| it.verbosity).unwrap_or_default(),
        recorded: parsed.is_some_and(|it| it.flag(IDEMPOTENCY_KEY)),
    };
    let mut terminal = Terminal::new(style, stdout, stderr);
    perform(ports, &arguments, &mut terminal, &rest).exit_code
}

/// Runs the command of `invocation` when it is one the runtime does not hold yet.
fn rest(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Option<Result<Ending, CliError>> {
    let found = match invocation.command {
        Command::Run | Command::Backfill => return Some(execution::run(ports, invocation, output)),
        Command::Preview => return Some(crate::preview::command(ports, invocation, output)),
        Command::Dev => return Some(crate::dev::command(ports, invocation, output)),
        Command::Promote => return Some(promote::command(ports, invocation, output)),
        Command::Why => return Some(crate::why::command(ports, invocation, output)),
        Command::Ls => ls(ports, invocation, output),
        Command::Plan => plan(ports, invocation, output),
        Command::Explain => {
            let argument = invocation.value("argument").unwrap_or_default();
            explain(ports, argument, output)
        }
        _ => return None,
    };
    Some(found.map(|found| (exit::SUCCESS, found)))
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
    let project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let selected = select(
        &project,
        &invocation.values(SELECTION),
        invocation.value(EXCLUDE),
    )?;
    output.set_result(listed(&selected));
    output.report(&listing(&selected)).map(|()| Vec::new())
}

/// `mergus ls --parameters`: every parameter a step may use, with its value for the selected
/// environment and the models that read it (MG-REQ-0698). Without the project's Python, the
/// `.py` models that read one are not known, which `MG-0719` says.
fn ls_parameters(ports: &Ports<'_>, output: &mut Output<'_>) -> Result<Vec<Diagnostic>, CliError> {
    let mut project = match models::read(ports)? {
        Ok(project) => project,
        Err(diagnostics) => return Ok(diagnostics),
    };
    let mut diagnostics = Vec::new();
    let read = read_configuration(ports.files, &project.root);
    let Some(configuration) = collect(read, &mut diagnostics)? else {
        return Ok(diagnostics);
    };
    let run_id = output.run_id().to_owned();
    project.read_whole(ports, &run_id, &mut diagnostics);
    if diagnostics.iter().any(|found| !found.warning) {
        return Ok(diagnostics);
    }
    let selected = of_environment(ports, &configuration)?;
    let listed = parameters::declared_parameters(&project, &selected.parameters);
    output.report(&parameters::text(&listed))?;
    output.set_result(parameters::result(listed));
    Ok(diagnostics)
}
