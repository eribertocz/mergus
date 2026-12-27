//! What Linux and macOS share: a child of the standard library.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::process::{Child, Command as StdCommand, Stdio};

use crate::child::{ConfinedChild, Pipes, Process};
use crate::{Command, ConfinementError, Reason};

impl Process for Child {
    fn try_wait(&mut self) -> io::Result<Option<Option<i32>>> {
        Ok(Child::try_wait(self)?.map(|status| status.code()))
    }

    fn kill(&mut self) -> io::Result<()> {
        Child::kill(self)
    }

    fn wait(&mut self) -> io::Result<()> {
        Child::wait(self).map(drop)
    }
}

/// Starts `prepared`, which runs `command`, with the environment, the working directory and the
/// pipes of `command`.
pub(crate) fn start(
    command: &Command,
    prepared: &mut StdCommand,
) -> Result<ConfinedChild, ConfinementError> {
    let failed = |error| ConfinementError::Start {
        program: command.program.clone(),
        error,
    };
    let mut child = prepared
        .env_clear()
        .envs(command.env.iter().map(|(name, value)| (name, value)))
        .current_dir(&command.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return Err(failed(
            Reason::new("confinement-no-streams", command.program.display()).into(),
        ));
    };
    let pipes = Pipes {
        stdin: File::from(OwnedFd::from(stdin)),
        stdout: File::from(OwnedFd::from(stdout)),
        stderr: File::from(OwnedFd::from(stderr)),
    };
    Ok(ConfinedChild::new(Box::new(child), pipes))
}
