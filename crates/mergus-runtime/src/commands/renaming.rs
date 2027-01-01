//! `mergus mv`: another name for a table, in every file of the project that says it and in the store
//! (MG-REQ-0387.4, MG-REQ-0390).

use std::path::Path;

use mergus_cycle::{CycleError, runs_ended, store_alone};
use mergus_load::{SqlCatalog, store_of, written};
use mergus_ports::{Database, FileLock};
use mergus_project::{Configuration, PROD, RAW, comparable, read_configuration, read_layout};
use mergus_upkeep::{
    MoveError, NOT_RENAMED, Rename, RenameTold, Renamed, Renaming, RowsCopied, hold_writers,
};

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::confirm::{Stopped, confirm, refused};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::output::{Output, no_result};
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{DRY_RUN, NEW_NAME, TABLE};
use crate::commands::validate::collect;
use mergus_contracts::generated::mergus_events_v1::CommandResult;
use mergus_contracts::{Diagnostic, Told};

/// `mergus mv <table> <new name>`.
///
/// # Errors
///
/// Fails when the project cannot be read, and on a wrong use.
pub(crate) fn command(
    ports: &Ports<'_>,
    invocation: &Invocation,
    output: &mut Output<'_>,
) -> Result<Stopped, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(configuration) = collect(read_configuration(ports.files, &root), &mut diagnostics)?
    else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let store = Store::of(ports, &root, &configuration)?;
    let renaming = store.renaming(ports, &root);
    if !invocation.flag(DRY_RUN) {
        let Some(_held) = held(ports, &root)? else {
            return Ok(refused(busy()));
        };
        if let Some(ended) = renaming.unfinished() {
            return Ok(refused(ended));
        }
    }
    let Some(layout) = collect(read_layout(ports.files, &root), &mut diagnostics)? else {
        return Ok((exit::SUCCESS, diagnostics));
    };
    let [from, to] = [TABLE, NEW_NAME].map(|name| invocation.value(name).unwrap_or_default());
    let project = Renamed {
        files: ports.files,
        root: &root,
        layout: &layout,
        configuration: &configuration,
    };
    let rename = match project.plan(from, to) {
        Ok(rename) => rename,
        Err(error) => return Ok(refused(Diagnostic::of_code(NOT_RENAMED, error.text()))),
    };
    let job = Job {
        ports,
        root: &root,
        store: &store,
        names: (from, to),
        rename,
    };
    job.done(invocation, output)
}

/// Holds what writes in the project at `root`; `None` when another command renames a table or moves
/// the catalog.
fn held(ports: &Ports<'_>, root: &Path) -> Result<Option<FileLock>, CommandError> {
    let work = project::work_of(ports.environment, ports.files, root)?;
    Ok(hold_writers(ports.files, &work)?)
}

/// The refusal of a rename while another command writes.
fn busy() -> Diagnostic {
    Diagnostic::of_code(NOT_RENAMED, MoveError::Busy.text())
}

/// The store of a project; `None` when nothing was ever written in it.
pub(crate) struct Store(Option<SqlCatalog>);

impl Store {
    /// It, when something was written in it.
    pub(crate) fn as_ref(&self) -> Option<&SqlCatalog> {
        self.0.as_ref()
    }

    /// That of the project at `root`, read as `configuration`.
    pub(crate) fn of(
        ports: &Ports<'_>,
        root: &Path,
        configuration: &Configuration,
    ) -> Result<Self, CommandError> {
        if !written(ports.files, &configuration.warehouse(root).catalog) {
            return Ok(Self(None));
        }
        let cycle = ports.cycle();
        let store = store_of(configuration, root, &cycle.catalog_secrets(), ports.files);
        let store = store.map_err(|error| CommandError::Unreadable(error.text()))?;
        Ok(Self(Some(store)))
    }

    /// What renames the tables of the project at `root`, whose store it is.
    pub(crate) fn renaming<'a>(&'a self, ports: &'a Ports<'a>, root: &'a Path) -> Renaming<'a> {
        Renaming {
            files: ports.files,
            root,
            store: ports.database.zip(self.as_ref()),
        }
    }
}

/// A rename that can begin.
struct Job<'a> {
    ports: &'a Ports<'a>,
    root: &'a Path,
    store: &'a Store,
    names: (&'a str, &'a str),
    rename: Rename,
}

impl Job<'_> {
    /// Says what changes, asks when rows are copied, and changes it.
    fn done(
        &self,
        invocation: &Invocation,
        output: &mut Output<'_>,
    ) -> Result<Stopped, CommandError> {
        let renaming = self.store.renaming(self.ports, self.root);
        let (from, to) = self.names;
        let schema = from.split('.').next().unwrap_or_default();
        let loaded = comparable(schema) == RAW;
        let copied = if loaded {
            self.database()?;
            match renaming.rows(from, to) {
                Ok(copied) => copied,
                Err(error) => return Ok(refused(error.diagnostic())),
            }
        } else {
            RowsCopied::default()
        };
        let told = RenameTold {
            names: self.names,
            rename: &self.rename,
        };
        let lines = told.lines(loaded.then_some(copied));
        if !invocation.flag(DRY_RUN) {
            if loaded
                && let Some(stopped) = confirm(self.ports, invocation, output, PROD, lines.clone())?
            {
                return Ok(stopped);
            }
            if let Err(error) = self.changed(&renaming, loaded)? {
                return Ok(refused(error));
            }
        }
        let renamed = !invocation.flag(DRY_RUN);
        output.set_result(CommandResult {
            table_renamed: Some(told.result(copied, renamed)),
            ..no_result()
        });
        output.outcome(Outcome::TableRenamed {
            lines,
            renamed: renamed.then(|| (from.to_owned(), to.to_owned())),
        })?;
        Ok((exit::SUCCESS, Vec::new()))
    }

    /// The database that copies the rows.
    fn database(&self) -> Result<&dyn Database, CommandError> {
        let database = self.ports.database;
        database.ok_or_else(|| CommandError::Unreadable(CycleError::NoDatabase.text()))
    }

    /// Changes the files, and the store when the table is `loaded`, while no other command of the
    /// project writes.
    fn changed(
        &self,
        renaming: &Renaming<'_>,
        loaded: bool,
    ) -> Result<Result<(), Diagnostic>, CommandError> {
        let ports = self.ports;
        let Some(_held) = held(ports, self.root)? else {
            return Ok(Err(busy()));
        };
        let work = project::work_of(ports.environment, ports.files, self.root)?;
        let seen = (ports.files, ports.clock);
        let alone = match self.store.0.as_ref().filter(|_| loaded) {
            Some(store) => store_alone(seen, &work, ports.database, &store.catalog),
            None => runs_ended(ports.files, ports.clock, &work).map(|ended| ended.then_some(None)),
        };
        let alone = alone.map_err(|error| CommandError::Unreadable(error.text()))?;
        let Some(alone) = alone else {
            return Ok(Err(busy()));
        };
        let done = renaming.apply(self.names, &self.rename, loaded);
        drop(alone);
        Ok(done.map_err(|error| error.diagnostic()))
    }
}
