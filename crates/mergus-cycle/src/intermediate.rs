// size: the one store of the intermediates: opened, read for a plan and its steps, and written
//! Stored intermediates (MG-REQ-0526): an intermediate model with `materialize = true` is
//! stored in the schema `intermediate` of the raw catalog, encrypted as raw is.
//!
//! [`Intermediates`] reads the rows of `intermediate.mergus_stored` for the plan, gives the
//! stored tables to the models that read them, and wraps the works of a run so that each such
//! model a step computes is stored before its step ends. The catalog is attached only while it
//! is read or written, and never written while a segment runs: a segment attaches it too, and a
//! catalog file cannot be written while another session reads it on every platform.

use mergus_contracts::{Told, text};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use arrow::array::RecordBatchReader;
use arrow::error::ArrowError;
use arrow::ipc::reader::FileReader;
use arrow::ipc::writer::FileWriter;
use mergus_adapter::{AdapterError, BatchStream};
use mergus_adapter_ducklake::{
    DuckLakeError, DuckLakeSession, IntermediateTables, StoredRow, Zone, ZoneStorage, zone_storage,
};
use mergus_contracts::generated::mergus_plan_v1::{Step, StepAction};
use mergus_load::{
    CatalogSecrets, InputError, RAW_ALIAS, RawError, SqlCatalog, attach_kind, catalog_connection,
    create_catalog_directory, raw_catalog, take_raw_snapshot, written,
};
use mergus_plan::{Plan, StepFailure, Storage, StoredTable, physical_name};
use mergus_ports::{
    Clock, Database, DatabaseLocation, DuckLakeAccess, FileSystem, Operation, Place, PortError,
    PortName,
};
use mergus_project::{Configuration, PROD};
use mergus_security::ExposeSecret;

use crate::{ModelWork, StepContext};

/// The folder of the stored tables read for the segments of a run, in its scratch directory.
const READ: &str = "stored";

/// The access that writes the catalog.
const WRITE: DuckLakeAccess = DuckLakeAccess {
    read_only: false,
    snapshot: None,
};

/// What [`Intermediates::open`] reads and writes through.
#[derive(Clone, Copy)]
pub struct IntermediatePorts<'a> {
    /// The DuckDB that attaches the raw catalog.
    pub database: &'a dyn Database,
    /// The project's files.
    pub files: &'a dyn FileSystem,
    /// The wall clock: `written_at` and `used_at`.
    pub clock: &'a dyn Clock,
}

/// The stored intermediates of the raw store of a project, seen from one environment.
pub struct Intermediates<'a> {
    ports: IntermediatePorts<'a>,
    root: PathBuf,
    zone: ZoneStorage,
    raw: SqlCatalog,
    environment: String,
    /// The snapshot of the catalog [`Intermediates::stored`] read last: the tables it named are
    /// read as they were in it, whatever another run stored since.
    seen: Mutex<Option<i64>>,
    /// Held shared by each running segment, and alone by each write of the catalog.
    gate: RwLock<()>,
}

impl<'a> Intermediates<'a> {
    /// The stored intermediates of the project at `root` with `configuration`, for a run in
    /// `environment`; `None` when it declares no raw store. Attaches nothing.
    ///
    /// # Errors
    ///
    /// - [`InputError::Secret`] when the secret of a `cloud` catalog does not resolve;
    /// - [`InputError::Raw`] when the raw catalog cannot be used.
    pub fn open(
        ports: IntermediatePorts<'a>,
        secrets: &CatalogSecrets<'_>,
        (root, configuration): (&Path, &Configuration),
        environment: &str,
    ) -> Result<Option<Self>, InputError> {
        let zones = zone_storage(configuration);
        let Some(zone) = zones.into_iter().find(|zone| zone.zone == Zone::Raw) else {
            return Ok(None);
        };
        let secret = catalog_connection(&zone, secrets, ports.files, root)?;
        let value = secret.as_ref().map(ExposeSecret::expose_secret);
        let raw = SqlCatalog {
            catalog: raw_catalog(ports.files, &zone, root, value).map_err(InputError::Raw)?,
            name: zone.catalog.name().to_owned(),
        };
        Ok(Some(Self {
            ports,
            root: root.to_path_buf(),
            zone,
            raw,
            environment: environment.to_owned(),
            seen: Mutex::new(None),
            gate: RwLock::new(()),
        }))
    }

