//! The machine of one command and who called it, on the environment the command works on.

use mergus_cycle::Git;
use std::ops::Deref;
use std::path::Path;
use std::sync::Arc;

use mergus_cycle::{CycleError, CyclePorts};
use mergus_ports::real::RealClock;
use mergus_ports::{CancelToken, Database, Environment, FileSystem, SqlParser, Writer};
use mergus_security::SecretPlaces;
use mergus_upkeep::UpkeepPorts;

use crate::commands::error::CommandError;
use crate::{Asked, Call, Interface, Person};

/// The machine of one command, read through it, and who called the command.
#[derive(Clone)]
pub(crate) struct Ports<'a> {
    /// The machine.
    machine: crate::Ports<'a>,
    /// Cancels the command (MG-REQ-0710.4).
    pub(crate) cancel: CancelToken,
    /// Cancels, after `cancel`, the runs `schedule` waits for (MG-REQ-0748.6).
    pub(crate) cancel_again: CancelToken,
    /// Who answers what the command asks.
    pub(crate) person: Option<&'a dyn Person>,
    /// What serves the interface of a project to a browser.
    pub(crate) interface: Option<&'a dyn Interface>,
    /// Who the versions of the store say wrote them (MG-REQ-0552.1).
    writer: Option<&'a Writer>,
    /// The environment the command works on: `prod` until `--env` selects another
    /// (MG-REQ-1206.3).
    pub(crate) env: &'a str,
}

impl<'a> Deref for Ports<'a> {
    type Target = crate::Ports<'a>;

    fn deref(&self) -> &Self::Target {
        &self.machine
    }
}

impl<'a> Ports<'a> {
    /// `machine`, called by `call`, on `prod`.
    pub(crate) fn new(machine: &crate::Ports<'a>, call: &Call<'a>) -> Self {
        Self {
            machine: *machine,
            cancel: call.cancel.clone(),
            cancel_again: call.cancel_again.clone(),
            person: call.person,
            interface: call.interface,
            writer: None,
            env: mergus_project::PROD,
        }
    }

    /// The `git` of the machine, which gets no secret (MG-REQ-1067).
    pub(crate) fn git(&self) -> Git<'a> {
        Git {
            process: self.machine.process,
            environment: self.machine.environment,
        }
    }

    /// The machine, which other threads may use too.
    pub(crate) fn machine(&self) -> crate::Ports<'a> {
        self.machine
    }

    /// The DuckDB that opens operations.
    ///
    /// # Errors
    ///
    /// Fails with [`CycleError::NoDatabase`] without a cache directory for its extensions.
    pub(crate) fn operations(&self) -> Result<&'a dyn Database, CommandError> {
        let database = self.machine.ops_database;
        database.ok_or_else(|| CycleError::NoDatabase.into())
    }

    /// The person who reads and answers the question `asked`, when there is one.
    pub(crate) fn who_answers(&self, asked: Asked) -> Option<&'a dyn Person> {
        self.person.filter(|person| person.can_answer(asked))
    }

    /// These ports, working on the environment `env`.
    pub(crate) fn on_environment<'b>(&self, env: &'b str) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            env,
            ..self.clone()
        }
    }

    /// These ports, whose versions of the store say that `writer` wrote them (MG-REQ-0552.1).
    pub(crate) fn written_by<'b>(&self, writer: &'b Writer) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            writer: Some(writer),
            ..self.clone()
        }
    }

    /// Where the secret references of the project at `root` are resolved (MG-REQ-1001,
    /// MG-REQ-1008.4).
    pub(crate) fn secrets<'b>(&self, root: &'b Path) -> SecretPlaces<'b>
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
    pub(crate) fn upkeep(&self) -> UpkeepPorts<'a> {
        UpkeepPorts {
            files: self.files,
            database: self.database,
            ops_database: self.ops_database,
        }
    }

    /// The ports the run cycle uses, on the environment of the command.
    pub(crate) fn cycle(&self) -> CyclePorts<'a> {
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
            writer: self.writer,
            env: self.env,
        }
    }

    /// These ports, reading files with `files` and parsing SQL with `sql_parser`.
    pub(crate) fn reading_with<'b>(
        &self,
        files: &'b dyn FileSystem,
        sql_parser: &'b dyn SqlParser,
    ) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            machine: crate::Ports {
                files,
                sql_parser,
                ..self.machine
            },
            ..self.clone()
        }
    }

    /// These ports, whose work `cancel` cancels.
    pub(crate) fn with_cancel(&self, cancel: CancelToken) -> Ports<'a> {
        Ports {
            cancel,
            ..self.clone()
        }
    }

    /// These ports, with the environment variables and directories of `environment`.
    pub(crate) fn with_environment<'b>(&self, environment: &'b dyn Environment) -> Ports<'b>
    where
        'a: 'b,
    {
        Ports {
            machine: crate::Ports {
                environment,
                ..self.machine
            },
            ..self.clone()
        }
    }
}
