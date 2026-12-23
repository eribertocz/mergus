//! One run of the binary: arguments in, output and exit code out.

use std::io::Write;

use mergus_runtime::commands::cycle::perform;

use crate::args::{self};
use crate::commands::IDEMPOTENCY_KEY;
use crate::exit;
use crate::mode::{colors, detect};
use crate::terminal::{Style, Terminal};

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
    perform(ports, &arguments, &mut terminal).exit_code
}
