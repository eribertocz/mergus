//! MG-REQ-1355.2: many small appends make one commit, and many small questions one read.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use arrow::array::{Array, ArrayRef, AsArray, RecordBatch, RecordBatchIterator, StringArray};
use arrow::compute::concat_batches;
use mergus_adapter::{
    AdapterError, BatchStream, Capabilities, Deferred, HeldRows, PinRecipe, Retention, RowFilter,
    StorageAdapter, VersionRef, WriteMode,
};

#[cfg(test)]
mod taken_back;

/// What a store holds: the rows of `loads` and `files` at each version, and the tables read.
#[derive(Default)]
struct State {
    rows: Vec<(String, RecordBatch)>,
    staged: Vec<(String, RecordBatch)>,
    version: usize,
    reads: Vec<String>,
    /// How many batches each commit held.
    commits: Vec<usize>,
}

/// A store in memory, shared with the test. Its versions are numbers.
#[derive(Clone, Default)]
struct Store(Arc<Mutex<State>>);

#[cfg(test)]
impl Store {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
}

#[cfg(test)]
impl StorageAdapter for Store {
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            concurrent_clients: true,
            ..Capabilities::default()
        }
    }

    fn write(&mut self, table: &str, _: WriteMode, data: BatchStream) -> Result<(), AdapterError> {
        for batch in data {
            let staged = (table.to_owned(), batch?);
            self.state().staged.push(staged);
        }
        Ok(())
    }

    fn commit(&mut self) -> Result<VersionRef, AdapterError> {
        let mut state = self.state();
        let mut staged = std::mem::take(&mut state.staged);
        state.commits.push(staged.len());
        state.rows.append(&mut staged);
        state.version += 1;
        Ok(VersionRef::new(state.version.to_string()))
    }

    fn discard(&mut self) -> Result<(), AdapterError> {
        self.state().staged.clear();
        Ok(())
    }

    fn pin_recipe(&self, table: &str, _: &VersionRef) -> Result<PinRecipe, AdapterError> {
        Err(AdapterError::Storage(
            format!("no recipe of {table}").into(),
        ))
    }

    fn read_at(&self, table: &str, version: &VersionRef) -> Result<BatchStream, AdapterError> {
        let mut state = self.state();
        state.reads.push(table.to_owned());
        let rows = state.rows.iter().filter(|(name, _)| name == table);
        let batches: Vec<RecordBatch> = rows.map(|(_, batch)| batch.clone()).collect();
        let Some(schema) = batches.first().map(RecordBatch::schema) else {
            return Err(AdapterError::VersionUnavailable {
                table: table.to_owned(),
                version: version.clone(),
            });
        };
        let batches = batches.into_iter().map(Ok);
        Ok(Box::new(RecordBatchIterator::new(batches, schema)))
    }

    fn expire(&mut self, _: &Retention) -> Result<(), AdapterError> {
        self.state().rows.clear();
        Ok(())
    }
}

/// Rows of `(source, table, id)`; an empty source is NULL.
#[cfg(test)]
fn rows(of: &[(&str, &str, &str)]) -> RecordBatch {
    let column = |values: Vec<Option<&str>>| Arc::new(StringArray::from(values)) as ArrayRef;
    let source = |source| Some(source).filter(|it: &&str| !it.is_empty());
    RecordBatch::try_from_iter_with_nullable([
        (
            "source",
            column(of.iter().map(|row| source(row.0)).collect()),
            true,
        ),
        (
            "table",
            column(of.iter().map(|row| Some(row.1)).collect()),
            true,
        ),
        (
            "id",
            column(of.iter().map(|row| Some(row.2)).collect()),
            true,
        ),
    ])
    .unwrap()
}

