//! The pending record and the restore of a failed run's tables (MG-REQ-0902.1 to .3): a
//! gold that keeps the rows of every version, and runs that fail after the data commit.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, PinRecipe, Retention, StorageAdapter, VersionRef,
    Versioning, WriteMode,
};
use mergus_catalog::{ManifestId, Pending};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_publish::{GoldTable, PublicationStep, PublishError, Published, publish};
use mergus_sim::{SimClock, SimRandom};
use serde_json::json;

use super::fixture::{Checks, Files, Log, catalog, clock, done, entry, levels, stage};

/// The rows of every table at one version.
type Contents = BTreeMap<String, Vec<i64>>;

/// A gold at level A that keeps the rows of every committed version, the first being 1.
#[derive(Default)]
pub struct Lake {
    pub versions: Vec<Contents>,
    staged: Vec<(String, WriteMode, Vec<i64>)>,
}

impl StorageAdapter for Lake {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            versioning: Versioning::Native,
            multi_table_transactions: true,
            concurrent_clients: true,
            exact_types: vec![
                arrow::datatypes::DataType::Int64,
                arrow::datatypes::DataType::Utf8,
            ],
            write_modes: vec![WriteMode::Replace, WriteMode::Append],
        }
    }

    fn write(
        &mut self,
        table: &str,
        mode: WriteMode,
        data: BatchStream,
    ) -> Result<(), AdapterError> {
        let mut rows = Vec::new();
        for batch in data {
            let batch = batch?;
            if batch.num_columns() > 0 {
                let column = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                rows.extend(column.values().iter().copied());
            }
        }
        self.staged.push((table.to_owned(), mode, rows));
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let mut next = self.versions.last().cloned().unwrap_or_default();
        for (table, mode, rows) in self.staged.drain(..) {
            let held = next.entry(table).or_default();
            if mode != WriteMode::Append {
                held.clear();
            }
            held.extend(rows);
        }
        self.versions.push(next);
        Ok(VersionRef::new(self.versions.len().to_string()))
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

impl Lake {
    /// The rows of `table` at `version`.
    pub fn rows(&self, table: &str, version: &str) -> Vec<i64> {
        let index: usize = version.parse().unwrap();
        self.versions[index - 1]
            .get(table)
            .cloned()
            .unwrap_or_default()
    }
}

/// A stream of one `BIGINT` column holding `values`.
fn rows(values: &[i64]) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let column = Arc::new(Int64Array::from(values.to_vec()));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]).unwrap();
    Box::new(RecordBatchIterator::new(vec![Ok(batch)], schema))
}

