//! The function and the request of each command.

mod authoring;
mod inspection;
mod reading;
mod running;

use super::{Call, Done, Listener, Ports, Stopped};
use crate::commands::{cycle, ports as commands_ports};

/// Performs the command that `words` name, as a person writes them in a terminal without the
/// name of the binary: for an edge whose caller names the command. Words that are no command
/// stop it with `MG-1301` before any event but that of the error (MG-REQ-0297).
///
/// # Errors
///
/// Fails with [`Stopped`] when its exit code is not 0.
///
/// # Examples
///
/// ```
/// # include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/runtime/command/example.rs"));
/// # fn main() { on_a_project(|ports, call, listener| {
/// let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<String>>();
/// let done = perform(ports, call, &words("audit verify"), listener).unwrap();
/// assert_eq!(done.exit_code, 0);
///
/// let stopped = perform(ports, call, &words("runn"), listener).unwrap_err();
/// assert_eq!(stopped.error().unwrap().code, "MG-1301");
/// # }) }
/// ```
pub fn perform(
    ports: &Ports<'_>,
    call: &Call<'_>,
    words: &[String],
    listener: &mut dyn Listener,
) -> Result<Done, Stopped> {
    cycle::perform(&commands_ports::Ports::new(ports, call), words, listener).or_stopped()
}

/// Declares, for each command, its request and its function, whose documentation is given.
macro_rules! commands {
    ($($(#[$documentation:meta])* pub fn $function:ident($request:ident) is $command:ident;)*) => {
        use $crate::{
            Argument, Call, Command, CommandError, Done, Listener, Ports, Request, Stopped, perform,
        };

        $(
            #[doc = concat!("The [`Request`] of [`", stringify!($function), "()`].")]
            #[derive(Clone, Debug, PartialEq, Eq)]
            pub struct $request(Vec<String>);

            impl Request for $request {
                const COMMAND: Command = Command::$command;

                fn new<'a>(
                    arguments: impl IntoIterator<Item = Argument<'a>>,
                ) -> Result<Self, CommandError> {
                    Ok(Self(mergus_command::request::checked(
                        Self::COMMAND,
                        arguments,
                    )?))
                }

                fn words(&self) -> &[String] {
                    &self.0
                }
            }

            $(#[$documentation])*
            pub fn $function(
                ports: &Ports<'_>,
                call: &Call<'_>,
                request: &$request,
                listener: &mut dyn Listener,
            ) -> Result<Done, Stopped> {
                perform(ports, call, request.words(), listener)
            }
        )*
    };
}

use commands;

pub use authoring::*;
pub use inspection::*;
pub use reading::*;
pub use running::*;
