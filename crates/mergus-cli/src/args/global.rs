//! What the arguments ask for before a command is found among them.

use super::GLOBAL;
use crate::commands::JSON;

/// The flag that prints the version (MG-REQ-1354.1).
pub(super) const VERSION: &str = "--version";

/// Returns whether `args` ask for the version: `--version` without a command
/// (MG-REQ-1354.1).
pub(crate) fn wants_version(args: &[String]) -> bool {
    args.iter().any(|argument| argument == VERSION)
        && args
            .iter()
            .all(|argument| argument == VERSION || GLOBAL.contains(&argument.as_str()))
}

/// Returns whether `--json` is among `args`.
pub(crate) fn wants_json(args: &[String]) -> bool {
    args.iter().any(|argument| argument == JSON)
}
