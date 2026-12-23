//! The ports one run of the binary uses, created by `main` or by a test, and the standard
//! input it reads.

use std::cell::RefCell;
use std::io::BufRead;
use std::path::Path;
use std::sync::Arc;

use mergus_cycle::CyclePorts;
use mergus_ports::real::RealClock;
use mergus_ports::{
    CancelToken, Clock, Database, Environment, FileSystem, Keychain, Network, Process,
    PythonInstaller, Random, Spawner, SqlParser,
};
use mergus_security::{SecretPlaces, Witness};
use mergus_upkeep::UpkeepPorts;

use crate::commands::confirm::Confirmations;

/// What the user types on a terminal, one line at a time.
pub trait Answers {
    /// The next line typed, without its line ending; `None` at the end of the input or when
    /// it cannot be read.
    fn line(&self) -> Option<String>;
}

impl<R: BufRead> Answers for RefCell<R> {
    fn line(&self) -> Option<String> {
        let mut line = String::new();
        match self.borrow_mut().read_line(&mut line) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_owned()),
        }
    }
}

/// Standard input as `secret set` reads it (MG-REQ-1007).
pub trait SecretInput {
    /// Whether standard input is a terminal.
    fn is_terminal(&self) -> bool;

    /// The next line typed on the terminal, not echoed, without its line ending; `None` when
    /// it cannot be read.
    fn hidden_line(&self) -> Option<String>;

    /// All of standard input; `None` when it cannot be read or is not UTF-8.
    fn all(&self) -> Option<String>;
}

/// The ports a run uses, created by `main` or by a test.
pub struct Ports<'a> {
    pub environment: &'a dyn Environment,
    pub files: &'a dyn FileSystem,
    pub clock: &'a dyn Clock,
    pub random: &'a dyn Random,
    /// DuckDB's SQL parser, which `validate` checks `.sql` models with (MG-REQ-0193).
    pub sql_parser: &'a dyn SqlParser,
    /// Whether standard output is a terminal (MG-REQ-1321).
    pub terminal: bool,
    /// Standard input when it is a terminal, which `init` asks its questions on
    /// (MG-REQ-1349.1).
    pub input: Option<&'a dyn Answers>,
    /// Standard input when it is a terminal, which an irreversible command asks its
    /// confirmation on (MG-REQ-1307).
    pub confirmations: Option<&'a dyn Confirmations>,
    /// Whether standard error is a terminal (MG-REQ-1307.1).
    pub stderr_terminal: bool,
    /// Standard input, which `secret set` reads the value from (MG-REQ-1007).
    pub secret_input: &'a dyn SecretInput,
    /// The keychain `secret set` writes into (MG-REQ-1007) and `doctor` reads (MG-REQ-1004).
    pub keychain: &'a dyn Keychain,
    /// The DuckDB `doctor --source` and `plan` attach database sources to (MG-REQ-0431,
    /// MG-REQ-0432); `None` when there is no user cache directory for its extensions.
    pub database: Option<&'a dyn Database>,
    /// The cancel token of `run` and `backfill`, which Ctrl-C sets (MG-REQ-0710.4).
    pub cancel: CancelToken,
    /// Set by a second Ctrl-C, after `cancel` (MG-REQ-0748.6).
    pub cancel_again: CancelToken,
    /// The children that run beside this process, and what it knows of itself: the runs
    /// `schedule` starts (MG-REQ-0748.4) and the process id of a lease (MG-REQ-0734.1).
    pub spawner: &'a dyn Spawner,
    /// Creates and opens the Python of the Polars steps (MG-REQ-0681).
    pub python: &'a dyn PythonInstaller,
    /// The child processes of a run: Menura, which stage 6 runs (MG-REQ-0719.4).
    pub process: &'a dyn Process,
    /// The witness of the secret values the run read, which checks what the run writes to
    /// ops, the catalog and the manifest (MG-REQ-0145); `None` checks nothing.
    pub witness: Option<&'a Witness>,
    /// The DuckDB that opens `ops.duckdb` (MG-REQ-0278); `None` keeps every journal and
    /// warns `MG-1101` (MG-REQ-0277.1).
    pub ops_database: Option<&'a dyn Database>,
    /// The network the alerts of a run are sent through (MG-REQ-1124.4).
    pub network: &'a dyn Network,
    /// The environment the command works on: `prod` until `--env` selects another
    /// (MG-REQ-1206.3).
    pub env: &'a str,
}

impl<'a> Ports<'a> {
    /// These ports, working on the environment `env`.
    pub fn on_environment<'b>(&self, env: &'b str) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            environment: self.environment,
            files: self.files,
            clock: self.clock,
            random: self.random,
            sql_parser: self.sql_parser,
            terminal: self.terminal,
            input: self.input,
            confirmations: self.confirmations,
            stderr_terminal: self.stderr_terminal,
            secret_input: self.secret_input,
            keychain: self.keychain,
            database: self.database,
            cancel: self.cancel.clone(),
            cancel_again: self.cancel_again.clone(),
            spawner: self.spawner,
            python: self.python,
            process: self.process,
            witness: self.witness,
            ops_database: self.ops_database,
            network: self.network,
            env,
        }
    }

    /// Where the secret references of the project at `root` are resolved (MG-REQ-1001,
    /// MG-REQ-1008.4).
    pub fn secrets<'b>(&self, root: &'b Path) -> SecretPlaces<'b>
    where
        'a: 'b,
    {
        SecretPlaces {
            environment: self.environment,
            keychain: self.keychain,
            files: self.files,
            root,
            witness: self.witness,
        }
    }

    /// The ports the upkeep of the project uses.
    pub fn upkeep(&self) -> UpkeepPorts<'a> {
        UpkeepPorts {
            files: self.files,
            database: self.database,
            ops_database: self.ops_database,
        }
    }

    /// The ports the run cycle uses, on the environment of the command.
    pub fn cycle(&self) -> CyclePorts<'a> {
        CyclePorts {
            files: self.files,
            environment: self.environment,
            keychain: self.keychain,
            clock: self.clock,
            adapter_clock: Arc::new(RealClock::new()),
            random: self.random,
            sql_parser: self.sql_parser,
            database: self.database,
            witness: self.witness,
            env: self.env,
        }
    }

    /// These ports, whose work `cancel` cancels.
    pub fn with_cancel(&self, cancel: CancelToken) -> Ports<'a> {
        Ports {
            cancel,
            ..self.on_environment(self.env)
        }
    }

    /// These ports, with the environment `environment`.
    pub fn with_environment<'b>(&self, environment: &'b dyn Environment) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            environment,
            ..self.on_environment(self.env)
        }
    }
}
