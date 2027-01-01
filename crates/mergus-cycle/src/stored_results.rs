//! The results that the store of a project holds (MG-REQ-0531): the tables of its intermediates and
//! of gold, each with its row of `mergus.stored`.
//!
//! [`StoredResults`] reads the rows for the plan, and gives the tables to the models that read them.
//! The store is attached only while it is read; the publication of a run writes it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use arrow::error::ArrowError;
use arrow::ipc::writer::FileWriter;
use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::{DuckLakeError, DuckLakeSession, IntermediateTables, StoredRow};
use mergus_contracts::Told;
use mergus_contracts::generated::mergus_plan_v1::StepAction;
use mergus_load::{
    CatalogSecrets, InputError, RAW, RawError, SqlCatalog, attach_kind, store_of,
    take_raw_snapshot, written,
};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{Database, DuckLakeAccess, FileSystem, Operation, Place, PortError, PortName};
use mergus_project::{Catalog, Configuration, PROD};

/// The folder of the stored tables read for the segments of a run, in its scratch directory.
const READ: &str = "stored";

/// The stored results of the store of a project.
pub struct StoredResults<'a> {
    database: &'a dyn Database,
    files: &'a dyn FileSystem,
    catalog: Catalog,
    store: SqlCatalog,
    /// The snapshot of the catalog [`StoredResults::stored`] read last: the tables it named are
    /// read as they were in it, whatever another run stored since.
    seen: Mutex<Option<i64>>,
}

/// What the store holds when a run starts: its results, and the tables that are not of Mergus.
#[derive(Clone, Debug, Default)]
pub struct Made {
    rows: Vec<StoredRow>,
    /// The names of the tables and views of a person, each with its schema, in lowercase.
    of_persons: BTreeSet<String>,
}

impl Made {
    /// The fingerprint of each stored result, by the name of its table, for
    /// [`mergus_plan::PlanRequest::stored`] (MG-REQ-0531.2).
    #[must_use]
    pub fn fingerprints(&self) -> BTreeMap<String, String> {
        let rows = self.rows.iter().filter(|row| row.has_table());
        rows.map(|row| (row.physical.clone(), row.fingerprint.clone()))
            .collect()
    }

    /// Whether a person has a table or a view named `name`, as DuckDB compares names (MG-REQ-0668).
    pub(crate) fn is_of_person(&self, name: &str) -> bool {
        self.of_persons.contains(&name.to_lowercase())
    }

    /// What the declaration of the table `physical` promised when it was made.
    pub(crate) fn shape_of(&self, physical: &str) -> Option<&str> {
        let row = self.rows.iter().find(|row| row.physical == physical)?;
        Some(&row.shape)
    }

    /// What the declaration of `model` promised when `environment` last stored it.
    pub(crate) fn last_shape(&self, model: &str, environment: &str) -> Option<&str> {
        let rows = self.rows.iter();
        let own = rows.filter(|row| row.model == model && row.environment == environment);
        Some(&own.max_by_key(|row| row.written_at)?.shape)
    }
}

impl<'a> StoredResults<'a> {
    /// The stored results of the project at `root` with `configuration`, whose store `database`
    /// attaches. Attaches nothing.
    ///
    /// # Errors
    ///
    /// - [`InputError::Secret`] when the secret of a catalog in PostgreSQL does not resolve;
    /// - [`InputError::Raw`] when its reference is malformed.
    pub fn open(
        (database, files): (&'a dyn Database, &'a dyn FileSystem),
        secrets: &CatalogSecrets<'_>,
        (root, configuration): (&Path, &Configuration),
    ) -> Result<Self, InputError> {
        Ok(Self {
            catalog: configuration.warehouse(root).catalog,
            store: store_of(configuration, root, secrets, files)?,
            database,
            files,
            seen: Mutex::new(None),
        })
    }

    /// What the store holds; nothing when raw was never written, and nothing of it is created.
    /// [`StoredResults::stored_files`] reads them as they are now.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be attached or read.
    pub fn stored(&self) -> Result<Made, StepFailure> {
        if !written(self.files, &self.catalog) {
            return Ok(Made::default());
        }
        // The snapshot is taken first, and the rows are those of it.
        let Some(snapshot) = take_raw_snapshot(self.database, self.store.clone())()? else {
            return Ok(Made::default());
        };
        *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = Some(snapshot);
        let made = |tables: IntermediateTables| {
            Ok(Made {
                rows: tables.rows()?,
                of_persons: tables
                    .of_persons()?
                    .iter()
                    .map(|it| it.to_lowercase())
                    .collect(),
            })
        };
        let found = self.attach(&read_at(Some(snapshot))).and_then(made);
        found.map_err(|error| self.failure(RAW, &error))
    }

    /// Reads into the run's `scratch` directory the stored table of each model of `wanted` that
    /// `plan` skips because of it (MG-REQ-0531.2), and returns each file by model. `stored` is
    /// what the plan was made from: the rows are those [`StoredResults::stored`] saw, although
    /// another run replaced the table since. Writes nothing in it.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be attached, or a table cannot be read.
    pub fn stored_files(
        &self,
        plan: &Plan,
        stored: &BTreeMap<String, String>,
        wanted: &BTreeSet<String>,
        scratch: &Path,
    ) -> Result<BTreeMap<String, PathBuf>, StepFailure> {
        let steps = plan.document().steps.iter();
        let found: Vec<_> = steps
            .filter(|step| step.action == StepAction::Skip && wanted.contains(&step.model))
            .filter_map(|step| Some((step, plan.table(&step.model)?)))
            .filter(|(step, table)| stored.get(table) == Some(&step.fingerprint))
            .collect();
        let mut files = BTreeMap::new();
        if found.is_empty() {
            return Ok(files);
        }
        let seen = *self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        let tables = self
            .attach(&read_at(seen))
            .map_err(|error| self.failure(RAW, &error))?;
        for (step, table) in found {
            let path = self
                .read(&tables, &table, &scratch.join(READ), &step.model)
                .map_err(|error| self.failure(&step.model, &error))?;
            files.insert(step.model.clone(), path);
        }
        Ok(files)
    }

