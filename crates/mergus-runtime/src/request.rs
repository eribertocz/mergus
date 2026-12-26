//! The request of a command.

use crate::{Argument, Command, CommandError};

/// The arguments of one command, checked against the table of commands: a request that exists
/// names only options of its command, with valid values that do not exclude each other.
///
/// # Examples
///
/// ```
/// use mergus_runtime::{Argument, Command, Request, RollbackRequest};
///
/// let arguments = [Argument::Positional("prod"), Argument::Flag("--yes")];
/// let request = RollbackRequest::new(arguments).unwrap();
/// assert_eq!(request.words(), ["rollback", "prod", "--yes"]);
/// assert_eq!(RollbackRequest::COMMAND, Command::Rollback);
///
/// let error = RollbackRequest::new([Argument::Flag("--force")]).unwrap_err();
/// assert_eq!(error.code(), "MG-1301");
/// ```
pub trait Request: Sized {
    /// The command it is of.
    const COMMAND: Command;

    /// The request of the command with `arguments`, its positional ones in their order.
    ///
    /// # Errors
    ///
    /// Fails with [`CommandError`] code `MG-1301` for an option, a value or a combination the
    /// command does not take, and for a positional value that starts with `-`, which no command
    /// line can write.
    fn new<'a>(arguments: impl IntoIterator<Item = Argument<'a>>) -> Result<Self, CommandError>;

    /// The command line of the request, without the name of the binary: what `run_started`
    /// carries, and what a person can run in a terminal for the same result (MG-REQ-1405).
    fn words(&self) -> &[String];
}
