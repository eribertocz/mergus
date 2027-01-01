//! What a commit leaves beside its tables on a real DuckLake catalog: the rows of the stored results
//! (MG-REQ-0531) and the publication it is (MG-REQ-0906). Each test returns at once when the
//! `ducklake` extension is not cached and cannot be downloaded, except in CI.

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use mergus_adapter::{AdapterError, BatchStream, StorageAdapter as _, VersionRef, WriteMode};
use mergus_adapter_ducklake::{
    Beside, DuckLakeAdapter, DuckLakeError, IntermediateTables, Publication, StoredRow,
};
use mergus_ports::{CancelToken, DuckLakeCatalog, Timestamp};

use crate::real::{open, scratch};

const TABLE: &str = "stg_orders__0a1b2c3d";

/// The time `micros` microseconds after the epoch.
fn at(micros: i128) -> Timestamp {
    Timestamp::from_unix_nanos(micros * 1_000)
}

/// The rows of a result whose one column `name` holds `values`.
#[cfg(test)]
fn result(name: &str, values: Vec<i64>) -> BatchStream {
    let schema = Arc::new(Schema::new(vec![Field::new(name, DataType::Int64, true)]));
    let column: ArrayRef = Arc::new(Int64Array::from(values));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![column]);
    Box::new(RecordBatchIterator::new([batch], schema))
}

/// The row of [`TABLE`] with `fingerprint`, written by `environment` at `micros`.
fn row(fingerprint: &str, environment: &str, micros: i128) -> StoredRow {
    StoredRow {
        shape: String::new(),
        physical: TABLE.to_owned(),
        model: "stg_orders".to_owned(),
        fingerprint: fingerprint.to_owned(),
        environment: environment.to_owned(),
        written_at: at(micros),
    }
}

/// A result that only Mergus computes has a row that says what it promised, and no table.
#[test]
fn mg_req_0640_2_a_result_that_no_table_has() {
    assert!(row("one", "dev", 1).has_table());
    assert!(!row("", "dev", 1).has_table());
}

/// The column names and the values of [`TABLE`].
#[cfg(test)]
fn stored(tables: &IntermediateTables) -> (Vec<String>, Vec<i64>) {
    let mut values = Vec::new();
    let schema = tables
        .read(TABLE, &mut |batch| {
            values.extend(batch.column(0).as_primitive::<Int64Type>().values());
            Ok(())
        })
        .unwrap();
    let names = schema.fields().iter().map(|f| f.name().clone()).collect();
    values.sort_unstable();
    (names, values)
}

/// An adapter of a new catalog, `None` when the extension is missing.
#[cfg(test)]
fn new_store() -> Option<DuckLakeAdapter> {
    let dir = scratch();
    open(&DuckLakeCatalog {
        alias: "mergus_store".to_owned(),
        metadata: dir.join("catalog.ducklake").display().to_string(),
        data_path: dir.join("files").display().to_string(),
        encrypted: false,
        writer: None,
    })
}

/// Commits in `store` the result `rows` with its `row`, which `replaces_others` or not.
#[cfg(test)]
fn store_one(
    store: &mut DuckLakeAdapter,
    (row, rows): (&StoredRow, BatchStream),
    replaces_others: bool,
) -> Result<VersionRef, AdapterError> {
    store.write(&row.table(), WriteMode::Replace, rows)?;
    store.beside(Beside {
        stored: vec![row.clone()],
        replaces_others,
        views: Vec::new(),
        takes: std::collections::BTreeSet::new(),
        publication: None,
    });
    store.commit()
}

// size: one catalog: a table created, replaced with other columns, and left as it is
#[test]
fn mg_req_0531_1_table_and_row_are_written_in_one_version() {
    let Some(mut store) = new_store() else {
        return;
    };
    let tables = IntermediateTables::on(store.session().clone());
    assert_eq!(tables.rows().unwrap(), []);

    let first = row("aaaa", "dev", 1);
    let made = store_one(&mut store, (&first, result("id", vec![1, 2])), false).unwrap();
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&first));
    assert_eq!(stored(&tables), (vec!["id".to_owned()], vec![1, 2]));

    // The new rows have other columns: the table has those of its result and no other, and the
    // version before keeps its own.
    let second = row("bbbb", "prod", 2);
    let rows = result("code", vec![7]);
    let next = store_one(&mut store, (&second, rows), true).unwrap();
    let number = |version: &VersionRef| version.as_str().parse::<u64>().unwrap();
    assert_eq!(number(&next), number(&made) + 1);
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&second));
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![7]));
    let before = store.read_at(&first.table(), &made).unwrap();
    assert_eq!(before.schema().field(0).name(), "id");

    // MG-REQ-0531.3: the environment `dev` does not replace the table `prod` wrote.
    let third = row("cccc", "dev", 3);
    store_one(&mut store, (&third, result("id", vec![9])), false).unwrap();
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&second));
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![7]));

    // A result of no row keeps its columns.
    store_one(&mut store, (&second, result("code", vec![])), true).unwrap();
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![]));

    // A cancelled run stores nothing more.
    let cancel = CancelToken::new();
    tables.interrupt_on(&cancel);
    assert_eq!(tables.rows().unwrap().len(), 1);
    cancel.cancel();
    assert!(store_one(&mut store, (&first, result("id", vec![1])), true).is_err());
}