    /// Reads into `scratch` the table that held the result of each model of `wanted` at the version
    /// `at` of the store, for a command in `environment`: its own, or that of `prod`
    /// (MG-REQ-0680.5). Returns each file by model, and the models that had none.
    ///
    /// # Errors
    ///
    /// Fails when the store cannot be attached, or a table cannot be read.
    pub(crate) fn files_at(
        &self,
        at: i64,
        environment: &str,
        wanted: &BTreeSet<String>,
        scratch: &Path,
    ) -> Result<(BTreeMap<String, PathBuf>, BTreeSet<String>), StepFailure> {
        let failed = |error: &RawError| self.failure(RAW, error);
        let tables = self
            .attach(&read_at(Some(at)))
            .map_err(|error| failed(&error))?;
        let rows = tables.rows().map_err(|error| failed(&error.into()))?;
        let (mut files, mut missing) = (BTreeMap::new(), BTreeSet::new());
        for model in wanted {
            // The name is that of the table published then; a row may be of an earlier definition.
            let named = environment == PROD
                && tables
                    .has_name(model)
                    .map_err(|error| failed(&error.into()))?;
            let table = match named {
                true => Some(model.as_str()),
                false => held_by(&rows, model, environment),
            };
            let Some(table) = table else {
                missing.insert(model.clone());
                continue;
            };
            let path = self
                .read(&tables, table, &scratch.join(READ), model)
                .map_err(|error| self.failure(model, &error))?;
            files.insert(model.clone(), path);
        }
        Ok((files, missing))
    }

    /// Reads `table` into `<directory>/<model>.arrow`, batch by batch.
    fn read(
        &self,
        tables: &IntermediateTables,
        table: &str,
        directory: &Path,
        model: &str,
    ) -> Result<PathBuf, RawError> {
        let files = self.files;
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

    /// The tables of the store, attached on a session of their own.
    fn attach(&self, access: &DuckLakeAccess) -> Result<IntermediateTables, RawError> {
        // DuckDB's text can hold the catalog's connection: only its kind is kept.
        let refused = |error: PortError| port(not_attached(&self.store.name, &error));
        let mut connection = self.database.connect_own().map_err(refused)?;
        connection
            .attach_ducklake(&self.store.catalog, access)
            .map_err(refused)?;
        let session = DuckLakeSession::on(connection, &self.store.catalog);
        Ok(IntermediateTables::on(session))
    }

    /// The failure `error` of `name`, naming the catalog by its file or secret reference.
    fn failure(&self, name: &str, error: &RawError) -> StepFailure {
        StepFailure {
            rule: None,
            name: name.to_owned(),
            code: error.code(),
            message: error.text(),
        }
    }
}

/// The table that `environment` wrote last for `model`, else the one that `prod` did.
fn held_by<'r>(rows: &'r [StoredRow], model: &str, environment: &str) -> Option<&'r str> {
    let last = |environment: &str| {
        rows.iter()
            .filter(|row| row.has_table())
            .filter(|row| row.model == model && row.environment == environment)
            .max_by_key(|row| row.written_at)
    };
    let row = last(environment).or_else(|| last(PROD))?;
    Some(row.physical.as_str())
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

/// The failure `error` of attaching the catalog `name`, of the same kind (MG-REQ-0153), without
/// DuckDB's text, which can hold the catalog's connection.
fn not_attached(name: &str, error: &PortError) -> PortError {
    let place = Place::new(PortName::Database, Operation::Attach, name);
    match error {
        PortError::OtherEncryption { encrypted, .. } => PortError::OtherEncryption {
            catalog: name.to_owned(),
            encrypted: *encrypted,
        },
        PortError::Contended { .. } => error.clone(),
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

#[cfg(test)]
mod tests {
    use mergus_adapter_ducklake::StoredRow;
    use mergus_ports::Timestamp;

    use super::Made;

    /// A published table is compared with what it promised itself, whatever was made of its model
    /// since.
    #[test]
    fn mg_req_0668_1_what_a_table_promised_is_told_by_its_own_name() {
        let row = |physical: &str, shape: &str, at: i128| StoredRow {
            physical: physical.to_owned(),
            model: "gold.sales".to_owned(),
            fingerprint: "print".to_owned(),
            environment: "prod".to_owned(),
            written_at: Timestamp::from_unix_nanos(at),
            shape: shape.to_owned(),
        };
        let made = Made {
            rows: vec![row("sales__1", "first", 1), row("sales__2", "second", 2)],
            ..Made::default()
        };
        assert_eq!(made.shape_of("sales__1"), Some("first"));
        assert_eq!(made.shape_of("sales__2"), Some("second"));
        assert_eq!(made.shape_of("sales__3"), None);
        assert_eq!(made.last_shape("gold.sales", "prod"), Some("second"));
        assert_eq!(made.last_shape("gold.sales", "dev"), None);
    }
}
