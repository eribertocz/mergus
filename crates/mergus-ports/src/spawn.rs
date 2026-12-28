//! The `Spawner` port: child processes that run beside the caller, which reads their output
//! as they write it and can interrupt them (MG-REQ-0748.4, MG-REQ-0748.6), and what a process
//! knows about itself (MG-REQ-0748.2, MG-REQ-0734.1).

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::{CancelToken, Operation, Place, PortError, PortName, ProcessCommand, message};

/// A child process started by [`Spawner::spawn`].
pub trait Child: Send {
    /// Returns its process id.
    fn id(&self) -> u32;

    /// Returns its standard output, once; `None` after the first call.
    fn take_stdout(&mut self) -> Option<Box<dyn Read + Send>>;

    /// Returns its exit code once it has ended (`Some(None)` when a signal ended it), or
    /// `None` while it runs. It never blocks.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the system cannot say.
    fn try_wait(&mut self) -> Result<Option<Option<i32>>, PortError>;

    /// Asks it to stop as Ctrl-C would: SIGINT to its process group, or the Ctrl-Break event
    /// of its console process group on Windows.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the request cannot be sent.
    fn interrupt(&mut self) -> Result<(), PortError>;

    /// Ends it at once.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when it cannot be ended.
    fn kill(&mut self) -> Result<(), PortError>;
}

/// Starts child processes that run beside this one, and tells about this process.
pub trait Spawner: Send + Sync {
    /// Starts `command` in a process group of its own (on Windows, a new console process
    /// group), its standard output piped to the caller and its standard error inherited.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the program does not exist, and with
    /// a [`PortError`] of its kind when it cannot be started.
    fn spawn(&self, command: &ProcessCommand) -> Result<Box<dyn Child>, PortError>;

    /// Starts `command` in a process group of its own, to go on after this process ends
    /// (MG-REQ-1430.4): its standard output and its standard error go to the new file `output`,
    /// or nowhere, and never to this process. The default starts nothing and fails.
    ///
    /// # Errors
    ///
    /// Fails with [`PortError::NotFound`] when the program does not exist, and with
    /// a [`PortError`] of its kind when `output` exists or the program cannot be started.
    fn detach(
        &self,
        command: &ProcessCommand,
        output: Option<&Path>,
    ) -> Result<Box<dyn Child>, PortError> {
        let _ = output;
        let place = Place::new(PortName::Process, Operation::Start, command.program.clone());
        Err(place.failed(message!("ports-why-not-detached")))
    }

    /// Returns the process id of this process.
    fn own_id(&self) -> u32;

    /// Returns the path of the executable of this process.
    ///
    /// # Errors
    ///
    /// Fails with a [`PortError`] of its kind when the system cannot say.
    fn current_exe(&self) -> Result<PathBuf, PortError>;

    /// Cancels `token` when this process is asked to terminate: SIGTERM, or the console's
    /// close event on Windows. Ctrl-C is not a termination request.
    fn on_termination(&self, token: CancelToken);
}
