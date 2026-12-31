//! A publication that a stopped command left between its commit and its pointer, and what the next
//! one does with it (MG-REQ-0906.4), on a gold that keeps the rows of every version.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};
use mergus_adapter_ducklake::{Beside, Left};
use mergus_catalog::{DocumentKind, ManifestId, Rollback};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::names::MENURA_CATALOG_STATE;
use mergus_publish::{
    Ending, GoldTable, PublicationStep, PublicationStore, PublishError, Published, finish_left,
    publish,
};
use mergus_sim::{SimClock, SimRandom};
use serde_json::json;

use super::documents::documents;
use super::fixture::{
    Besides, Checks, Files, GOLD, Log, catalog, clock, done, entry, levels, stage,
};

/// The rows of every table at one version.
type Contents = BTreeMap<String, Vec<i64>>;

/// A gold at level A that keeps the rows of every committed version, the first being 1.
#[derive(Default)]
struct Lake {
    versions: Vec<Contents>,
    staged: Vec<(String, Vec<i64>)>,
    besides: Besides,
}

impl StorageAdapter for Lake {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: true,
            exact_types: vec![DataType::Int64],
            write_modes: vec![WriteMode::Replace],
        }
    }

    fn write(
        &mut self,
        table: &str,
        _mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let mut rows = Vec::new();
        for batch in data {
            let batch = batch?;
            let column = batch.column(0).as_any().downcast_ref::<Int64Array>();
            rows.extend(column.unwrap().values().iter().copied());
        }
        self.staged.push((table.to_owned(), rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        self.besides.check()?;
        let mut next = self.versions.last().cloned().unwrap_or_default();
        next.extend(self.staged.drain(..));
        self.versions.push(next);
        let version = VersionRef::new(self.versions.len().to_string());
        self.besides.commit(&version);
        Ok(version)
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.staged.clear();
        Ok(())
    }

    fn pin_recipe(&self, table: &str, version: &VersionRef) -> Result<PinRecipe, AdapterError> {
        let recipe = json!({"format": "ducklake", "table": table, "version": version.as_str()});
        Ok(PinRecipe::new(canonical_json(&recipe)))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        Ok(rows(&self.rows(table, version.as_str())))
    }

    fn expire(&mut self, _retention: &Retention) -> Result<(), AdapterError> {
        Ok(())
    }
}

impl PublicationStore for Lake {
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
        self.besides.withdraw(environment, manifest_id);
        Ok(())
    }

    fn unchanged_since(
        &self,
        physical: &str,
        _since: &VersionRef,
        _version: &VersionRef,
    ) -> Result<bool, AdapterError> {
        Ok(!self.besides.moved.iter().any(|moved| moved == physical))
    }
}

impl Lake {
    /// The rows of `table` at `version`.
    fn rows(&self, table: &str, version: &str) -> Vec<i64> {
        let index: usize = version.parse().unwrap();
        let held = self.versions[index - 1].get(table);
        held.cloned().unwrap_or_default()
    }
}

/// A stream of one `BIGINT` column holding `values`.
fn rows(values: &[i64]) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let column = Arc::new(Int64Array::from(values.to_vec()));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]).unwrap();
    Box::new(RecordBatchIterator::new(vec![Ok(batch)], schema))
}

/// What a run does to `a` and to `b`: writes this one row, the result of a fingerprint of that
/// number, or keeps the table whose fingerprint is it.
#[derive(Clone, Copy)]
enum Does {
    Write(i64),
    Keep(i64),
}
use Does::{Keep, Write};

/// A world of the tables `a` and `b` on a [`Lake`].
struct World {
    log: Log,
    files: Files,
    lake: Lake,
    clock: SimClock,
    random: SimRandom,
    /// The `catalog_schema` published before, kept.
    schema_kept: bool,
    /// The `catalog_state` of the publications, instead of an empty one.
    state: Option<serde_json::Value>,
}

#[cfg(test)]
impl World {
    fn new() -> Self {
        let log = Log::default();
        Self {
            files: Files::new(&log),
            lake: Lake::default(),
            clock: clock(),
            random: SimRandom::new(7),
            schema_kept: false,
            state: None,
            log,
        }
    }

