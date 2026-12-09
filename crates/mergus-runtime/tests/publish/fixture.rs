//! A gold adapter, publication checks and a file system that write every call to one shared
//! log, and the tables of a small publication.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};
use mergus_catalog::CatalogStore;
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_plan::GateError;
use mergus_ports::{FileLock, FileSystem, PortError, Timestamp};
use mergus_quality::Gate;
use mergus_runtime::{
    CancelToken, Documents, Integrity, Previous, PublicationChecks, PublishError, Published,
    Stage6, StepFailure, Verified,
};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};
use serde_json::json;

pub use super::tables::{entry, kept, written};

/// The gold location of the tests.
pub const GOLD: &str = "/gold";

/// The first publication time of the tests: 2026-11-29T12:00:00Z.
pub const START: i128 = 1_795_953_600_000_000_000;

/// One log shared by every fake, in the order of the calls.
#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    pub fn push(&self, entry: impl Into<String>) {
        self.0.lock().unwrap().push(entry.into());
    }

    pub fn entries(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// A gold adapter at level A that logs its calls and fails the call logged as `fail`.
pub struct Gold {
    pub log: Log,
    pub fail: Option<String>,
    pub version: u64,
    pub written: Vec<(String, WriteMode, usize)>,
    pub retention: Option<Retention>,
}

impl Gold {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            fail: None,
            version: 0,
            written: Vec::new(),
            retention: None,
        }
    }

    fn call(&self, entry: String) -> Result<(), AdapterError> {
        self.log.push(entry.clone());
        if self.fail.as_deref() == Some(entry.as_str()) {
            return Err(AdapterError::Storage(format!("`{entry}` failed").into()));
        }
        Ok(())
    }
}

impl StorageAdapter for Gold {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: true,
            exact_types: vec![DataType::Int64, DataType::Utf8],
            write_modes: vec![WriteMode::Replace],
        }
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        self.call(format!("write {table}"))?;
        let mut rows = 0;
        for batch in data {
            rows += batch?.num_rows();
        }
        self.written.push((table.to_owned(), mode, rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.call("commit".to_owned())?;
        self.version += 1;
        Ok(VersionRef::new(self.version.to_string()))
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        self.call(format!("pin {table}"))?;
        let recipe = json!({"format": "ducklake", "table": table, "version": version.as_str()});
        Ok(PinRecipe::new(canonical_json(&recipe)))
    }

    fn read_at(&self, table: &str, _version: &VersionRef) -> Result<BatchStream, AdapterError> {
        self.call(format!("read {table}"))?;
        Ok(stream(0))
    }

    fn expire(&mut self, retention: &Retention) -> Result<(), AdapterError> {
        self.call("expire".to_owned())?;
        self.retention = Some(retention.clone());
        Ok(())
    }
}

/// Publication checks that log their calls and fail the step `fail`, by its log entry.
pub struct Checks {
    pub log: Log,
    pub fail: Option<&'static str>,
    pub snapshot: Option<String>,
    /// The results step 1 gives.
    pub gate: Gate,
    /// The errors the schema gate of step 1 gives.
    pub schema: Vec<GateError>,
    /// The version step 3 was given, as `integrity <version>`.
    pub checked: Vec<String>,
    /// The `catalog_state` the documents step gives instead of an empty one.
    pub state: Option<serde_json::Value>,
    /// The results step 3 gives.
    pub integrity: Integrity,
    /// The step, by its log entry, that sets the token, as Ctrl-C during it.
    pub cancel: Option<(&'static str, CancelToken)>,
}

impl Checks {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            fail: None,
            snapshot: None,
            gate: Gate::default(),
            schema: Vec::new(),
            checked: Vec::new(),
            state: None,
            integrity: Integrity::default(),
            cancel: None,
        }
    }

    fn call(&self, entry: &'static str) -> Result<(), StepFailure> {
        self.log.push(entry);
        if let Some((step, token)) = &self.cancel
            && *step == entry
        {
            token.cancel();
        }
        if self.fail == Some(entry) {
            return Err(StepFailure {
                name: entry.to_owned(),
                // As a Menura command that fails (MG-REQ-0905.2).
                code: Some("MG-0207"),
                message: format!("`{entry}` failed"),
            });
        }
        Ok(())
    }
}

impl PublicationChecks for Checks {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        self.call("tests")?;
        Ok(self.gate.clone())
    }

    fn check_schema(&mut self) -> Result<Vec<GateError>, StepFailure> {
        self.call("schema")?;
        Ok(self.schema.clone())
    }

    fn check_integrity(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        self.checked.push(format!("integrity {}", version.as_str()));
        self.call("integrity")?;
        let (id, _, _) = super::documents::documents(version, None);
        Ok(Verified {
            integrity: self.integrity.clone(),
            schema_document_id: id,
            schema: None,
            model_hash: "sha256:00".to_owned(),
        })
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        _tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.call("documents")?;
        let (id, schema, state) = super::documents::documents(version, self.state.as_ref());
        let schema = (self.snapshot.as_deref() != Some(version.as_str())).then_some(schema);
        self.snapshot = Some(version.as_str().to_owned());
        Ok(Documents {
            schema_document_id: id.clone(),
            schema,
            state_document_id: id,
            state,
            model_hash: "sha256:00".to_owned(),
        })
    }
}

