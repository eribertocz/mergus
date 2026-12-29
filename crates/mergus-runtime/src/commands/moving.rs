//! `mergus catalog move`: takes the catalog and operations of a project from SQLite to PostgreSQL
//! or back, without moving a data file (MG-REQ-0535). And `mergus catalog open`: the lines that open
//! the store in other programs (MG-REQ-0544.4).

use std::path::Path;
use std::time::Duration;

use mergus_adapter_ducklake::{opening_in_python, opening_statements};
use mergus_cycle::{CycleError, SharedLock, hold_store, other_run_alive};
use mergus_load::{store_of, written};
use mergus_ports::{DuckLakeCatalog, FileLock};
use mergus_project::{Catalog, Configuration, PROD, SecretForm, read_configuration};
use mergus_publish::writable;
use mergus_upkeep::{
    MoveError, Moving, NOT_MOVED, ProjectMove, Side, hold_writers, moved_project, moved_since,
    remembered, set_catalog,
};
use serde_json::json;

use crate::Outcome;
use crate::commands::args::Invocation;
use crate::commands::confirm::{Stopped, confirm, refused};
use crate::commands::error::CommandError;
use crate::commands::exit;
use crate::commands::ops;
use crate::commands::output::Output;
use crate::commands::ports::Ports;
use crate::commands::project;
use crate::commands::table::{CATALOG_SECRET, DRY_RUN, KINDS, TO};
use crate::commands::validate::collect;
use mergus_command::UsageError;
use mergus_contracts::{Diagnostic, Text, Told, text};

/// The code of what meets other writers past the limit (MG-REQ-0532.4).
const CONTENDED: &str = "MG-0515";

/// How many times a move looks whether the runs under way ended, and the pause between two looks.
const LOOKS: u32 = 600;
const PAUSE: Duration = Duration::from_millis(100);

/// `mergus catalog move`.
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
    let secret = target(invocation)?;
    let warehouse = configuration.warehouse(&root);
    if matches!(warehouse.catalog, Catalog::Sqlite { .. }) == secret.is_none() {
        return ended(ports, &root, &configuration, output);
    }
    if let Err(error) = writable(&configuration, &root) {
        return Ok(refused(Diagnostic::of_code(
            error.code().unwrap_or(NOT_MOVED),
            error.text(),
        )));
    }
    let Some((text, moved)) = moved_project(ports.files, &root, &configuration, secret)? else {
        return Ok(refused(Diagnostic::of_code(
            NOT_MOVED,
            text!("runtime-write-the-catalog"),
        )));
    };
    let project = ProjectMove {
        files: ports.files,
        root: &root,
        from: &configuration,
        to: &moved,
        text: &text,
    };
    let job = Job { ports, project };
    match job.done(invocation, output)? {
        Ok(stopped) => Ok(stopped),
        Err(error) => Ok(refused(Diagnostic::of_code(error.code(), error.text()))),
    }
}

/// The catalog is of the kind asked for. A move that was stopped after `project.toml` named it, and
/// before the former one was renamed, ends here (MG-REQ-0535.3).
fn ended(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
    output: &mut Output<'_>,
) -> Result<Stopped, CommandError> {
    let mut diagnostics = Vec::new();
    let mut former = configuration.clone();
    let is_left = match configuration.warehouse(root).catalog {
        Catalog::Postgres { .. } => {
            set_catalog(&mut former, None);
            written(ports.files, &former.warehouse(root).catalog)
        }
        Catalog::Sqlite { .. } => {
            let left = remembered(ports.files, root).filter(|(_, renamed)| !renamed);
            let secret = left.map(|(secret, _)| secret);
            set_catalog(&mut former, secret.as_deref());
            secret.is_some()
        }
    };
    if is_left {
        let project = ProjectMove {
            files: ports.files,
            root,
            from: &former,
            to: configuration,
            text: "",
        };
        let (kept, warning) = project.retire(&Job { ports, project }.moving()?);
        diagnostics.extend(warning);
        project.remember(diagnostics.is_empty())?;
        output.outcome(moved(Vec::new(), Some(kept)))?;
    } else {
        output.outcome(Outcome::CatalogStays)?;
    }
    Ok((exit::SUCCESS, diagnostics))
}

/// The secret of the PostgreSQL that `invocation` moves to, `None` for SQLite.
fn target(invocation: &Invocation) -> Result<Option<&str>, CommandError> {
    let [postgres, _] = KINDS;
    let secret = invocation.value(CATALOG_SECRET);
    if invocation.value(TO) != Some(postgres) {
        return Ok(None);
    }
    let Some(secret) = secret else {
        return Err(UsageError::MissingArgument {
            argument: CATALOG_SECRET,
            command: invocation.command.name(),
        }
        .into());
    };
    if SecretForm::of_value(&json!({ "secret": secret })).is_none() {
        return Err(UsageError::InvalidValue {
            argument: CATALOG_SECRET,
            given: secret.to_owned(),
            closest: "warehouse",
        }
        .into());
    }
    Ok(Some(secret))
}

/// A move that can begin.
struct Job<'a> {
    ports: &'a Ports<'a>,
    project: ProjectMove<'a>,
}