#[cfg(test)]
fn stream(batch: RecordBatch) -> BatchStream {
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

/// The filter of the rows about `(source, table)`.
#[cfg(test)]
fn about(source: &str, table: &str) -> RowFilter {
    let one = |value: &str| Arc::new(StringArray::from(vec![value])) as ArrayRef;
    let keys = RecordBatch::try_from_iter([("source", one(source)), ("table", one(table))]);
    RowFilter::Keys(keys.unwrap())
}

/// The ids of `found`, in order.
#[cfg(test)]
fn ids(found: BatchStream) -> Vec<String> {
    found
        .flat_map(|batch| {
            let batch = batch.unwrap();
            let ids = batch.column_by_name("id").unwrap().as_string::<i32>();
            (0..ids.len())
                .map(|at| ids.value(at).to_owned())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The rows of `erp.orders`, `erp.lines` and `crm.orders` in `loads` and `files`.
#[cfg(test)]
fn held() -> HeldRows {
    let wanted = [["erp", "orders"], ["erp", "lines"], ["crm", "orders"]];
    let wanted: BTreeSet<Vec<String>> = wanted
        .iter()
        .map(|key| key.iter().map(|&part| part.to_owned()).collect())
        .collect();
    HeldRows::new(["loads", "files"], ["source", "table"], wanted)
}

/// A store at version 1 with four rows in `loads`.
#[cfg(test)]
fn filled() -> (Store, VersionRef) {
    let mut store = Store::default();
    let first = rows(&[
        ("erp", "lines", "1"),
        ("erp", "orders", "2"),
        ("", "orders", "3"),
        ("erp", "lines", "4"),
        ("old", "gone", "5"),
    ]);
    store
        .write("loads", WriteMode::Append, stream(first))
        .unwrap();
    let version = store.commit().unwrap();
    store.state().commits.clear();
    (store, version)
}

#[test]
fn mg_req_1355_held_rows_read_each_table_once() {
    let (store, version) = filled();
    let held = held();
    let ask = |table: &str, rows: &RowFilter| held.read(&store, (table, &version), rows);
    for _ in 0..3 {
        assert_eq!(
            ids(ask("loads", &about("erp", "lines")).unwrap()),
            ["1", "4"]
        );
        assert_eq!(ids(ask("loads", &about("erp", "orders")).unwrap()), ["2"]);
        assert_eq!(ids(ask("loads", &about("crm", "orders")).unwrap()), [""; 0]);
        let missing = ask("files", &about("erp", "orders")).err().unwrap();
        let AdapterError::VersionUnavailable { table, .. } = missing else {
            panic!("{missing}");
        };
        assert_eq!(table, "files");
    }
    assert_eq!(store.state().reads, ["loads", "files"]);
    // Any other question is asked of the store: a key not wanted, two keys, a key of more
    // columns, another filter.
    assert_eq!(ids(ask("loads", &about("old", "gone")).unwrap()), ["5"]);
    let two = RowFilter::Keys(rows(&[("erp", "orders", "2"), ("old", "gone", "5")]));
    assert_eq!(ids(ask("loads", &two).unwrap()), ["2", "5"]);
    let same = about("erp", "orders");
    let RowFilter::Keys(same) = same else {
        panic!("{same:?}");
    };
    let two = RowFilter::Keys(concat_batches(&same.schema(), [&same, &same]).unwrap());
    assert_eq!(ids(ask("loads", &two).unwrap()), ["2"]);
    let more = RowFilter::Keys(rows(&[("erp", "orders", "other")]));
    assert_eq!(ids(ask("loads", &more).unwrap()), [""; 0]);
    let load = RowFilter::Load {
        column: "id".to_owned(),
        load_id: "3".to_owned(),
    };
    assert_eq!(ids(ask("loads", &load).unwrap()), ["3"]);
    assert_eq!(store.state().reads.len(), 7);
    assert!(ask("other", &about("erp", "orders")).is_err());
    assert_eq!(store.state().reads.len(), 8);
}

#[test]
fn mg_req_1355_deferred_appends_make_one_commit() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let orders = about("erp", "orders");
    assert_eq!(
        ids(ops.read_rows_at("loads", &version, &orders).unwrap()),
        ["2"]
    );
    for id in ["6", "7"] {
        let row = rows(&[("erp", "orders", id)]);
        ops.write("loads", WriteMode::Append, stream(row.clone()))
            .unwrap();
        ops.write("files", WriteMode::Append, stream(row)).unwrap();
        assert_eq!(ops.commit().unwrap(), version);
    }
    // They are read back before they are committed, in a table read before them and in one
    // read after.
    assert_eq!(store.state().commits, [0; 0]);
    for (table, found) in [("loads", &["2", "6", "7"][..]), ("files", &["6", "7"])] {
        assert_eq!(
            ids(ops.read_rows_at(table, &version, &orders).unwrap()),
            found
        );
    }
    assert!(ops.take_committed().is_empty());
    ops.flush().unwrap();
    // One commit, one batch for each table.
    assert_eq!(store.state().commits, [2]);
    assert_eq!(ops.version(), Some(VersionRef::new("2".to_owned())));
    let committed = ops.take_committed();
    let tables: Vec<(&str, usize)> = committed
        .iter()
        .map(|(table, rows)| (table.as_str(), rows.num_rows()))
        .collect();
    assert_eq!(tables, [("loads", 2), ("files", 2)]);
    assert!(ops.take_committed().is_empty());
    // Nothing to write makes no commit, and what was read is not read again.
    ops.flush().unwrap();
    assert_eq!(store.state().commits, [2]);
    let version = ops.version().unwrap();
    assert_eq!(
        ids(ops.read_rows_at("loads", &version, &orders).unwrap()),
        ["2", "6", "7"]
    );
    assert_eq!(store.state().reads, ["loads", "files"]);
}

#[test]
fn mg_req_1355_deferred_sees_the_commit_of_another_process() {
    let (mut store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let orders = about("erp", "orders");
    assert_eq!(
        ids(ops.read_rows_at("loads", &version, &orders).unwrap()),
        ["2"]
    );
    let other = rows(&[("erp", "orders", "6")]);
    store
        .write("loads", WriteMode::Append, stream(other))
        .unwrap();
    store.commit().unwrap();
    let own = rows(&[("erp", "orders", "7")]);
    ops.write("loads", WriteMode::Append, stream(own)).unwrap();
    ops.flush().unwrap();
    let version = ops.version().unwrap();
    assert_eq!(
        ids(ops.read_rows_at("loads", &version, &orders).unwrap()),
        ["2", "6", "7"]
    );
}

#[test]
fn mg_req_1355_deferred_commits_at_once_without_a_version() {
    let store = Store::default();
    let mut ops = Deferred::new(Box::new(store.clone()), None, held());
    let row = rows(&[("erp", "orders", "1")]);
    ops.write("loads", WriteMode::Append, stream(row.clone()))
        .unwrap();
    let first = VersionRef::new("1".to_owned());
    assert_eq!(ops.commit().unwrap(), first);
    assert_eq!(store.state().commits, [1]);
    assert_eq!(ops.take_committed().len(), 1);
    // Without a row either, the store gives its first version.
    let empty = Store::default();
    let mut ops = Deferred::new(Box::new(empty.clone()), None, held());
    assert_eq!(ops.commit().unwrap(), first);
    assert_eq!(empty.state().commits, [0]);
    // The other operations are those of the store.
    assert_eq!(ops.capabilities(), store.capabilities());
    assert!(ops.pin_recipe("loads", &first).is_err());
    assert_eq!(
        ids(Deferred::new(Box::new(store), None, held())
            .read_at("loads", &first)
            .unwrap()),
        ["1"]
    );
}

#[test]
fn mg_req_1355_deferred_rows_are_nobody_elses_before_their_commit() {
    let (store, version) = filled();
    let found = |version: &VersionRef| ids(store.read_at("loads", version).unwrap());
    let before = found(&version);
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    let row = rows(&[("erp", "orders", "6")]);
    ops.write("loads", WriteMode::Append, stream(row)).unwrap();
    ops.commit().unwrap();
    // Another reader of the store finds neither the rows nor a new version, and the run is not
    // told that they were committed.
    assert_eq!(found(&version), before);
    assert_eq!(store.state().version, 1);
    assert!(store.state().staged.is_empty());
    assert!(ops.take_committed().is_empty());
    assert_eq!(ops.version(), Some(version.clone()));
    // A crash before the commit leaves the store as it was.
    drop(ops);
    assert_eq!(found(&version), before);
    assert_eq!(store.state().commits, [0; 0]);
    // Another one starts from there, and only holds its own rows.
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version), held());
    let row = rows(&[("erp", "orders", "7")]);
    ops.write("loads", WriteMode::Append, stream(row)).unwrap();
    ops.flush().unwrap();
    let after = found(&ops.version().unwrap());
    assert_eq!(after, [before, vec!["7".to_owned()]].concat());
}

#[test]
fn mg_req_1355_deferred_asks_the_rest_of_its_store() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version), held());
    assert_eq!(ops.capabilities(), store.capabilities());
    let retention = Retention {
        live: Vec::new(),
        rollback_window: Duration::ZERO,
    };
    ops.expire(&retention).unwrap();
    assert!(store.state().rows.is_empty());
}

#[test]
fn mg_req_1355_a_first_question_finds_the_rows_not_committed() {
    let (store, version) = filled();
    let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
    for (table, id) in [("loads", "6"), ("other", "7")] {
        let row = rows(&[("erp", "orders", id)]);
        ops.write(table, WriteMode::Append, stream(row)).unwrap();
    }
    let found = ops.read_rows_at("loads", &version, &about("erp", "orders"));
    assert_eq!(ids(found.unwrap()), ["2", "6"]);
}

/// Rows that replace those of a table, or of a table that is not held, are written at once.
#[test]
fn mg_req_1355_only_an_append_to_a_held_table_waits() {
    for (table, mode, waits) in [
        ("loads", WriteMode::Append, true),
        ("loads", WriteMode::Replace, false),
        ("other", WriteMode::Append, false),
    ] {
        let (store, version) = filled();
        let mut ops = Deferred::new(Box::new(store.clone()), Some(version.clone()), held());
        let row = rows(&[("erp", "orders", "6")]);
        ops.write(table, mode, stream(row)).unwrap();
        assert_eq!(ops.commit().unwrap() == version, waits, "{table} {mode:?}");
        assert_eq!(store.state().commits.is_empty(), waits, "{table} {mode:?}");
    }
}