/// A file system that logs the files it creates or renames onto, as `file <path>` relative
/// to the catalog root, and fails a write whose path contains `fail`.
pub struct Files {
    pub inner: SimFileSystem,
    pub log: Log,
    pub fail: Mutex<Option<String>>,
    /// The lock file whose taking first deletes its record, as the run that wrote it does
    /// when it publishes.
    pub vanish: Mutex<Option<String>>,
}

impl Files {
    pub fn new(log: &Log) -> Self {
        Self {
            inner: SimFileSystem::new(),
            log: log.clone(),
            fail: Mutex::new(None),
            vanish: Mutex::new(None),
        }
    }

    pub fn fail_on(&self, part: &str) {
        *self.fail.lock().unwrap() = Some(part.to_owned());
    }

    /// Logs the write of `path` when it fails as asked or `write` succeeds: a write refused
    /// because the file exists is not logged.
    fn written(
        &self,
        path: &Path,
        write: impl FnOnce() -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let shown = slashed(path);
        let entry = format!("file {}", shown.trim_start_matches("gold/catalog/"));
        if let Some(part) = self.fail.lock().unwrap().as_deref()
            && shown.contains(part)
        {
            self.log.push(entry);
            return Err(PortError::Failed(format!("`{shown}` failed")));
        }
        write()?;
        self.log.push(entry);
        Ok(())
    }
}

/// The components of `path` after its root, separated by `/` whatever the platform.
fn slashed(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

impl FileSystem for Files {
    fn read(&self, path: &Path) -> Result<Vec<u8>, PortError> {
        self.inner.read(path)
    }

    fn write(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.inner.write(path, contents)
    }

    fn write_new(&self, path: &Path, contents: &[u8]) -> Result<(), PortError> {
        self.written(path, || self.inner.write_new(path, contents))
    }

    fn lock(&self, path: &Path) -> Result<Option<FileLock>, PortError> {
        if let Some(part) = self.vanish.lock().unwrap().as_deref()
            && slashed(path).ends_with(part)
        {
            self.inner
                .remove_file(&path.with_extension("json"))
                .unwrap();
        }
        self.inner.lock(path)
    }

    fn remove_file(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_file(path)
    }

    fn remove_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.remove_dir_all(path)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), PortError> {
        self.written(to, || self.inner.rename(from, to))
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), PortError> {
        self.inner.create_dir_all(path)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<PathBuf>, PortError> {
        self.inner.list_dir(path)
    }

    fn exists(&self, path: &Path) -> Result<bool, PortError> {
        self.inner.exists(path)
    }
}

/// A clock at `START`, moved forward by the tests.
pub fn clock() -> SimClock {
    SimClock::new(1, Timestamp::from_unix_nanos(START), ClockFaults::default())
}

/// A stream of one `BIGINT` column with `rows` rows.
pub fn stream(rows: i64) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, false)]));
    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![Arc::new(Int64Array::from_iter_values(0..rows))],
    )
    .unwrap();
    Box::new(RecordBatchIterator::new(vec![Ok(batch)], schema))
}

/// Level A for every model of `names`.
pub fn levels(names: &[&str]) -> BTreeMap<String, TableLevel> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), TableLevel::A))
        .collect()
}

/// No model has an upstream model.
pub static NO_LINEAGE: BTreeMap<String, Vec<String>> = BTreeMap::new();

/// The publication of `prod` by the run `run_id` into `catalog`, with a 7-day window, no
/// `strict_integrity` and no lineage.
pub fn stage<'a>(
    catalog: &'a CatalogStore<'a>,
    levels: &'a BTreeMap<String, TableLevel>,
    clock: &'a SimClock,
    random: &'a SimRandom,
) -> Stage6<'a> {
    Stage6 {
        catalog,
        environment: "prod",
        levels,
        run_id: "0af7651916cd43dd8448eb211c80319c",
        mergus_version: "0.5.0",
        rollback_window: Duration::from_secs(7 * 86_400),
        clock,
        random,
        strict_integrity: false,
        lineage: &NO_LINEAGE,
        location: GOLD,
        // Each publication reads the pointer once, before step 1 (MG-REQ-0905.5).
        previous: Box::leak(Box::new(Previous::read(catalog, "prod").unwrap())).as_ref(),
        cancel: Box::leak(Box::new(CancelToken::new())),
        witness: None,
    }
}

/// The publication that `publish` gives, which the tests do not cancel.
pub fn done(result: Result<Option<Published>, PublishError>) -> Result<Published, PublishError> {
    result.map(|published| published.expect("the publication was not cancelled"))
}

/// The catalog under the gold location of `files`.
pub fn catalog(files: &dyn FileSystem) -> CatalogStore<'_> {
    CatalogStore::local(files, Path::new(GOLD))
}
