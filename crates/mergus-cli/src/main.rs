//! The `mergus` binary; translates arguments and output only.
//!
//! The product name is defined once, as [`mergus_contracts::names::BINARY`] (MG-REQ-0207).
//! This crate derives everything named after it, such as the prefix of its environment
//! variables, in [`name`] (MG-REQ-1325).
//!
//! `main` wires the real ports and hands them to [`run::run`], which parses the command line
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
//! `run status` shows how a run goes, or waits for its end ([`run_status`]).

#![forbid(unsafe_code)]

mod args;
mod arrow_types;
mod audit;
mod audit_at;
mod backup;
mod care;
mod catalog;
mod cli_schema;
mod commands;
mod confirm;
mod detector;
mod diagnostic;
mod diff;
mod doctor;
mod environment;
mod error;
mod execution;
mod exit;
mod explain;
mod files;
mod fmt;
mod force_schema;
mod freshness;
mod idempotency;
mod in_place;
mod init;
mod inputs;
mod layout;
mod limits;
mod lineage;
mod migrate;
mod mode;
mod models;
mod name;
mod numbering;
mod ops;
mod output;
mod pii;
mod planning;
mod polars;
mod ports;
mod project;
mod promote;
mod publication;
mod quality;
mod rollback;
mod run;
mod run_id;
mod run_report;
mod run_status;
mod scaffold;
mod schedule;
mod secret;
mod selection;
mod settings;
mod status;
mod step_events;
mod time;
mod validate;
mod why;
mod work;

use std::io::{BufRead, IsTerminal, Read};
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::Duration;

use mergus_ports::real::{
    RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealKeychain, RealNetwork,
    RealProcess, RealPython, RealRandom, RealSpawner, RealSqlParser,
};
use mergus_ports::{Database, Environment, PortError, Python};
use mergus_runtime::CancelToken;
use mergus_security::Witness;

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

/// The interpreter of a project, found as [`RealPython::locate`] does.
struct ProjectPython;

impl run::Interpreters for ProjectPython {
    fn locate(
        &self,
        root: &Path,
        env: Vec<(String, String)>,
    ) -> Result<Box<dyn Python>, PortError> {
        let python = RealPython::locate(None, root, env)?;
        Ok(Box::new(python))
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

/// The DuckDB of the command run in the environment `started`, `None` without a cache
/// directory.
fn database(started: &dyn Environment) -> Option<RealDatabase> {
    // MG-REQ-1550, MG-REQ-1354.2: the relative locations of the project start at its
    // directory, wherever the command was run; every other path starts where it was.
    let project = project::of_command(started, &RealFileSystem);
    if let Some(root) = &project {
        // A directory that cannot be entered cannot be read either: the command reports it.
        RealDatabase::resolve_from(root).ok();
    }
    // MG-REQ-1550.2: `[cache] location` replaces `mergus/` under the user cache directory.
    let cache = project.and_then(|root| project::cache_of(&RealFileSystem, &root));
    match cache {
        Some(cache) => Some(RealDatabase::caching_in(&cache)),
        None => RealEnvironment
            .cache_dir()
            .map(|cache_dir| RealDatabase::new(&cache_dir)),
    }
}

fn main() -> ExitCode {
    let random = RealRandom::new();
    let (cancel, cancel_again) = interrupts();
    let started = project::ProjectEnvironment {
        inner: &RealEnvironment,
        root: RealEnvironment.current_dir().ok(),
    };
    let database = database(&started);
    // MG-REQ-0278: `ops.duckdb` loads no extension, so it opens without a user cache too.
    let ops_database = database
        .clone()
        .unwrap_or_else(|| RealDatabase::new(Path::new("")));
    // MG-REQ-0145, INV-06 asserted at runtime: every secret value read is remembered, and
    // standard output and error refuse to write one.
    let witness = Witness::new();
    let environment = witness.environment(&started);
    let keychain = witness.keychain(&RealKeychain);
    let ports = run::Ports {
        environment: &environment,
        files: &RealFileSystem,
        clock: &RealClock::new(),
        random: &random,
        sql_parser: &RealSqlParser::new(),
        terminal: std::io::stdout().is_terminal(),
        input: std::io::stdin()
            .is_terminal()
            .then_some(&Stdin as &dyn run::Answers),
        confirmations: std::io::stdin()
            .is_terminal()
            .then_some(&Stdin as &dyn confirm::Confirmations),
        stderr_terminal: std::io::stderr().is_terminal(),
        secret_input: &Stdin,
        keychain: &keychain,
        database: database.as_ref().map(|database| database as &dyn Database),
        cancel,
        cancel_again,
        spawner: &RealSpawner,
        python: &ProjectPython,
        process: &RealProcess,
        witness: Some(&witness),
        ops_database: Some(&ops_database),
        network: &RealNetwork::new(),
        env: mergus_project::PROD,
    };
    let mut stdout = witness.writer("standard output", std::io::stdout());
    let mut stderr = witness.writer("standard error", std::io::stderr());
    let code = run::run(&ports, &mut stdout, &mut stderr);
    ExitCode::from(code)
}

#[cfg(test)]
mod tests;