impl Job<'_> {
    /// Checks, asks, copies, compares, writes `project.toml` and renames the former side.
    fn done(
        &self,
        invocation: &Invocation,
        output: &mut Output<'_>,
    ) -> Result<Result<Stopped, MoveError>, CommandError> {
        let moving = self.moving()?;
        let copied = match moving.check() {
            Ok(copied) => copied,
            Err(error) => return Ok(Err(error)),
        };
        if invocation.flag(DRY_RUN) {
            output.outcome(moved(self.project.lines(copied), None))?;
            return Ok(Ok((exit::SUCCESS, Vec::new())));
        }
        let mut question = self.project.lines(copied);
        question.push(text!("runtime-move-waits"));
        if let Some(stopped) = confirm(self.ports, invocation, output, PROD, question)? {
            return Ok(Ok(stopped));
        }
        let held = match self.hold(&moving.from.store.catalog)? {
            Ok(held) => held,
            Err(error) => return Ok(Err(error)),
        };
        if let Err(error) = moving.copy() {
            return Ok(Err(error));
        }
        self.project.remember(false)?;
        self.project.write()?;
        let (kept, warning) = self.project.retire(&moving);
        self.project.remember(warning.is_none())?;
        drop(held);
        output.outcome(moved(self.project.lines(copied), Some(kept)))?;
        Ok(Ok((exit::SUCCESS, warning.into_iter().collect())))
    }

    fn moving(&self) -> Result<Moving<'_>, CommandError> {
        let database = self
            .ports
            .database
            .ok_or_else(|| CommandError::Unreadable(CycleError::NoDatabase.text()))?;
        let side = |configuration| side_of(self.ports, self.project.root, configuration);
        Ok(Moving {
            database,
            files: self.ports.files,
            clock: self.ports.clock,
            from: side(self.project.from)?,
            to: side(self.project.to)?,
            mark: self.project.mark(),
        })
    }

    /// Holds what writes, once the runs under way ended.
    fn hold(&self, store: &DuckLakeCatalog) -> Result<Result<Held, MoveError>, CommandError> {
        let ports = self.ports;
        let work = project::work_of(ports.environment, ports.files, self.project.root)?;
        let lock = match hold_writers(ports.files, &work) {
            Ok(Some(lock)) => lock,
            Ok(None) => return Ok(Err(MoveError::Busy)),
            Err(error) => return Ok(Err(error)),
        };
        for _ in 0..LOOKS {
            let alive = other_run_alive(ports.files, &work, "")
                .map_err(|error| CommandError::Unreadable(error.text()))?;
            if !alive {
                let shared = ports.database.map(|database| hold_store(database, store));
                let held = shared.transpose().map(|shared| Held {
                    _lock: lock,
                    _shared: shared.flatten(),
                });
                return Ok(held.map_err(|_| MoveError::Busy));
            }
            ports.clock.sleep(PAUSE);
        }
        Ok(Err(MoveError::Busy))
    }
}

/// What a move copied, and where the former catalog is `kept` once it is done.
fn moved(lines: Vec<Text>, kept: Option<Vec<String>>) -> Outcome {
    Outcome::CatalogMoved { lines, kept }
}

/// What a move holds until `project.toml` names the new catalog.
struct Held {
    _lock: FileLock,
    _shared: Option<SharedLock>,
}

/// The refusal of a command that writes in the project at `root`, read as `configuration`, when its
/// catalog moves or moved since it was read (MG-REQ-0535.1): the command waits for the move, and
/// then its catalog is a former one. Called with the run lock held, which a move waits for.
///
/// # Errors
///
/// Fails when the user has no cache directory for the work folder.
pub(crate) fn moved_meanwhile(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Option<Diagnostic>, CommandError> {
    let work = project::work_of(ports.environment, ports.files, root)?;
    let seen = (ports.files, ports.clock);
    Ok(moved_since(seen, (root, &work), configuration)
        .then(|| Diagnostic::of_code(CONTENDED, text!("runtime-the-catalog-moved"))))
}

/// The former catalogs and operations of the project at `root`, each with its size when it can be
/// known (MG-REQ-0535.5).
pub(crate) fn former(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Vec<(String, Option<u64>)> {
    let side = |there: &Configuration| side_of(ports, root, there).ok();
    let read = (ports.files, ports.database);
    mergus_upkeep::former(read, root, configuration, side)
}

/// The catalog and the operations of the project at `root`, read as `configuration`.
fn side_of(
    ports: &Ports<'_>,
    root: &Path,
    configuration: &Configuration,
) -> Result<Side, CommandError> {
    let cycle = ports.cycle();
    let store = store_of(configuration, root, &cycle.catalog_secrets(), ports.files)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let project = Some(&configuration.project.value);
    let operations = ops::settings_of(&ports.machine(), root, project)?;
    Ok(Side::new(store, operations))
}

/// `mergus catalog open`: writes how DuckDB and Python open the store, with no secret
/// (MG-REQ-0544.4).
///
/// # Errors
///
/// Fails when the project cannot be read or the secret of its catalog has no value.
pub(crate) fn open(
    ports: &Ports<'_>,
    output: &mut Output<'_>,
) -> Result<Vec<Diagnostic>, CommandError> {
    let root = project::find(ports.environment, ports.files)?;
    let mut diagnostics = Vec::new();
    let Some(every) = collect(read_configuration(ports.files, &root), &mut diagnostics)? else {
        return Ok(diagnostics);
    };
    let configuration = mergus_cycle::seen(&ports.cycle(), &root, &every)
        .map_err(|error| CommandError::Unreadable(error.text()))?;
    let store = side_of(ports, &root, &configuration)?.store;
    let duckdb = opening_statements(&store.catalog);
    let python = opening_in_python(&duckdb);
    output.outcome(Outcome::StoreOpens {
        duckdb,
        python,
        server: store.catalog.postgres().is_some(),
    })?;
    Ok(diagnostics)
}