/// What a run does to `a` and to `b`: writes these rows in this mode, or keeps the table.
pub type Writes = [Option<(WriteMode, &'static [i64])>; 2];

/// A world of the tables `a` and `b` on a [`Lake`].
pub struct LakeWorld {
    log: Log,
    files: Files,
    pub lake: Lake,
    clock: SimClock,
    random: SimRandom,
    /// How many runs started; the run `n` has the identifier `n` in hexadecimal.
    pub runs: u64,
}

/// The identifier of the run `n`.
pub fn run_id(n: u64) -> String {
    format!("{n:032x}")
}

impl LakeWorld {
    pub fn new() -> Self {
        let log = Log::default();
        Self {
            files: Files::new(&log),
            lake: Lake::default(),
            clock: clock(),
            random: SimRandom::new(7),
            runs: 0,
            log,
        }
    }

    /// Runs a publication of `writes`; with `crash`, it fails at the pointer, after its data
    /// commit, as a run that dies before step 8.
    pub fn run(&mut self, writes: Writes, crash: bool) -> Result<Published, PublishError> {
        *self.files.fail.lock().unwrap() = crash.then(|| "envs/prod/latest".to_owned());
        let store = catalog(&self.files);
        let levels = levels(&["a", "b"]);
        self.runs += 1;
        let run = run_id(self.runs);
        let mut stage = stage(&store, &levels, &self.clock, &self.random);
        stage.run_id = &run;
        let tables = ["a", "b"]
            .into_iter()
            .zip(writes)
            .map(|(name, write)| GoldTable {
                model: name.to_owned(),
                entry: entry(name),
                write: write.map(|(mode, values)| (mode, rows(values))),
            })
            .collect();
        let mut checks = Checks::new(&self.log);
        done(publish(&stage, &mut self.lake, tables, &mut checks))
    }

    /// Runs `writes`, which fail at the pointer after their commit.
    pub fn crash(&mut self, writes: Writes) {
        let error = self.run(writes, true).unwrap_err();
        assert_eq!(error.step(), Some(PublicationStep::Pointer), "{error}");
    }

    /// The pending records, one per run that has not published.
    pub fn pending(&self) -> Vec<Pending> {
        catalog(&self.files).pending("prod").unwrap()
    }

    pub fn manifest(&self, id: &ManifestId) -> MergusManifest {
        serde_json::from_slice(&catalog(&self.files).read_manifest(id).unwrap()).unwrap()
    }

    /// The rows a reader of `published` sees in the table `index`, and its data token.
    pub fn read(&self, published: &Published, index: usize) -> (Vec<i64>, String) {
        let table = &self.manifest(&published.manifest_id).tables[index];
        let version = table.data_version.as_deref().unwrap();
        let token = table.data_token.clone().unwrap();
        (self.lake.rows(&table.physical, version), token)
    }
}

const REPLACE: WriteMode = WriteMode::Replace;
const APPEND: WriteMode = WriteMode::Append;

/// The scenario of #428: `b` appended, committed, then the run dies before the pointer
/// moves; the next run writes only `a`. Readers see `b` without the failed rows, and the
/// pointer move deletes both records.
pub fn failed_rows_never_reach_a_kept_table() {
    let mut world = LakeWorld::new();
    let first = world
        .run([Some((REPLACE, &[1])), Some((REPLACE, &[10, 11]))], false)
        .unwrap();
    assert_eq!(world.pending(), [], "the pointer move deletes the record");
    world.crash([None, Some((APPEND, &[12]))]);
    let records = world.pending();
    let expected = Pending::new(&run_id(2), Some(&first.manifest_id), ["gold.b".to_owned()]);
    assert_eq!(records, [expected]);
    assert_eq!(world.lake.rows("gold.b", "2"), [10, 11, 12]);

    let third = world.run([Some((REPLACE, &[2])), None], false).unwrap();
    assert_eq!(world.read(&third, 0), (vec![2], "3".to_owned()));
    let (b, token) = world.read(&third, 1);
    assert_eq!(b, [10, 11], "readers never see the rows of the failed run");
    assert_eq!(
        token, "3",
        "a restored table counts as written (MG-REQ-0142.1)"
    );
    assert_eq!(world.pending(), []);
}

/// An append to a table that holds the rows of a failed run appends to its published rows.
pub fn append_lands_on_published_rows() {
    let mut world = LakeWorld::new();
    world
        .run([Some((REPLACE, &[1])), Some((REPLACE, &[10, 11]))], false)
        .unwrap();
    world.crash([None, Some((APPEND, &[12]))]);
    let third = world.run([None, Some((APPEND, &[13]))], false).unwrap();
    assert_eq!(world.read(&third, 1), (vec![10, 11, 13], "3".to_owned()));
    let (a, token) = world.read(&third, 0);
    assert_eq!(
        (a, token.as_str()),
        (vec![1], "1"),
        "`a` was not in the record"
    );
}

/// A run that dies after a restore leaves a record that lists the restored tables too, so
/// the next run still restores them, and deletes every record it restored.
pub fn record_lists_restored_tables() {
    let mut world = LakeWorld::new();
    world
        .run([Some((REPLACE, &[1])), Some((REPLACE, &[10]))], false)
        .unwrap();
    world.crash([None, Some((APPEND, &[11]))]);
    world.crash([Some((APPEND, &[2])), None]);
    let records = world.pending();
    let tables: Vec<_> = records.iter().map(|r| r.tables.clone()).collect();
    assert_eq!(tables, [vec!["gold.b"], vec!["gold.a", "gold.b"]]);
    let fourth = world.run([None, None], false).unwrap();
    assert_eq!(world.read(&fourth, 0).0, [1]);
    assert_eq!(world.read(&fourth, 1).0, [10]);
    assert_eq!(world.pending(), []);
}

/// A table no manifest names is not restored, but written with `replace`, even by an
/// append, so the rows of the failed run never reach readers.
pub fn unnamed_table_is_replaced() {
    let mut world = LakeWorld::new();
    world.crash([Some((APPEND, &[1])), Some((APPEND, &[10]))]);
    assert_eq!(world.pending()[0].manifest_id, None);
    let published = world
        .run([Some((APPEND, &[2])), Some((APPEND, &[20]))], false)
        .unwrap();
    assert_eq!(world.read(&published, 0).0, [2]);
    assert_eq!(world.read(&published, 1).0, [20]);
}

/// A record whose lock another run holds belongs to a run under way: it is skipped and
/// kept.
pub fn locked_record_is_skipped() {
    let mut world = LakeWorld::new();
    world
        .run([Some((REPLACE, &[1])), Some((REPLACE, &[10]))], false)
        .unwrap();
    world.crash([None, Some((APPEND, &[11]))]);
    let store = catalog(&world.files);
    let held = store.lock_pending("prod", &run_id(2)).unwrap();
    assert!(held.is_some());
    let third = world.run([Some((REPLACE, &[2])), None], false).unwrap();
    assert_eq!(world.read(&third, 1).1, "1", "`b` was not restored");
    let runs: Vec<_> = world.pending().into_iter().map(|r| r.run_id).collect();
    assert_eq!(runs, [run_id(2)]);
}

/// A record whose run deletes it after this run listed it, just before this run takes its
/// lock, was published or restored by that run: it is not restored.
pub fn record_deleted_after_its_lock_is_not_restored() {
    let mut world = LakeWorld::new();
    world
        .run([Some((REPLACE, &[1])), Some((REPLACE, &[10]))], false)
        .unwrap();
    world.crash([None, Some((APPEND, &[11]))]);
    *world.files.vanish.lock().unwrap() = Some(format!("{}.lock", run_id(2)));
    let third = world.run([Some((REPLACE, &[2])), None], false).unwrap();
    assert_eq!(world.read(&third, 1).1, "1", "`b` was not restored");
    assert_eq!(world.pending(), []);
}
