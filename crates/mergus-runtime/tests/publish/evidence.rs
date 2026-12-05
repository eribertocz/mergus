//! MG-REQ-0903, MG-REQ-0912: a published `catalog_state` never describes data other than
//! what the executor reads. Entries Mergus cannot vouch for are withdrawn: those at a version
//! the manifest does not read, and those of an A-ext table whose pinned version is gone.

use std::collections::{BTreeMap, BTreeSet};

use mergus_adapter::VersionRef;
use mergus_catalog::{
    CatalogStore, CheckState, DocumentId, DocumentKind, EngineVersion, ManifestId, SchemaColumn,
    SchemaRelation, add_checks, catalog_schema, catalog_state,
};
use mergus_contracts::generated::mergus_events_v1::MergusEventsSeverity;
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table, TableLevel};
use mergus_quality::Gate;
use mergus_runtime::{
    Documents, GoldTable, Integrity, PublicationChecks, PublishError, Published, StepFailure,
    publish,
};
use mergus_sim::SimRandom;
use serde_json::{Value, json};

use super::fixture::{Files, Gold, Log, catalog, clock, stage, written};

/// The origin of every catalog document of these tests.
const ORIGIN: &str = "ducklake:prod";

/// Publication checks that build real catalog documents of the tables `a` and `b`, with one
/// passing `key_uniqueness` check per table, and log what stage 6 asks of them.
struct Evidence {
    log: Log,
    /// The A-ext tables whose pinned version no longer exists.
    missing: BTreeSet<String>,
    /// A table whose relation and check the documents give at a version no manifest reads.
    stale: Option<String>,
}

impl Evidence {
    fn new(log: &Log) -> Self {
        Self {
            log: log.clone(),
            missing: BTreeSet::new(),
            stale: None,
        }
    }
}

fn id(snapshot: &str) -> DocumentId {
    DocumentId {
        origin: ORIGIN.to_owned(),
        snapshot: snapshot.to_owned(),
    }
}

fn schema(id: &DocumentId) -> Value {
    let relation = |name: &str| SchemaRelation {
        source: name.to_owned(),
        columns: vec![SchemaColumn {
            name: "id".to_owned(),
            storage_type: "BIGINT".to_owned(),
        }],
        not_null: BTreeSet::new(),
    };
    let engine = EngineVersion {
        name: "duckdb".to_owned(),
        version: "1.4.2".to_owned(),
    };
    catalog_schema(id, &engine, &[relation("a"), relation("b")]).document
}

/// The `catalog_state` `id` of `tables`, with one check per table.
fn state(id: &DocumentId, schema_id: &DocumentId, tables: &[Table]) -> Value {
    let mut state = catalog_state(id, schema_id, tables, &BTreeMap::new()).unwrap();
    let sources: Vec<Vec<String>> = tables.iter().map(|t| vec![t.name.clone()]).collect();
    let hash: String = std::iter::repeat_n('1', 64).collect();
    let checks: Vec<CheckState<'_>> = tables
        .iter()
        .zip(&sources)
        .map(|(table, sources)| CheckState {
            target: &table.name,
            check: "key_uniqueness",
            definition_hash: &hash,
            passed: true,
            sources,
        })
        .collect();
    add_checks(&mut state, id, tables, &checks).unwrap();
    state
}

/// Moves every version of `name` in `state` to snapshot `0`, which no manifest reads.
fn make_stale(state: &mut Value, name: &str) {
    let relations = state["relations"].as_array_mut().unwrap();
    for relation in relations.iter_mut().filter(|r| r["source"] == name) {
        relation["version"]["snapshot"] = json!("0");
    }
    for check in state["checks"].as_array_mut().unwrap() {
        for verified in check["verified"].as_array_mut().unwrap() {
            if verified["source"] == name {
                verified["version"]["snapshot"] = json!("0");
            }
        }
    }
}

impl PublicationChecks for Evidence {
    fn run_tests(&mut self) -> Result<Gate, StepFailure> {
        self.log.push("tests");
        Ok(Gate::default())
    }

    fn check_schema(&mut self) -> Result<Vec<mergus_plan::GateError>, StepFailure> {
        Ok(Vec::new())
    }

    fn check_integrity(&mut self, _version: &VersionRef) -> Result<Integrity, StepFailure> {
        self.log.push("integrity");
        Ok(Integrity::default())
    }

    fn build_summaries(&mut self, _version: &VersionRef) -> Result<(), StepFailure> {
        self.log.push("summaries");
        Ok(())
    }

    fn version_exists(&mut self, table: &Table) -> Result<bool, StepFailure> {
        let version = table.data_version.clone().unwrap_or_default();
        self.log.push(format!("exists {} {version}", table.name));
        Ok(!self.missing.contains(&table.name))
    }

    fn documents(
        &mut self,
        version: &VersionRef,
        tables: &[Table],
    ) -> Result<Documents, StepFailure> {
        self.log.push("documents");
        let id = id(version.as_str());
        let mut state = state(&id, &id, tables);
        if let Some(name) = &self.stale {
            make_stale(&mut state, name);
        }
        Ok(Documents {
            schema_document_id: id.clone(),
            schema: Some(schema(&id).to_string().into_bytes()),
            state_document_id: id,
            state: state.to_string().into_bytes(),
            model_hash: "sha256:00".to_owned(),
        })
    }
}

/// A world of the tables `a` and `b` at `levels`.
struct World {
    log: Log,
    files: Files,
    gold: Gold,
    checks: Evidence,
    levels: BTreeMap<String, TableLevel>,
    seed: u64,
}

impl World {
    fn new(levels: [TableLevel; 2]) -> Self {
        let log = Log::default();
        Self {
            files: Files::new(&log),
            gold: Gold::new(&log),
            checks: Evidence::new(&log),
            levels: ["a".to_owned(), "b".to_owned()]
                .into_iter()
                .zip(levels)
                .collect(),
            seed: 7,
            log,
        }
    }

