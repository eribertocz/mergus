//! The request of a command.

use super::{Command, CommandError};
use crate::commands::args;

/// The options of one command, checked against the table of commands: a request that exists
/// names only options of its command, with valid values that do not exclude each other.
///
/// # Examples
///
/// ```
/// use mergus_runtime::command::{Command, Request, RollbackRequest};
///
/// let request = RollbackRequest::new(["prod", "--yes"]).unwrap();
/// assert_eq!(request.words(), ["rollback", "prod", "--yes"]);
/// assert_eq!(RollbackRequest::COMMAND, Command::Rollback);
///
/// let error = RollbackRequest::new(["prod", "--force"]).unwrap_err();
/// assert_eq!(error.code(), "MG-1301");
/// ```
pub trait Request: Sized {
    /// The command it is of.
    const COMMAND: Command;

    /// The request of the command with `options`, written as on the command line, without the
    /// name of the command.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError`] code `MG-1301` for an option, a value or a combination the
    /// command does not take.
    fn new<W: Into<String>>(options: impl IntoIterator<Item = W>) -> Result<Self, CommandError>;

    /// The command line of the request, without the name of the binary: what `run_started`
    /// carries, and what a person can run in a terminal for the same result (MG-REQ-1405).
    fn words(&self) -> &[String];
}

/// The command line of `command` with `options`, once it is checked.
pub(super) fn checked<W: Into<String>>(
    command: Command,
    options: impl IntoIterator<Item = W>,
) -> Result<Vec<String>, CommandError> {
    let name = command.name();
    let mut words: Vec<String> = name.split(' ').map(str::to_owned).collect();
    words.extend(options.into_iter().map(Into::into));
    let found = args::parse(&words)?.command;
    if found == command {
        return Ok(words);
    }
    // Such as `schedule` with `pause`, which is the command `schedule pause`.
    Err(CommandError::UnexpectedArgument {
        given: found.name().to_owned(),
        command: name,
    })
}