    /// The stored tables of the raw store, by name, for [`mergus_plan::PlanRequest::stored`]
    /// (MG-REQ-0526.3); none when raw was never written, and nothing of it is created.
    /// [`Intermediates::stored_files`] reads them as they are now.
    ///
    /// # Errors
    ///
    /// Fails when the raw catalog cannot be attached or read.
    pub fn stored(&self) -> Result<BTreeMap<String, StoredTable>, StepFailure> {
        if !written(self.ports.files, &self.root, &self.zone.catalog) {
            return Ok(BTreeMap::new());
        }
        // The snapshot is taken first, and the rows are those of it.
        let Some(snapshot) = take_raw_snapshot(self.ports.database, self.raw.clone())()? else {
            return Ok(BTreeMap::new());
        };
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(snapshot);
        let rows = self
            .attach(&read_at(Some(snapshot)))
            .and_then(|tables| Ok(tables.rows()?))
            .map_err(|error| self.failure(RAW_ALIAS, &error))?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let table = StoredTable {
                    kept: !self.replaces(&row.environment),
                    fingerprint: row.fingerprint,
                };
                (row.physical, table)
            })
            .collect())
    }

    /// Marks as used now each stored table whose fingerprint made `plan` skip its model
    /// (MG-REQ-0526.3). `stored` is what the plan was made from.
    ///
    /// # Errors
    ///
    /// Fails when the raw catalog cannot be written.
    pub fn mark_used(
        &self,
        plan: &Plan,
        stored: &BTreeMap<String, StoredTable>,
    ) -> Result<(), StepFailure> {
        let names: Vec<String> = current(plan, stored).map(|(_, table)| table).collect();
        if names.is_empty() {
            return Ok(());
        }
        self.attach(&WRITE)
            .and_then(|tables| Ok(tables.used(&names, self.ports.clock.now())?))
            .map_err(|error| self.failure(RAW_ALIAS, &error))
    }

    /// Reads into the run's `scratch` directory the stored table of each model of `wanted` that
    /// `plan` skips because of it (MG-REQ-0526.3), and returns each file by model. `stored` is
    /// what the plan was made from: the rows are those [`Intermediates::stored`] saw, although
    /// another run replaced the table since. Writes nothing in the raw store.
    ///
    /// # Errors
    ///
    /// Fails when the raw catalog cannot be attached, or a table cannot be read.
    pub fn stored_files(
        &self,
        plan: &Plan,
        stored: &BTreeMap<String, StoredTable>,
        wanted: &BTreeSet<String>,
        scratch: &Path,
    ) -> Result<BTreeMap<String, PathBuf>, StepFailure> {
        let found: Vec<(&Step, String)> = current(plan, stored)
            .filter(|(step, _)| wanted.contains(&step.model))
            .collect();
        let mut files = BTreeMap::new();
        if found.is_empty() {
            return Ok(files);
        }
        let seen = *self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let tables = self
            .attach(&read_at(seen))
            .map_err(|error| self.failure(RAW_ALIAS, &error))?;
        for (step, table) in found {
            let path = self
                .read(&tables, &table, &scratch.join(READ), &step.model)
                .map_err(|error| self.failure(&step.model, &error))?;
            files.insert(step.model.clone(), path);
        }
        Ok(files)
    }

    /// `models`, the works of the models of `plan`, such that each intermediate with
    /// `materialize = true` is stored once it passed its tests, its step failing when it cannot be
    /// (MG-REQ-0526.7), and no work runs while the catalog is written.
    #[must_use]
    pub fn storing<'w>(
        self,
        plan: &Plan,
        models: BTreeMap<String, Box<dyn ModelWork + 'w>>,
    ) -> BTreeMap<String, Box<dyn ModelWork + 'w>>
    where
        'a: 'w,
    {
        let mut targets: BTreeMap<String, Target> = materialized(plan)
            .map(|(step, table)| {
                let target = Target {
                    table,
                    fingerprint: step.fingerprint.clone(),
                };
                (step.model.clone(), target)
            })
            .collect();
        let store = Arc::new(self);
        models
            .into_iter()
            .map(|(model, work)| {
                let storing = Storing {
                    work,
                    target: targets.remove(&model),
                    store: Arc::clone(&store),
                };
                (model, Box::new(storing) as Box<dyn ModelWork + 'w>)
            })
            .collect()
    }

    /// Whether this environment replaces a table that `owner` wrote: `prod` any, another one
    /// only its own (MG-REQ-0526.4).
    fn replaces(&self, owner: &str) -> bool {
        self.environment == PROD || self.environment == owner
    }

    /// Stores the rows of the Arrow IPC file `result` of `model` in `target`, its row written
    /// in the same transaction; or nothing when another environment owns the table
    /// (MG-REQ-0526.2, MG-REQ-0526.4).
    fn store(&self, context: &StepContext<'_>, target: &Target) -> Result<(), RawError> {
        let rows = ipc(self.ports.files, context.output)?;
        create_catalog_directory(&self.zone, self.ports.files, &self.root).map_err(port)?;
        let attach = |database: &dyn Database| self.attach_on(database, &WRITE);
        let tables = context.on(self.ports.database, attach)?;
        tables.interrupt_on(context.cancel);
        let now = self.ports.clock.now();
        let row = StoredRow {
            physical: target.table.clone(),
            model: context.model.to_owned(),
            fingerprint: target.fingerprint.clone(),
            environment: self.environment.clone(),
            written_at: now,
            used_at: now,
        };
        tables.replace(&row, &|owner| self.replaces(owner), rows)?;
        Ok(())
    }

    /// Reads `table` into `<directory>/<model>.arrow`, batch by batch.
    fn read(
        &self,
        tables: &IntermediateTables,
        table: &str,
        directory: &Path,
        model: &str,
    ) -> Result<PathBuf, RawError> {
        let files = self.ports.files;
        files.create_dir_all(directory).map_err(port)?;
        let path = directory.join(format!("{model}.arrow"));
        let failed = |error: ArrowError| place(Operation::Write, &path).encoding(&error);
        let mut target = Some(files.create(&path).map_err(port)?);
        let mut writer = None;
        let schema = tables.read(table, &mut |batch| {
            if let Some(target) = target.take() {
                writer = Some(FileWriter::try_new(target, &batch.schema()).map_err(failed)?);
            }
            match &mut writer {
                Some(writer) => writer.write(&batch).map_err(failed),
                None => Ok(()),
            }
        })?;
        // A table of no row gives no batch, and its readers still need its columns.
        if let Some(target) = target {
            writer = Some(FileWriter::try_new(target, &schema).map_err(|e| port(failed(e)))?);
        }
        if let Some(mut writer) = writer {
            writer.finish().map_err(|error| port(failed(error)))?;
        }
        Ok(path)
    }

    /// The tables of the raw catalog, attached encrypted on a session of their own.
    fn attach(&self, access: &DuckLakeAccess) -> Result<IntermediateTables, RawError> {
        self.attach_on(self.ports.database, access)
    }

    /// [`Intermediates::attach`], the session opened on `database`.
    fn attach_on(
        &self,
        database: &dyn Database,
        access: &DuckLakeAccess,
    ) -> Result<IntermediateTables, RawError> {
        // DuckDB's text can hold the catalog's connection: only its kind is kept.
        let refused = |error: PortError| match error {
            PortError::UnencryptedCatalog { .. } => RawError::UnencryptedCatalog {
                zone: Zone::Raw,
                catalog: self.raw.name.clone(),
            },
            other => port(not_attached(&self.raw.name, &other)),
        };
        let mut connection = database
            .connect(&DatabaseLocation::InMemory)
            .map_err(refused)?;
        connection
            .attach_ducklake_encrypted(&self.raw.catalog, access)
            .map_err(refused)?;
        let session = DuckLakeSession::on(connection, &self.raw.catalog.alias);
        Ok(IntermediateTables::on(session))
    }

    /// The failure `error` of `name`, naming the catalog by its file or secret reference.
    fn failure(&self, name: &str, error: &RawError) -> StepFailure {
        StepFailure {
            name: name.to_owned(),
            code: error.code(),
            message: self.raw.redact(&error.text()),
        }
    }
}