    /// Runs a publication of `prod` that does `does`; with `stops`, the write of that file fails.
    fn run(&mut self, does: [Does; 2], stops: Option<&str>) -> Result<Published, PublishError> {
        *self.files.fail.lock().unwrap() = stops.map(str::to_owned);
        let store = catalog(&self.files);
        let levels = levels(&["a", "b"]);
        let stage = stage(&store, &levels, &self.clock, &self.random);
        let current = stage.previous.map(|previous| previous.manifest().clone());
        let tables = ["a", "b"].into_iter().zip(does).map(|(name, does)| {
            let (Write(value) | Keep(value)) = does;
            let mut entry = entry(name);
            if let (Keep(_), Some(current)) = (does, &current) {
                let held = current.tables.iter().find(|table| table.name == name);
                entry.clone_from(held.unwrap());
            }
            entry.fingerprint = Some(value.to_string());
            GoldTable {
                model: name.to_owned(),
                entry,
                write: matches!(does, Write(_))
                    .then(|| (WriteMode::Replace, rows(&[value]).into())),
            }
        });
        let mut checks = Checks::new(&self.log);
        checks.state.clone_from(&self.state);
        if self.schema_kept {
            checks.schema_kept = current.as_ref().map(|it| it.schema_document_id.clone());
        }
        let tables: Vec<_> = tables.collect();
        let published = done(publish(&stage, &mut self.lake, tables, &mut checks));
        *self.files.fail.lock().unwrap() = None;
        published
    }

    /// Ends what a stopped command left, as the next one does.
    fn end(&mut self) -> Result<Option<ManifestId>, PublishError> {
        let ending = Ending {
            catalog: &catalog(&self.files),
            environment: "prod",
            location: GOLD,
            clock: &self.clock,
            lease: None,
        };
        finish_left(&ending, &mut self.lake)
    }

    fn latest(&self) -> Option<ManifestId> {
        catalog(&self.files).latest("prod").unwrap()
    }

    /// The rows a reader of the current manifest sees in `a` and `b`.
    fn read(&self) -> [Vec<i64>; 2] {
        let bytes = catalog(&self.files).read_manifest(&self.latest().unwrap());
        let manifest: MergusManifest = serde_json::from_slice(&bytes.unwrap()).unwrap();
        [0, 1].map(|index| {
            let table = &manifest.tables[index];
            let version = table.data_version.as_deref().unwrap();
            self.lake.rows(&table.physical, version)
        })
    }
}

/// The files written after the commit, in order: a stop at any of them is ended by the next command.
const FILES: [&str; 4] = ["schema/", "state/", "manifests/", "envs/prod/latest"];

#[test]
fn mg_req_0906_4_the_next_command_ends_a_stopped_publication() {
    for stops in FILES {
        let mut world = World::new();
        assert_eq!(world.end().unwrap(), None);
        world.run([Write(1), Write(10)], None).unwrap();
        assert_eq!(world.end().unwrap(), None);
        let first = world.latest();
        world.run([Write(2), Keep(10)], Some(stops)).unwrap_err();
        assert_eq!(world.latest(), first, "{stops}");
        assert_eq!(world.read(), [[1], [10]], "{stops}");
        // One that does not end it first stops, and writes nothing.
        let error = world.run([Write(3), Keep(10)], None).unwrap_err();
        assert_eq!(error.code(), "MG-0201", "{stops}: {error}");
        assert_eq!(world.lake.versions.len(), 2);
        let ended = world.end().unwrap();
        assert!(ended.is_some() && ended != first, "{stops}");
        assert_eq!(world.latest(), ended, "{stops}");
        assert_eq!(world.read(), [[2], [10]], "{stops}");
        assert_eq!(world.end().unwrap(), None);
        world.run([Write(3), Keep(10)], None).unwrap();
        assert_eq!(world.read(), [[3], [10]], "{stops}");
    }
}

/// The first publication of an environment is ended as any other.
#[test]
fn mg_req_0906_4_the_first_publication_is_ended_too() {
    let mut world = World::new();
    world
        .run([Write(1), Write(10)], Some("latest"))
        .unwrap_err();
    assert_eq!(world.latest(), None);
    assert!(world.end().unwrap().is_some());
    assert_eq!(world.read(), [[1], [10]]);
}

/// A publication that a rollback withdrew is not ended again, and the table that it left with other
/// rows is written back with those that the current manifest reads.
#[test]
fn mg_req_0906_4_a_withdrawn_publication_stays_so() {
    let mut world = World::new();
    let first = world.run([Write(1), Write(10)], None).unwrap();
    let second = world.run([Write(2), Write(20)], None).unwrap();
    let store = catalog(&world.files);
    let now = mergus_ports::Clock::now(&world.clock);
    store
        .roll_back(&Rollback {
            environment: "prod",
            current: &second.manifest_id,
            target: &first.manifest_id,
            withdrawn: std::slice::from_ref(&second.manifest_id),
            reason: "wrong rows",
            at: now,
            clock: &world.clock,
        })
        .unwrap();
    assert_eq!(world.end().unwrap(), None);
    assert_eq!(world.latest().as_ref(), Some(&first.manifest_id));
    world.run([Write(3), Keep(10)], None).unwrap();
    assert_eq!(world.read(), [[3], [10]]);
    assert_eq!(world.lake.versions[2]["gold.b"], [10]);
}

