//! A gold adapter, publication checks and a file system that write every call to one shared
//! log, and the tables of a small publication.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator, RecordBatchReader};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};
use mergus_adapter_ducklake::{Beside, DuckLakeError, Left, StoredRow};
use mergus_catalog::{CatalogStore, DocumentId};
use mergus_contracts::generated::mergus_manifest_v1::{Table, TableLevel};
use mergus_contracts::{Text, canonical_json};
use mergus_plan::{GateError, StepFailure};
use mergus_ports::{CancelToken, FileSystem, Timestamp};
use mergus_publish::{
    Documents, Integrity, OmitCause, Previous, PublicationChecks, PublicationStore, PublishError,
    Published, Stage6, SummaryPlan, SummaryRows, Verified,
};
use mergus_quality::Gate;
use mergus_sim::{ClockFaults, SimClock, SimRandom};
use serde_json::json;

pub use super::files::Files;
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

/// What the commits of a store left beside its tables.
#[derive(Default)]
pub struct Besides {
    /// What the next commit leaves.
    next: Beside,
    /// The last publication of each environment.
    left: BTreeMap<String, Left>,
    /// The rows of `mergus.stored`, by table.
    pub stored: BTreeMap<String, StoredRow>,
    /// The physical tables `prod` wrote since the run planned: their data changed
    /// (MG-REQ-1209.1).
    pub moved: Vec<String>,
}

impl Besides {
    pub fn set(&mut self, beside: Beside) {
        self.next = beside;
    }

    /// Refuses the commit of a publication that another one came before, as the store does.
    pub fn check(&self) -> Result<(), AdapterError> {
        let after = self.next.publication.iter();
        let taken = after.filter(|publication| {
            let held = self.left.get(&publication.environment);
            held.map(|held| held.manifest_id.clone()) != publication.after
        });
        match taken.count() {
            0 => Ok(()),
            _ => Err(DuckLakeError::Overtaken.into()),
        }
    }

    /// Leaves what was set in the commit of `version`.
    pub fn commit(&mut self, version: &VersionRef) {
        let beside = std::mem::take(&mut self.next);
        let rows = beside.stored.into_iter();
        self.stored
            .extend(rows.map(|row| (row.physical.clone(), row)));
        if let Some(publication) = beside.publication {
            let left = Left {
                manifest_id: publication.manifest_id,
                document: publication.document,
                version: version.clone(),
            };
            self.left.insert(publication.environment, left);
        }
    }

    pub fn left(&self, environment: &str) -> Option<Left> {
        self.left.get(environment).cloned()
    }

    pub fn fingerprints(&self) -> BTreeMap<String, String> {
        let rows = self.stored.values();
        rows.map(|row| (row.physical.clone(), row.fingerprint.clone()))
            .collect()
    }

    pub fn withdraw(&mut self, environment: &str, manifest_id: &str) {
        self.left
            .retain(|of, left| of != environment || left.manifest_id != manifest_id);
    }
}

/// A gold adapter at level A that logs its calls and fails the call logged as `fail`.
pub struct Gold {
    pub log: Log,
    pub fail: Option<String>,
    pub version: u64,
    pub written: Vec<(String, WriteMode, usize)>,
    pub retention: Option<Retention>,
    pub besides: Besides,
    /// Another publication that commits just before this one does.
    pub first: Option<Beside>,
}

impl Gold {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            fail: None,
            version: 0,
            written: Vec::new(),
            retention: None,
            besides: Besides::default(),
            first: None,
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
        if let Some(first) = self.first.take() {
            let mine = std::mem::replace(&mut self.besides.next, first);
            self.besides.commit(&VersionRef::new("0"));
            self.besides.set(mine);
        }
        self.besides.check()?;
        self.version += 1;
        let version = VersionRef::new(self.version.to_string());
        self.besides.commit(&version);
        Ok(version)
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.call("discard".to_owned())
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

impl PublicationStore for Gold {
    fn beside(&mut self, beside: Beside) {
        self.besides.set(beside);
    }

    fn left(&self, environment: &str) -> Result<Option<Left>, AdapterError> {
        Ok(self.besides.left(environment))
    }

    fn stored(&self) -> Result<BTreeMap<String, String>, AdapterError> {
        Ok(self.besides.fingerprints())
    }

    fn withdraw(&mut self, environment: &str, manifest_id: &str) -> Result<(), AdapterError> {
        self.log.push(format!("withdraw {environment}"));
        self.besides.withdraw(environment, manifest_id);
        Ok(())
    }

