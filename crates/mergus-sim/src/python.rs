//! A simulated Python interpreter: trees recorded from the real one (MG-REQ-0611), and the
//! recorded replies of the programs it runs and of the children it speaks with (MG-REQ-0679),
//! cancelled ones included (MG-REQ-0708.1).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mergus_ports::{
    CancelToken, Conversation, Operation, Place, PortError, PortName, ProcessOutput, Python,
    PythonTree, Talk,
};

use crate::rng::lock;

/// Returns the tree recorded for each source text, and fails with [`PortError::NotFound`] for
/// a text that has none. Returns the output recorded for each program, arguments and working
/// directory, and fails the same way for a run that has none. Nothing is ever run.
#[derive(Debug, Default)]
pub struct SimPython {
    trees: Mutex<BTreeMap<String, String>>,
    runs: Mutex<BTreeMap<Run, ProcessOutput>>,
    conversations: Mutex<BTreeMap<PathBuf, Result<ProcessOutput, PortError>>>,
    calls: Mutex<Vec<Run>>,
}

/// A program, its arguments and its working directory.
type Run = (String, Vec<String>, PathBuf);

impl SimPython {
    /// Returns an interpreter with no recorded tree.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `tree`, the JSON document the real interpreter printed for `source`. It is read
    /// with [`PythonTree::from_json`] on each [`Python::parse`], as the real port reads it.
    pub fn record(&self, source: impl Into<String>, tree: impl Into<String>) {
        lock(&self.trees).insert(source.into(), tree.into());
    }

    /// Records `output`, what the real interpreter returned when it ran `script` with `args`
    /// in `current_dir`. Each [`Python::run`] of the same three replays it.
    pub fn record_run(
        &self,
        script: impl Into<String>,
        args: &[String],
        current_dir: impl Into<PathBuf>,
        output: ProcessOutput,
    ) {
        let run = (script.into(), args.to_vec(), current_dir.into());
        lock(&self.runs).insert(run, output);
    }

    /// Records what the child of every conversation in `current_dir` says, whatever it is
    /// answered, and how it then exits. The `stdout` of `output` is what it says.
    pub fn record_conversation(&self, current_dir: impl Into<PathBuf>, output: ProcessOutput) {
        lock(&self.conversations).insert(current_dir.into(), Ok(output));
    }

    /// Records that every conversation in `current_dir` is cancelled while its child runs, as
    /// when Ctrl-C arrives then: it sets its token and fails with [`PortError::Cancelled`], as
    /// the real port does once it has killed the child.
    pub fn record_cancelled_conversation(&self, current_dir: impl Into<PathBuf>) {
        lock(&self.conversations).insert(current_dir.into(), Err(PortError::Cancelled));
    }

    /// Returns every [`Python::run`] and [`Python::converse`] that started a child so far, in
    /// order, recorded or not: each program, its arguments and its working directory. A
    /// conversation whose token was already set starts none.
    #[must_use]
    pub fn runs(&self) -> Vec<(String, Vec<String>, PathBuf)> {
        lock(&self.calls).clone()
    }
}

impl Python for SimPython {
    fn parse(&self, source: &str) -> Result<PythonTree, PortError> {
        let tree = lock(&self.trees)
            .get(source)
            .cloned()
            .ok_or_else(|| unrecorded(missing(source)))?;
        PythonTree::from_json(&tree)
    }

    fn run(
        &self,
        script: &str,
        args: &[String],
        current_dir: &Path,
    ) -> Result<ProcessOutput, PortError> {
        let run = (script.to_owned(), args.to_vec(), current_dir.to_path_buf());
        lock(&self.calls).push(run.clone());
        let reply = lock(&self.runs).get(&run).cloned();
        reply.ok_or_else(|| {
            let first = script.lines().next().unwrap_or_default();
            unrecorded(format!(
                "a recorded Python run of the program whose first line is `{first}`, with {} \
                 arguments, in `{}`",
                args.len(),
                current_dir.display()
            ))
        })
    }

    fn converse(
        &self,
        conversation: &Conversation<'_>,
        talk: &mut Talk<'_>,
    ) -> Result<ProcessOutput, PortError> {
        if conversation.cancel.is_cancelled() {
            return Err(PortError::Cancelled);
        }
        let current_dir = conversation.current_dir.to_path_buf();
        let script = conversation.script.to_owned();
        lock(&self.calls).push((script, Vec::new(), current_dir.clone()));
        let reply = lock(&self.conversations).get(&current_dir).cloned();
        let reply = reply.unwrap_or_else(|| {
            Err(unrecorded(format!(
                "a recorded Python conversation in `{}`",
                current_dir.display()
            )))
        });
        if reply == Err(PortError::Cancelled) {
            conversation.cancel.cancel();
        }
        let output = reply?;
        talk(&mut output.stdout.as_slice(), &mut std::io::sink())?;
        Ok(ProcessOutput {
            stdout: Vec::new(),
            ..output
        })
    }
}

/// Names a source with no recorded tree by its size and first line, not its whole text.
fn missing(source: &str) -> String {
    let first = source.lines().next().unwrap_or_default();
    format!(
        "a recorded Python tree for the source of {} bytes whose first line is `{first}`",
        source.len()
    )
}

/// The program that runs the command its first argument gives.
const RUN: &str = "import subprocess, sys\nsubprocess.run(sys.argv[1], check=True)\n";

/// Lets a confined child read the files of `python`, a real interpreter that Mergus did not
/// create, by running each command that [`Python::converse`] gives, as the user would
/// (MG-REQ-0688.7). Only Windows needs one. Its children work in the directory `dir`.
///
/// # Errors
///
/// Fails with the [`PortError`] of [`Python::converse`] when it gives no command, or still fails
/// after its commands ran, and with that of [`Python::run`].
pub fn allow_confined(python: &dyn Python, dir: &Path) -> Result<(), PortError> {
    let cancel = CancelToken::new();
    let conversation = Conversation {
        script: "",
        current_dir: dir,
        cancel: &cancel,
    };
    let mut last = None;
    while let Err(error) = python.converse(&conversation, &mut |_, _| Ok(())) {
        let text = error.to_string();
        let command = text
            .split_once("ports-unconfined-unreadable ")
            .and_then(|(_, unreadable)| unreadable.split_once(" command=`"))
            .and_then(|(_, command)| command.strip_suffix('`'));
        match command {
            Some(command) if last.as_deref() != Some(command) => {
                python.run(RUN, &[command.to_owned()], dir)?;
                last = Some(command.to_owned());
            }
            _ => return Err(error),
        }
    }
    Ok(())
}

/// The failure of a call the test did not record.
fn unrecorded(what: String) -> PortError {
    PortError::NotFound(Place::new(PortName::Python, Operation::AnswerFrom, what))
}
