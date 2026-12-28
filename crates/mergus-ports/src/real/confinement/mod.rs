//! The confined Python child of a Polars model (MG-REQ-0679, MG-REQ-0688): `mergus-confinement`
//! starts it, and this module speaks with it and stops it.

use std::io::{self, BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use mergus_confinement::{Command, ConfinedChild, ConfinementError, Pipes, ReadPath, Reason};
use serde::Deserialize;

use super::RealPython;
use super::python::{POLL, running};
use crate::{
    CancelToken, Conversation, Message, Operation, Place, PortError, PortName, ProcessOutput,
    Python, Talk, message,
};

/// The program that prints [`Paths`].
const PATHS: &str = include_str!("python_paths.py");

/// The options of the interpreter, those of every other child: `-S` too, since the program adds
/// the packages itself.
const OPTIONS: [&str; 4] = ["-B", "-I", "-S", "-c"];

/// The variables that name the directory for temporary files.
const TEMPORARY: [&str; 3] = ["TMP", "TEMP", "TMPDIR"];

/// The directory of an environment that holds the Python it is made from.
pub(super) const BASE: &str = "base";

/// How much of the end of the child's standard error is kept.
const KEPT: usize = 64 * 1024;

/// How much of what the child says is read at once.
const BUFFER: usize = 1024 * 1024;

/// Checks that this machine can confine a child.
pub(super) fn check() -> Result<(), PortError> {
    mergus_confinement::check().map_err(|error| refused(&error, Path::new("")))
}

/// What a confined child needs to know of an interpreter.
#[derive(Deserialize)]
struct Paths {
    /// The program that runs Python without starting another one.
    program: PathBuf,
    /// The directories of its packages.
    packages: Vec<String>,
    /// What it reads to run.
    read: Vec<PathBuf>,
}

/// [`Python::converse`] of `python`.
pub(super) fn converse(
    python: &RealPython,
    conversation: &Conversation<'_>,
    talk: &mut Talk<'_>,
) -> Result<ProcessOutput, PortError> {
    if !conversation.current_dir.is_dir() {
        let missing = conversation.current_dir.display().to_string();
        return Err(PortError::NotFound(Place::new(
            PortName::Python,
            Operation::Enter,
            missing,
        )));
    }
    if conversation.cancel.is_cancelled() {
        return Err(PortError::Cancelled);
    }
    let command = command(python, conversation)?;
    let mut child = mergus_confinement::spawn(&command)
        .map_err(|error| refused(&error, &python.interpreter))?;
    let shown = python.interpreter.display().to_string();
    let Some(pipes) = child.take_pipes() else {
        return Err(running(&shown).failed(message!("ports-why-no-pipes")));
    };
    speak(child, pipes, conversation, talk, &shown)
}

/// The command of the child: the program of `conversation`, run by `python`.
fn command(python: &RealPython, conversation: &Conversation<'_>) -> Result<Command, PortError> {
    let paths = paths(python)?;
    let mut args: Vec<String> = OPTIONS.map(str::to_owned).to_vec();
    args.push(conversation.script.to_owned());
    args.extend(paths.packages);
    let dir = conversation.current_dir.display().to_string();
    let mut env: Vec<(String, String)> = python
        .env
        .iter()
        .filter(|(name, _)| !TEMPORARY.contains(&name.as_str()))
        .cloned()
        .collect();
    env.extend(TEMPORARY.map(|name| (name.to_owned(), dir.clone())));
    // The environment Mergus created holds its own Python: one directory to read.
    let read = match &python.managed {
        Some(directory) => vec![ReadPath {
            path: directory.clone(),
            owned: true,
        }],
        None => paths
            .read
            .into_iter()
            .map(|path| ReadPath { path, owned: false })
            .collect(),
    };
    Ok(Command {
        program: paths.program,
        args,
        env,
        dir: conversation.current_dir.to_path_buf(),
        read,
    })
}

/// The environment of `interpreter`, `bin/python` or `Scripts/python.exe`, when
/// `RealPythonInstaller` created it: the Python it was made from, which `pyvenv.cfg` names, is
/// inside it, in [`BASE`].
pub(super) fn managed(interpreter: &Path) -> Option<PathBuf> {
    let directory = interpreter.parent()?.parent()?;
    let base = directory.join(BASE);
    let text = std::fs::read_to_string(directory.join("pyvenv.cfg")).ok()?;
    text.lines()
        .filter_map(|line| line.split_once('='))
        .any(|(key, value)| key.trim() == "home" && Path::new(value.trim()).starts_with(&base))
        .then(|| directory.to_path_buf())
}

/// Asks `python` for its [`Paths`]. No code of the user runs, so the child is not confined.
fn paths(python: &RealPython) -> Result<Paths, PortError> {
    let place = running(&python.interpreter.display().to_string());
    let current = python.interpreter.parent().unwrap_or(Path::new("."));
    let output = python.run(PATHS, &[], current)?;
    if output.code != Some(0) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(place.failed(message!("ports-why-it-failed", error = stderr.trim())));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| place.failed(message!("ports-why-no-paths", error)))
}

