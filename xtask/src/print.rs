//! What `xtask` says. It is a developer tool, not a crate that logs, so it prints.

/// Prints one line of what a command found on standard output (MG-REQ-0165, MG-REQ-1713,
/// MG-REQ-1730).
#[expect(
    clippy::print_stdout,
    reason = "MG-REQ-1730: a guard prints its findings, one per line"
)]
pub(crate) fn line(line: &str) {
    println!("{line}");
}

/// Prints one line that is no finding on standard error: the step that starts (MG-REQ-0166) or
/// a warning, which fails nothing (MG-REQ-0177, MG-REQ-1738).
#[expect(
    clippy::print_stderr,
    reason = "MG-REQ-0177: a check that warns without failing prints its warnings itself"
)]
pub(crate) fn note(line: &str) {
    eprintln!("{line}");
}