/// Commits in `store` the publication `manifest` of `prod`, made when its row named `after`.
#[cfg(test)]
fn publish(
    store: &mut DuckLakeAdapter,
    manifest: &str,
    after: Option<&str>,
) -> Result<VersionRef, AdapterError> {
    store.write("gold.sales__1", WriteMode::Replace, result("id", vec![1]))?;
    store.beside(Beside {
        stored: Vec::new(),
        replaces_others: true,
        views: Vec::new(),
        takes: std::collections::BTreeSet::new(),
        publication: Some(Publication {
            environment: "prod".to_owned(),
            manifest_id: manifest.to_owned(),
            document: format!("of {manifest}"),
            after: after.map(str::to_owned),
        }),
    });
    store.commit()
}

#[test]
fn mg_req_0906_4_a_commit_says_which_publication_it_is() {
    let Some(mut store) = new_store() else {
        return;
    };
    assert_eq!(store.left("prod").unwrap(), None);
    let first = publish(&mut store, "m1", None).unwrap();
    let left = store.left("prod").unwrap().unwrap();
    assert_eq!(
        (left.manifest_id, left.document),
        ("m1".to_owned(), "of m1".to_owned())
    );
    assert_eq!(left.version, first);
    assert_eq!(store.left("dev").unwrap(), None);

    // One made from what another publication replaced commits nothing.
    let latest = store.latest().unwrap();
    let error = publish(&mut store, "m2", None).unwrap_err();
    assert_eq!(error.cause(), Some(&DuckLakeError::Overtaken), "{error}");
    store.discard().unwrap();
    assert_eq!(store.latest().unwrap(), latest);

    let second = publish(&mut store, "m2", Some("m1")).unwrap();
    assert_eq!(store.left("prod").unwrap().unwrap().version, second);
    // Only the publication named is taken out.
    store.withdraw("prod", "m1").unwrap();
    assert_eq!(store.left("prod").unwrap().unwrap().manifest_id, "m2");
    store.withdraw("prod", "m2").unwrap();
    assert_eq!(store.left("prod").unwrap(), None);
}

/// A table holds at a later version the rows it held at an earlier one until a commit writes it; a
/// commit that writes another table does not change it.
#[test]
fn mg_req_1209_1_a_table_is_unchanged_until_a_commit_writes_it() {
    let Some(mut store) = new_store() else {
        return;
    };
    let mut write = |table: &str, mode, column: &str, values| {
        store.write(table, mode, result(column, values)).unwrap();
        store.commit().unwrap()
    };
    let written = write("gold.sales", WriteMode::Append, "id", vec![1, 2]);
    let other = write("gold.stock", WriteMode::Append, "id", vec![1]);
    let more = write("gold.sales", WriteMode::Append, "id", vec![3]);
    let replaced = write("gold.sales", WriteMode::Replace, "id", vec![4]);
    let unchanged = |since, version| store.unchanged_since("gold.sales", since, version).unwrap();
    assert!(unchanged(&written, &written) && unchanged(&written, &other));
    assert!(!unchanged(&written, &more) && !unchanged(&more, &replaced));
    assert!(unchanged(&replaced, &replaced));
    let none = VersionRef::new("none");
    assert!(
        store
            .unchanged_since("gold.sales", &none, &replaced)
            .is_err()
    );
}

/// A table made again with other columns is not the one of before.
#[test]
fn mg_req_1209_1_a_table_made_again_changed() {
    let Some(mut store) = new_store() else {
        return;
    };
    let first = row("aaaa", "prod", 1);
    let made = store_one(&mut store, (&first, result("id", vec![1])), true).unwrap();
    let again = store_one(&mut store, (&first, result("code", vec![1])), true).unwrap();
    assert!(
        !store
            .unchanged_since(&first.table(), &made, &again)
            .unwrap()
    );
}