    fn unchanged_since(
        &self,
        physical: &str,
        since: &VersionRef,
        version: &VersionRef,
    ) -> Result<bool, AdapterError> {
        let (since, at) = (since.as_str(), version.as_str());
        self.log.push(format!("unchanged {physical} {since} {at}"));
        Ok(!self.besides.moved.iter().any(|moved| moved == physical))
    }
}

/// Publication checks that log their calls and fail the step `fail`, by its log entry.
pub struct Checks {
    pub log: Log,
    pub fail: Option<&'static str>,
    /// The `catalog_schema` published before, when it says what this one would.
    pub schema_kept: Option<DocumentId>,
    /// The results step 1 gives.
    pub gate: Gate,
    /// The errors the schema gate of step 1 gives.
    pub schema: Vec<GateError>,
    /// The version step 3 was given, as [`shown`].
    pub checked: Vec<String>,
    /// The `catalog_state` the documents step gives instead of an empty one.
    pub state: Option<serde_json::Value>,
    /// The results step 3 gives.
    pub integrity: Integrity,
    /// The step, by its log entry, that sets the token, as Ctrl-C during it.
    pub cancel: Option<(&'static str, CancelToken)>,
    /// The summaries step 4 plans, or why planning fails.
    pub summaries: Result<Vec<SummaryPlan>, StepFailure>,
    /// Why the build of a summary does not complete; `None` when it does.
    pub build_omitted: Option<OmitCause>,
    /// What the check of a summary gives: its number of returned rows.
    pub summary_check: Result<i64, OmitCause>,
    /// The tables written that step 4 was given, and each summary call with its version, as
    /// [`shown`].
    pub summary_calls: Vec<String>,
}

impl Checks {
    pub fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            fail: None,
            schema_kept: None,
            gate: Gate::default(),
            schema: Vec::new(),
            checked: Vec::new(),
            state: None,
            integrity: Integrity::default(),
            cancel: None,
            summaries: Ok(Vec::new()),
            build_omitted: None,
            summary_check: Ok(0),
            summary_calls: Vec::new(),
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
                rule: None,
                name: entry.to_owned(),
                // As a Menura command that fails (MG-REQ-0905.2).
                code: Some("MG-0207"),
                message: Text::verbatim(format!("`{entry}` failed")),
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

    fn describe(&mut self, version: &VersionRef) -> Result<Verified, StepFailure> {
        self.call("describe")?;
        let (id, _, _) = super::documents::documents(version, None);
        Ok(Verified {
            integrity: Integrity::default(),
            schema_document_id: id,
            schema: None,
            model_hash: Some("sha256:00".to_owned()),
            checks: Vec::new(),
            summaries: mergus_publish::Summaries::default(),
        })
    }

    fn check_integrity(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
    ) -> Result<Integrity, StepFailure> {
        self.checked.push(shown(version).to_owned());
        self.call("integrity")?;
        Ok(self.integrity.clone())
    }

    fn plan_summaries(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        written: &std::collections::BTreeSet<String>,
    ) -> Result<Vec<SummaryPlan>, StepFailure> {
        let written: Vec<&str> = written.iter().map(String::as_str).collect();
        let call = format!("plan {} {}", shown(version), written.join(","));
        self.summary_calls.push(call);
        self.summaries.clone()
    }

    fn build_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<SummaryRows, OmitCause>, StepFailure> {
        self.log.push(format!("build {}", plan.name));
        let call = format!("build {} {}", plan.name, shown(version));
        self.summary_calls.push(call);
        if let Some(cause) = &self.build_omitted {
            return Ok(Err(cause.clone()));
        }
        let rows = stream(if plan.range.is_some() { 2 } else { 0 });
        let schema = rows.schema();
        let batches = rows.map(Result::unwrap).collect();
        Ok(Ok(SummaryRows { schema, batches }))
    }

    fn check_summary(
        &mut self,
        version: &VersionRef,
        plan: &SummaryPlan,
    ) -> Result<Result<i64, OmitCause>, StepFailure> {
        self.log.push(format!("check {}", plan.name));
        let call = format!("check {} {}", plan.name, shown(version));
        self.summary_calls.push(call);
        Ok(self.summary_check.clone())
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        _verified: &Verified,
        _tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.call("documents")?;
        let (id, schema, state) = super::documents::documents(version, self.state.as_ref());
        let kept = self.schema_kept.clone();
        Ok(Documents {
            schema: kept.is_none().then_some(schema),
            schema_document_id: kept.unwrap_or_else(|| id.clone()),
            state_document_id: id,
            state,
            model_hash: Some("sha256:00".to_owned()),
        })
    }
}

/// `next` for the version that the commit of the publication will make, and otherwise `version`.
pub fn shown(version: &VersionRef) -> &str {
    if version.is_next() {
        "next"
    } else {
        version.as_str()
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
        names: true,
        location: GOLD,
        // Each publication reads the pointer once, before step 1 (MG-REQ-0905.5).
        previous: Box::leak(Box::new(Previous::read(catalog, "prod").unwrap())).as_ref(),
        cancel: Box::leak(Box::new(CancelToken::new())),
        witness: None,
        copied: std::collections::BTreeSet::new(),
        data_paths: std::collections::BTreeMap::new(),
        reused: std::collections::BTreeSet::new(),
        base_manifest_id: None,
        source_commit: None,
        lease: None,
        replaces_others: true,
        breaches: Box::leak(Box::default()),
        older: Box::leak(Box::default()),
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
