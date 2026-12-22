//! The running child, the same on every system.

use std::fs::File;
use std::io;

/// This process's ends of the child's standard streams.
#[derive(Debug)]
pub struct Pipes {
    /// Writes to the child's standard input; dropping it closes that input.
    pub stdin: File,
    /// Reads the child's standard output.
    pub stdout: File,
    /// Reads the child's standard error.
    pub stderr: File,
}

/// What each system does with a started process.
pub(crate) trait Process: Send + std::fmt::Debug {
    /// The exit code once it ended, `None` inside when a signal ended it.
    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>>;
    /// Stops it.
    fn kill(&mut self) -> io::Result<()>;
    /// Waits until it ends.
    fn wait(&mut self) -> io::Result<()>;
}

/// A confined child. Dropping it kills the process if it still runs, and removes what
/// confining it left in the system (MG-REQ-0688.8).
#[derive(Debug)]
pub struct ConfinedChild {
    process: Box<dyn Process>,
    pipes: Option<Pipes>,
}

impl ConfinedChild {
    /// The child `process`, spoken to through `pipes`.
    pub(crate) fn new(process: Box<dyn Process>, pipes: Pipes) -> Self {
        Self {
            process,
            pipes: Some(pipes),
        }
    }

    /// Takes the pipes, once; `None` afterwards.
    pub fn take_pipes(&mut self) -> Option<Pipes> {
        self.pipes.take()
    }

    /// Returns `None` while the child runs, then its exit code, which is `None` when a signal
    /// ended it.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot say.
    pub fn try_wait(&mut self) -> io::Result<Option<Option<i32>>> {
        self.process.try_wait()
    }

    /// Stops the child and waits for its end. A child that already ended is not an error.
    ///
    /// # Errors
    ///
    /// Fails when the system cannot wait for it.
    pub fn kill(&mut self) -> io::Result<()> {
        if self.process.try_wait()?.is_none() {
            // It may end between the two calls; the wait below then returns at once.
            let _ignored = self.process.kill();
        }
        self.process.wait()
    }
}

impl Drop for ConfinedChild {
    fn drop(&mut self) {
        let _ignored = self.kill();
    }
}