/// One that began after the manifest that a rollback took away is not ended: the pointer no longer
/// names the one before it, although nothing says that it was withdrawn itself.
#[test]
fn mg_req_0906_4_a_publication_after_a_withdrawn_one_is_not_ended() {
    let mut world = World::new();
    let first = world.run([Write(1), Write(10)], None).unwrap();
    let second = world.run([Write(2), Write(20)], None).unwrap();
    world.run([Write(3), Keep(20)], Some("latest")).unwrap_err();
    let now = mergus_ports::Clock::now(&world.clock);
    catalog(&world.files)
        .roll_back(&Rollback {
            environment: "prod",
            current: &second.manifest_id,
            target: &first.manifest_id,
            withdrawn: std::slice::from_ref(&second.manifest_id),
            reason: "wrong rows",
            at: now,
            clock: &world.clock,
        })
        .unwrap();
    assert_eq!(world.end().unwrap(), None);
    assert_eq!(world.latest(), Some(first.manifest_id));
}

/// One whose version has the documents of another store can never end: it is taken out, and the next
/// one publishes.
#[test]
fn mg_req_0906_4_a_publication_that_cannot_end_is_taken_out() {
    let mut world = World::new();
    let (id, ..) = documents(&VersionRef::new("1"), None);
    let other = catalog(&world.files).write_document(DocumentKind::State, &id, b"{}");
    other.unwrap();
    let error = world.run([Write(1), Write(10)], None).unwrap_err();
    assert_eq!(error.step(), Some(PublicationStep::Documents), "{error}");
    assert_eq!(world.end().unwrap(), None);
    world.run([Write(1), Write(10)], None).unwrap();
    assert_eq!(world.read(), [[1], [10]]);
}

/// A record that cannot be read is a defect of Mergus, and is not passed over.
#[test]
fn mg_req_0906_4_a_record_that_cannot_be_read_stops() {
    let mut world = World::new();
    world
        .run([Write(1), Write(10)], Some("latest"))
        .unwrap_err();
    let document = world.lake.besides.left("prod").unwrap().document;
    let id = world.lake.besides.left("prod").unwrap().manifest_id;
    world.lake.besides.withdraw("prod", &id);
    world.lake.beside(Beside {
        publication: Some(mergus_adapter_ducklake::Publication {
            environment: "prod".to_owned(),
            manifest_id: id,
            document: document.replace("manifest", "other"),
            after: None,
        }),
        ..Beside::default()
    });
    world.lake.commit().unwrap();
    let error = world.end().unwrap_err();
    assert_eq!(error.code(), "MG-1304", "{error}");
}

/// A run that brings nothing new writes nothing: no version, no manifest (MG-REQ-0757.4).
#[test]
fn mg_req_0757_4_a_publication_that_changes_nothing_writes_nothing() {
    let mut world = World::new();
    world.schema_kept = true;
    let first = world.run([Write(1), Write(10)], None).unwrap();
    let from = world.log.entries().len();
    world.clock.advance(std::time::Duration::from_secs(3_600));
    let same = world.run([Keep(1), Keep(10)], None).unwrap();
    assert_eq!((same.version, same.manifest_id), (None, first.manifest_id));
    assert_eq!(world.lake.versions.len(), 1);
    let log = world.log.entries().split_off(from);
    assert!(
        !log.iter().any(|entry| entry.starts_with("file ")),
        "{log:?}"
    );
    // Another definition of the metrics, one table with other rows, or another state is published.
    world.schema_kept = false;
    assert!(
        world
            .run([Keep(1), Keep(10)], None)
            .unwrap()
            .version
            .is_some()
    );
    world.schema_kept = true;
    assert!(
        world
            .run([Write(2), Keep(10)], None)
            .unwrap()
            .version
            .is_some()
    );
    let mut other = super::documents::state(MENURA_CATALOG_STATE);
    other["document_id"]["origin"] = json!("ducklake:other");
    world.state = Some(other);
    let published = world.run([Keep(2), Keep(10)], None).unwrap();
    assert!(published.version.is_some());
}