/// Where the result of a model is stored, and the fingerprint its row takes.
struct Target {
    table: String,
    fingerprint: String,
}

/// The work of a model, whose result is stored in `target` when it has one.
struct Storing<'w, 'a> {
    work: Box<dyn ModelWork + 'w>,
    target: Option<Target>,
    store: Arc<Intermediates<'a>>,
}

impl ModelWork for Storing<'_, '_> {
    fn run(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let gate = &self.store.gate;
        let _running = gate.read().unwrap_or_else(PoisonError::into_inner);
        self.work.run(context)
    }

    fn keep(&self, context: &StepContext<'_>) -> Result<(), StepFailure> {
        let Some(target) = &self.target else {
            return Ok(());
        };
        let gate = &self.store.gate;
        let _writing = gate.write().unwrap_or_else(PoisonError::into_inner);
        self.store.store(context, target).map_err(|error| {
            let mut failure = self.store.failure(context.model, &error);
            failure.message = text!(
                "cycle-not-stored",
                table = &target.table,
                message = &failure.message
            );
            failure
        })
    }
}

/// The steps of `plan` whose results are stored intermediates, each with its table.
fn materialized(plan: &Plan) -> impl Iterator<Item = (&Step, String)> {
    plan.document().steps.iter().filter_map(|step| {
        let stored = plan.storage(&step.model) == Some(Storage::Internal);
        let definition = plan.definition(&step.model).filter(|_| stored)?;
        Some((step, physical_name(&step.model, definition)))
    })
}

