//! The `mergus` binary; translates arguments and output only.
//!
//! The product name is defined once, as [`mergus_contracts::names::BINARY`] (MG-REQ-0207).
//! This crate derives everything named after it, such as the prefix of its environment
//! variables, in [`name`] (MG-REQ-1325).
//!
//! `main` takes the ports of this machine and hands them to [`run::run`], which parses the command line
//! ([`args`]), runs the command and reports what it found: events on standard output with
//! `--json` ([`output`]), errors in the layout of [`layout`] on standard error otherwise, with
//! colors only in the interactive mode ([`mode`]). Every error carries an `MG-####` code whose
//! exit code, hint and cause come from the catalog of `errors/` ([`catalog`]).
//!
//! The commands and their arguments are defined once, in [`commands`]: the parser reads
//! them and `mergus schema` prints them ([`cli_schema`]). `init` ([`init`]), `new model` and
//! `add source` ([`scaffold`]) build a plan of files ([`files`]) that is checked before
//! anything is written, and that `--dry-run` lists instead.
//!
//! `ls` and `plan` read the project ([`models`]) and select models ([`selection`]); `plan`
//! resolves its settings ([`settings`]) and writes the plan of `mergus-plan` ([`planning`]).
//! `explain` prints an error code's catalog file or a model's options ([`explain`]).
//! `run` and `backfill` drive the run cycle of `mergus-runtime` into candidates in work
//! ([`execution`], [`work`], [`polars`]). A command that changes state, given
//! `--idempotency-key`, runs once per key and arguments ([`idempotency`]).
//! `doctor` shows which link of the resolution chain answers for each secret reference of the
//! sources, never its value ([`doctor`]). `status` shows the health of each table of the
//! current manifest of an environment ([`status`]); `lineage` walks the lineage of a model or a
//! column with the version of each node ([`lineage`]); `diff` compares the current manifests
//! of two environments ([`diff`]). `promote` moves `prod` to the manifest of another
//! environment ([`promote`]); `rollback` moves an environment back to its previous manifest
//! ([`rollback`]). Both ask the user to confirm before they change anything ([`confirm`]).
//! `python status`, `python install` and `python remove` show, create and delete the managed
//! environment the Polars steps run in ([`python`]).
//! `run status` shows how a run goes, or waits for its end ([`run_status`]).

#![forbid(unsafe_code)]

mod arrow_types;
mod detector;
mod dev;
mod execution;
mod explain;
mod idempotency;
mod in_place;
mod inputs;
mod layout;
mod mode;
mod models;
mod numbering;
mod parameters;
mod pii;
mod planning;
mod polars;
mod preview;
mod promote;
mod publication;
mod quality;
mod run;
mod run_report;
mod selection;
mod step_events;
mod terminal;
mod text;
mod why;
mod work;

pub(crate) use mergus_runtime::commands::{
    args, care, catalog, confirm, diagnostic, environment, error, exit, force_schema, freshness,
    lease, limits, name, output, ports, project, python, settings, table as commands, time,
    validate,
};

use std::io::{BufRead, IsTerminal, Read};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use mergus_runtime::command::{CancelToken, on_this_machine};

/// Standard input, locked for each read (MG-REQ-1007).
struct Stdin;

impl run::Answers for Stdin {
    fn line(&self) -> Option<String> {
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        }
    }
}

/// How often a question looks at its cancel token while it waits for a line.
const QUESTION_POLL: Duration = Duration::from_millis(50);

impl confirm::Confirmations for Stdin {
    /// Reads the line on another thread, so that Ctrl-C ends the question at once
    /// (MG-REQ-1307.3); the process ends without waiting for that thread.
    fn answer(&self, cancel: &CancelToken) -> confirm::Typed {
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(run::Answers::line(&Stdin));
        });
        loop {
            if cancel.is_cancelled() {
                return confirm::Typed::Cancelled;
            }
            match receiver.recv_timeout(QUESTION_POLL) {
                Ok(Some(line)) => return confirm::Typed::Line(line),
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return confirm::Typed::End;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl run::SecretInput for Stdin {
    fn is_terminal(&self) -> bool {
        std::io::stdin().is_terminal()
    }

    /// Reads the line from the terminal with echo turned off.
    fn hidden_line(&self) -> Option<String> {
        rpassword::read_password().ok()
    }

    fn all(&self) -> Option<String> {
        let mut value = String::new();
        std::io::stdin().lock().read_to_string(&mut value).ok()?;
        Some(value)
    }
}

/// The cancel tokens Ctrl-C sets. MG-REQ-0710.4: Ctrl-C sets the first; a second Ctrl-C
/// sets it again, so the run still ends through its finalizer. MG-REQ-0748.6: a second
/// Ctrl-C also sets the second, which `schedule` reads. Without a handler, Ctrl-C keeps its
/// default.
fn interrupts() -> (CancelToken, CancelToken) {
    let cancel = CancelToken::new();
    let cancel_again = CancelToken::new();
    let (token, again) = (cancel.clone(), cancel_again.clone());
    ctrlc::set_handler(move || {
        if token.is_cancelled() {
            again.cancel();
        }
        token.cancel();
    })
    .ok();
    (cancel, cancel_again)
}

fn main() -> ExitCode {
    let (cancel, cancel_again) = interrupts();
    let code = on_this_machine(|machine| {
        let asks = std::io::stdin().is_terminal();
        let ports = run::Ports {
            environment: machine.environment,
            files: machine.files,
            clock: machine.clock,
            random: machine.random,
            sql_parser: machine.sql_parser,
            terminal: std::io::stdout().is_terminal(),
            input: asks.then_some(&Stdin as &dyn run::Answers),
            confirmations: asks.then_some(&Stdin as &dyn confirm::Confirmations),
            stderr_terminal: std::io::stderr().is_terminal(),
            secret_input: &Stdin,
            keychain: machine.keychain,
            database: machine.database,
            cancel,
            cancel_again,
            spawner: machine.spawner,
            python: machine.python,
            process: machine.process,
            witness: machine.witness,
            ops_database: machine.ops_database,
            network: machine.network,
            env: mergus_project::PROD,
        };
        let mut stdout = machine.guarded("standard output", std::io::stdout());
        let mut stderr = machine.guarded("standard error", std::io::stderr());
        run::run(&ports, &mut stdout, &mut stderr)
    });
    ExitCode::from(code)
}

#[cfg(test)]
mod tests;