    fn publish(&mut self, tables: Vec<GoldTable>) -> Result<Published, PublishError> {
        let store = catalog(&self.files);
        let (clock, random) = (clock(), SimRandom::new(self.seed));
        self.seed += 1;
        let stage = stage(&store, &self.levels, &clock, &random);
        publish(&stage, &mut self.gold, tables, &mut self.checks)
    }

    fn store(&self) -> CatalogStore<'_> {
        catalog(&self.files)
    }

    fn manifest(&self, id: &str) -> MergusManifest {
        let id = ManifestId::parse(id).unwrap();
        serde_json::from_slice(&self.store().read_manifest(&id).unwrap()).unwrap()
    }

    fn state(&self, manifest: &MergusManifest) -> Value {
        let id = &manifest.state_document_id;
        let bytes = self.store().read_document(DocumentKind::State, id).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    /// The index of the first log entry at or after `from` equal to `entry`.
    fn at(&self, entry: &str, from: usize) -> usize {
        let log = self.log.entries();
        let found = log[from..].iter().position(|e| e == entry);
        from + found.unwrap_or_else(|| panic!("no `{entry}` after {from} in {log:?}"))
    }
}

/// The relations of `state`, and the targets and sources of its checks.
fn listed(state: &Value) -> (Vec<String>, Vec<(String, Vec<String>)>) {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let relations = state["relations"].as_array().unwrap();
    let relations = relations.iter().map(|r| text(&r["source"])).collect();
    let checks = state["checks"].as_array().unwrap();
    let checks = checks
        .iter()
        .map(|check| {
            let verified = check["verified"].as_array().unwrap();
            let sources = verified.iter().map(|v| text(&v["source"])).collect();
            (text(&check["target"]), sources)
        })
        .collect();
    (relations, checks)
}

/// Asserts that every version `state` gives is the one `manifest` makes the executor read:
/// the `data_token` of the table, in the origin of the state.
fn assert_matches_reads(state: &Value, manifest: &MergusManifest) {
    let token = |name: &Value| {
        let table = manifest.tables.iter().find(|t| t.name == *name).unwrap();
        json!({"origin": ORIGIN, "snapshot": table.data_token.clone().unwrap()})
    };
    for relation in state["relations"].as_array().unwrap() {
        assert_eq!(relation["version"], token(&relation["source"]), "{state}");
    }
    for check in state["checks"].as_array().unwrap() {
        for verified in check["verified"].as_array().unwrap() {
            assert_eq!(verified["version"], token(&verified["source"]), "{state}");
        }
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn checked(names: &[&str]) -> Vec<(String, Vec<String>)> {
    names
        .iter()
        .map(|name| ((*name).to_owned(), vec![(*name).to_owned()]))
        .collect()
}

/// The entries the documents give at a version the manifest does not read are withdrawn,
/// with the checks that verified them there; the rest is published, matching the manifest.
#[test]
fn mg_req_0903_state_matches_executor_reads() {
    let mut world = World::new([TableLevel::A, TableLevel::A]);
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    let manifest = world.manifest(published.manifest_id.as_str());
    let state = world.state(&manifest);
    assert_eq!(listed(&state), (names(&["a", "b"]), checked(&["a", "b"])));
    assert_matches_reads(&state, &manifest);

    let mut world = World::new([TableLevel::A, TableLevel::A]);
    world.checks.stale = Some("a".to_owned());
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    let manifest = world.manifest(published.manifest_id.as_str());
    let state = world.state(&manifest);
    assert_eq!(listed(&state), (names(&["b"]), checked(&["b"])));
    assert_matches_reads(&state, &manifest);
    // The manifest still publishes every table: only the evidence is withdrawn.
    let tables: Vec<_> = manifest.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tables, ["a", "b"]);
    assert!(published.warnings.is_empty());
}

/// Every publication checks the pinned version of each A-ext table; a missing one withdraws
/// the table's evidence and raises the warning `MG-0901` naming the table and the version.
#[test]
fn mg_req_0912_external_version_checked() {
    let mut world = World::new([TableLevel::A, TableLevel::AExt]);
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    assert!(published.warnings.is_empty());
    let log = world.log.entries();
    let exists: Vec<_> = log.iter().filter(|e| e.starts_with("exists")).collect();
    assert_eq!(exists, ["exists b 1"]);
    let manifest = world.manifest(published.manifest_id.as_str());
    let state = world.state(&manifest);
    assert_eq!(listed(&state), (names(&["a", "b"]), checked(&["a", "b"])));

    world.checks.missing.insert("b".to_owned());
    let from = world.log.entries().len();
    let published = world.publish(vec![written("a"), written("b")]).unwrap();
    // Checked before the documents are built, at the version the manifest pins.
    let exists = world.at("exists b 2", from);
    world.at("documents", exists);
    let [warning] = published.warnings.as_slice() else {
        panic!("{:?}", published.warnings);
    };
    assert_eq!(warning.code(), "MG-0901");
    assert_eq!(warning.severity(), MergusEventsSeverity::Warning);
    assert_eq!(
        (warning.table.as_str(), warning.version.as_str()),
        ("b", "2")
    );
    let message = warning.message();
    assert!(
        message.contains("`b`") && message.contains("`2`"),
        "{message}"
    );
    let manifest = world.manifest(published.manifest_id.as_str());
    let state = world.state(&manifest);
    assert_eq!(listed(&state), (names(&["a"]), checked(&["a"])));
    assert_matches_reads(&state, &manifest);
    let tables: Vec<_> = manifest.tables.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(tables, ["a", "b"]);
}
