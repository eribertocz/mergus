//! One run of the binary: arguments in, output and exit code out.

use std::io::Write;

use mergus_runtime::{Call, Ports, Stopped, perform};

use crate::terminal::{Style, Terminal};

/// Runs the command of the arguments of `ports.environment`, called by `call`, and returns its
/// exit code (MG-REQ-0262). It writes to `stdout`, a `terminal` or not, and to `stderr`.
pub(crate) fn run(
    ports: &Ports<'_>,
    call: &Call<'_>,
    terminal: bool,
    (stdout, stderr): (&mut dyn Write, &mut dyn Write),
) -> u8 {
    let words = ports.environment.args();
    let style = Style::of(&words, terminal, ports.environment);
    match perform(
        ports,
        call,
        &words,
        &mut Terminal::new(style, stdout, stderr),
    ) {
        Ok(done) => done.exit_code,
        Err(Stopped(done)) => done.exit_code,
    }
}
