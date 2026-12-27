//! macOS: the child runs under `sandbox-exec`, with a profile that denies what it does not
//! allow (MG-REQ-0688).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;

use crate::child::ConfinedChild;
use crate::{Command, ConfinementError, Reason, unix};

/// The program of the system that applies a profile, then becomes the child.
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// The start of the profile. `system.sb` is Apple's own list of what every program needs to
/// start; the rules after it win over it. The paths are parameters, so that no path is read as
/// a part of the profile. Under it a child cannot change the priority of any process, its own
/// included.
const PROFILE: &str = include_str!("macos.sb");

/// Checks that `sandbox-exec` is there.
pub(crate) fn check() -> Result<(), ConfinementError> {
    if Path::new(SANDBOX_EXEC).is_file() {
        Ok(())
    } else {
        Err(ConfinementError::Missing {
            mechanism: "sandbox-exec",
            detail: Reason::new("confinement-program-missing", SANDBOX_EXEC),
        })
    }
}

/// Starts `command` under the profile.
pub(crate) fn spawn(command: &Command) -> Result<ConfinedChild, ConfinementError> {
    check()?;
    let failed = |error| ConfinementError::Start {
        program: command.program.clone(),
        error,
    };
    // The sandbox compares real paths: `/tmp` and `/var` are links on macOS.
    let program = command.program.canonicalize().map_err(failed)?;
    let dir = command.dir.canonicalize().map_err(failed)?;
    let mut profile = PROFILE.to_owned();
    let mut parameters = vec![parameter("DIR", &dir), parameter("PROGRAM", &program)];
    for (index, read) in command.read.iter().enumerate() {
        let Ok(path) = read.path.canonicalize() else {
            // What does not exist cannot be read.
            continue;
        };
        let name = format!("READ{index}");
        profile.push_str(&format!(
            "(allow file-read* process-exec (subpath (param \"{name}\")))\n"
        ));
        parameters.push(parameter(&name, &path));
    }
    let mut child = StdCommand::new(SANDBOX_EXEC);
    child.arg("-p").arg(profile);
    for parameter in parameters {
        child.arg("-D").arg(parameter);
    }
    child.arg(&command.program).args(&command.args);
    unix::start(command, &mut child)
}

/// `name=path`, as `sandbox-exec -D` takes it.
fn parameter(name: &str, path: &PathBuf) -> OsString {
    let mut text = OsString::from(format!("{name}="));
    text.push(path);
    text
}
