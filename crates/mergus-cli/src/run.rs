//! One run of the binary: arguments in, output and exit code out.

use std::io::Write;

use mergus_runtime::commands::cycle::{Ending, perform};

use crate::args::{self, Invocation};
use crate::commands::{Command, IDEMPOTENCY_KEY};
use crate::error::CliError;
use crate::explain::explain;
use crate::halt::Halt;
use crate::mode::{colors, detect};
use crate::output::Output;
use crate::planning::plan;
use crate::terminal::{Style, Terminal};
use crate::{execution, exit, promote};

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
        Command::Promote => return Some(promote::command(ports, invocation, output)),
        Command::Preview => crate::preview::command(ports, invocation, output),
        Command::Dev => crate::dev::command(ports, invocation, output),
        Command::Why => crate::why::command(ports, invocation, output),
        Command::Ls => crate::ls::command(ports, invocation, output),
        Command::Plan => plan(ports, invocation, output),
        Command::Explain => {
            let argument = invocation.value("argument").unwrap_or_default();
            explain(ports, argument, output)
        }
        _ => return None,
    };
    Some(found.map_or_else(Halt::ending, |found| Ok((exit::SUCCESS, found))))
}