/// Lets `talk` speak with `child`, stops the child when the token of `conversation` is set or
/// `talk` fails, and waits for its end.
fn speak(
    child: ConfinedChild,
    pipes: Pipes,
    conversation: &Conversation<'_>,
    talk: &mut Talk<'_>,
    shown: &str,
) -> Result<ProcessOutput, PortError> {
    let cancel = conversation.cancel;
    let child = Mutex::new(child);
    let over = AtomicBool::new(false);
    let Pipes {
        stdin,
        stdout,
        stderr,
    } = pipes;
    thread::scope(|scope| {
        let errors = scope.spawn(move || end_of(stderr));
        // `talk` blocks while the child computes; killing the child ends its pipes, so `talk`
        // returns.
        scope.spawn(|| kill_on_cancel(&child, cancel, &over));
        let said = {
            let mut input = BufWriter::with_capacity(BUFFER, stdin);
            let mut output = BufReader::with_capacity(BUFFER, stdout);
            talk(&mut output, &mut input)
            // Both pipes close here: a child that still speaks or listens ends.
        };
        if said.is_err() {
            let _ignored = lock(&child).kill();
        }
        let code = wait(&child);
        over.store(true, Ordering::Release);
        let stderr = errors.join().unwrap_or_default();
        if cancel.is_cancelled() {
            return Err(PortError::Cancelled);
        }
        said?;
        Ok(ProcessOutput {
            code: code.map_err(|error| running(shown).io(&error))?,
            stdout: Vec::new(),
            stderr,
        })
    })
}

/// The child, for one thread at a time.
fn lock(child: &Mutex<ConfinedChild>) -> MutexGuard<'_, ConfinedChild> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Kills `child` when `cancel` is set, until `over`.
fn kill_on_cancel(child: &Mutex<ConfinedChild>, cancel: &CancelToken, over: &AtomicBool) {
    while !over.load(Ordering::Acquire) {
        if cancel.is_cancelled() {
            let _ignored = lock(child).kill();
            return;
        }
        thread::sleep(POLL);
    }
}

/// Waits for the end of `child` and returns its exit code, `None` when a signal ended it.
fn wait(child: &Mutex<ConfinedChild>) -> io::Result<Option<i32>> {
    loop {
        if let Some(code) = lock(child).try_wait()? {
            return Ok(code);
        }
        thread::sleep(POLL);
    }
}

/// Reads `pipe` to its end and returns the last [`KEPT`] bytes: a model may print without end.
fn end_of(mut pipe: impl Read) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut buffer = [0; 8192];
    while let Ok(count) = pipe.read(&mut buffer) {
        if count == 0 {
            break;
        }
        kept.extend_from_slice(buffer.get(..count).unwrap_or_default());
        if kept.len() > 2 * KEPT {
            kept.drain(..kept.len() - KEPT);
        }
    }
    kept.drain(..kept.len().saturating_sub(KEPT));
    kept
}

/// The port error of `error`, for the interpreter `interpreter`.
fn refused(error: &ConfinementError, interpreter: &Path) -> PortError {
    match error {
        ConfinementError::Missing { mechanism, detail } => PortError::Unconfined(message!(
            "ports-unconfined-missing",
            mechanism = *mechanism,
            detail = said(detail)
        )),
        ConfinementError::Unreadable { path, command } => PortError::Unconfined(message!(
            "ports-unconfined-unreadable",
            path = path.display(),
            command
        )),
        ConfinementError::Start { error, .. } => {
            let place = running(&interpreter.display().to_string());
            let reason = Reason::of(error);
            match reason.key {
                "confinement-said" => place.io(error),
                _ => place.failed(said(&reason)),
            }
        }
    }
}

/// The message of `reason`.
fn said(reason: &Reason) -> Message {
    let variables = reason.variables.iter();
    variables.fold(Message::new(reason.key), |message, (name, value)| {
        message.with(name, value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mg_req_0153_an_interpreter_that_does_not_start_has_the_kind_of_its_error() {
        let error_of = |error: std::io::Error| {
            let program = PathBuf::from("python3");
            refused(
                &ConfinementError::Start { program, error },
                Path::new("python3"),
            )
        };
        let missing = error_of(std::io::ErrorKind::NotFound.into());
        assert!(matches!(missing, PortError::NotFound(_)), "{missing}");
        let own = Reason {
            key: "confinement-no-rules",
            variables: vec![("subject", "Landlock".to_owned())],
        };
        let own = error_of(own.into());
        assert!(matches!(own, PortError::Failed(_)), "{own}");
    }
}
