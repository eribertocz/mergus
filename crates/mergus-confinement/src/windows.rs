//! Windows: the child runs in an AppContainer with no capability, so with no network, under
//! the policy that forbids child processes (MG-REQ-0688). A user may create both.

mod container;
mod permissions;
mod process;

use crate::child::ConfinedChild;
use crate::{Command, ConfinementError, Reason};

/// The name errors give the mechanism.
const MECHANISM: &str = "AppContainer";

/// The variable Windows points at the folder of the AppContainer when it starts the process. It
/// replaces a value, and starts nothing when there is none.
const LOCAL: &str = "LOCALAPPDATA";

/// Checks that Windows creates AppContainers for this user.
pub(crate) fn check() -> Result<(), ConfinementError> {
    local()?;
    container::Container::create().map(drop)
}

/// Starts `command` in an AppContainer of its own.
pub(crate) fn spawn(command: &Command) -> Result<ConfinedChild, ConfinementError> {
    container::remove_abandoned();
    let container = container::Container::create()?;
    for read in &command.read {
        permissions::let_read(read)?;
    }
    permissions::let_write(&command.dir, container.sid())?;
    process::start(command, &local()?, container).map_err(|error| ConfinementError::Start {
        program: command.program.clone(),
        error,
    })
}

/// The value of [`LOCAL`] in this process.
fn local() -> Result<String, ConfinementError> {
    std::env::var(LOCAL).map_err(|error| missing(Reason::new("confinement-variable", error)))
}

/// `text` as Windows takes it: UTF-16 that ends with a zero.
fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}

/// The error of a mechanism that is not there because of `detail`.
fn missing(detail: Reason) -> ConfinementError {
    ConfinementError::Missing {
        mechanism: MECHANISM,
        detail,
    }
}