/// The skipped steps of `plan` whose stored table in `stored` has their fingerprint, each with
/// its table.
fn current<'p>(
    plan: &'p Plan,
    stored: &'p BTreeMap<String, StoredTable>,
) -> impl Iterator<Item = (&'p Step, String)> {
    materialized(plan).filter(|(step, table)| {
        let row = stored.get(table);
        step.action == StepAction::Skip
            && row.is_some_and(|row| row.fingerprint == step.fingerprint)
    })
}

/// The first model a step of `plan` computes that is stored in the raw store.
#[must_use]
pub fn first_stored(plan: &Plan) -> Option<String> {
    materialized(plan)
        .find(|(step, _)| step.action == StepAction::Compute)
        .map(|(step, _)| step.model.clone())
}

/// The models and raw tables the computed steps of `plan` read, whose rows are needed.
#[must_use]
pub fn needed_results(plan: &Plan) -> BTreeSet<String> {
    plan.document()
        .steps
        .iter()
        .filter(|step| step.action == StepAction::Compute)
        .flat_map(|step| step.inputs.iter().cloned())
        .collect()
}

/// The rows of the Arrow IPC file `path`.
fn ipc(files: &dyn FileSystem, path: &Path) -> Result<BatchStream, RawError> {
    let file = files.open(path).map_err(port)?;
    let reader = FileReader::try_new(file, None)
        .map_err(|error| port(place(Operation::Read, path).decoding(&error)))?;
    let rows: Box<dyn RecordBatchReader + Send> = Box::new(reader);
    Ok(rows)
}

/// The failure `error` of attaching the catalog `name`, of the same kind (MG-REQ-0153), without
/// DuckDB's text, which can hold the catalog's connection.
fn not_attached(name: &str, error: &PortError) -> PortError {
    let place = Place::new(PortName::Database, Operation::Attach, name);
    match error {
        PortError::NotFound(_) => PortError::NotFound(place),
        PortError::AccessDenied(_) => PortError::AccessDenied(place.because("")),
        PortError::StorageFull(_) => PortError::StorageFull(place.because("")),
        PortError::Unreachable(_) => PortError::Unreachable(place.because("")),
        PortError::Undecodable(_) => PortError::Undecodable(place.because("")),
        PortError::TimedOut { after, .. } => PortError::TimedOut {
            place,
            after: *after,
        },
        other => place.failed(attach_kind(other)),
    }
}

/// The place of `operation` on the file `path`.
fn place(operation: Operation, path: &Path) -> Place {
    Place::new(PortName::FileSystem, operation, path.display().to_string())
}

/// The access that reads the catalog at `snapshot`, or as it is now.
fn read_at(snapshot: Option<i64>) -> DuckLakeAccess {
    DuckLakeAccess {
        read_only: true,
        snapshot,
    }
}

/// The storage failure of a port.
fn port(error: PortError) -> RawError {
    RawError::Storage(AdapterError::from(DuckLakeError::Port(error)))
}
