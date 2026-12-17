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
//! ([`rollback`]).

#![forbid(unsafe_code)]

mod args;
mod arrow_types;
mod audit;
mod audit_at;
mod care;
mod catalog;
mod cli_schema;
mod commands;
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
mod force_schema;
mod idempotency;
mod in_place;
mod init;
mod inputs;
mod layout;
mod limits;
mod lineage;
mod mode;
mod models;
mod name;
mod numbering;
mod ops;
mod output;
mod pii;
mod planning;
mod polars;
mod project;
mod promote;
mod publication;
mod quality;
mod rollback;
mod run;
mod run_id;
mod run_report;
mod scaffold;
mod secret;
mod selection;
mod settings;
mod status;
mod step_events;
mod time;
mod validate;
mod work;

use std::cell::RefCell;
use std::io::{IsTerminal, Read, StdinLock};
use std::path::Path;
use std::process::ExitCode;

use mergus_ports::real::{
    RealClock, RealDatabase, RealEnvironment, RealFileSystem, RealKeychain, RealNetwork,
    RealProcess, RealPython, RealRandom, RealSqlParser,
};
use mergus_ports::{Database, Environment, PortError, Python};
use mergus_runtime::CancelToken;
use mergus_security::Witness;

/// Standard input, read through the lock `main` holds (MG-REQ-1007).
struct Stdin<'a>(&'a RefCell<StdinLock<'static>>);

impl run::SecretInput for Stdin<'_> {
    fn is_terminal(&self) -> bool {
        std::io::stdin().is_terminal()
    }

    /// Reads the line from the terminal with echo turned off.
    fn hidden_line(&self) -> Option<String> {
        rpassword::read_password().ok()
    }

    fn all(&self) -> Option<String> {
        let mut value = String::new();
        self.0.borrow_mut().read_to_string(&mut value).ok()?;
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

fn main() -> ExitCode {
    let random = RealRandom::new();
    // MG-REQ-0710.4: Ctrl-C sets the cancel token; a second Ctrl-C sets it again, so the run
    // still ends through its finalizer. Without a handler, Ctrl-C keeps its default.
    let cancel = CancelToken::new();
    let token = cancel.clone();
    ctrlc::set_handler(move || token.cancel()).ok();
    let stdin = RefCell::new(std::io::stdin().lock());
    let database = RealEnvironment
        .cache_dir()
        .map(|cache_dir| RealDatabase::new(&cache_dir));
    // MG-REQ-0278: `ops.duckdb` loads no extension, so it opens without a user cache too.
    let ops_database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap_or_default());
    // MG-REQ-0145, INV-06 asserted at runtime: every secret value read is remembered, and
    // standard output and error refuse to write one.
    let witness = Witness::new();
    let environment = witness.environment(&RealEnvironment);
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
            .then_some(&stdin as &dyn run::Answers),
        secret_input: &Stdin(&stdin),
        keychain: &keychain,
        database: database.as_ref().map(|database| database as &dyn Database),
        cancel,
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
