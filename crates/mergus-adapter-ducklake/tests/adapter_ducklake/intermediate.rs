//! MG-REQ-0526: the stored intermediates on a real DuckLake catalog. The test returns at once
//! when the `ducklake` extension is not cached and cannot be downloaded, except in CI.

use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, Int64Array, RecordBatch, RecordBatchIterator};
use arrow::datatypes::{DataType, Field, Int64Type, Schema};
use mergus_adapter::BatchStream;
use mergus_adapter_ducklake::{DuckLakeSession, IntermediateTables, StoredRow};
use mergus_ports::real::{RealDatabase, RealEnvironment};
use mergus_ports::{CancelToken, DuckLakeCatalog, Environment, Timestamp};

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
        physical: TABLE.to_owned(),
        model: "stg_orders".to_owned(),
        fingerprint: fingerprint.to_owned(),
        environment: environment.to_owned(),
        written_at: at(micros),
        used_at: at(micros),
    }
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

// size: one catalog: a table created, replaced with other columns, refused, used and dropped
#[test]
fn mg_req_0526_2_table_and_row_are_replaced_together() {
    let dir = scratch();
    let catalog = DuckLakeCatalog {
        alias: "mergus_raw".to_owned(),
        metadata: dir.join("raw.ducklake").display().to_string(),
        data_path: dir.join("raw.files").display().to_string(),
    };
    // Skips when the extension is missing, as every real test of the crate.
    if open(&catalog).is_none() {
        return;
    }
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let tables = IntermediateTables::on(DuckLakeSession::open(&database, &catalog).unwrap());
    let any = |_: &str| true;
    assert_eq!(tables.rows().unwrap(), []);
    assert_eq!(tables.drop_unused(at(9)).unwrap(), Vec::<String>::new());

    let first = row("aaaa", "dev", 1);
    assert!(
        tables
            .replace(&first, &any, result("id", vec![1, 2]))
            .unwrap()
    );
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&first));
    assert_eq!(stored(&tables), (vec!["id".to_owned()], vec![1, 2]));

    // The new rows have other columns: the table is replaced, not altered.
    let second = row("bbbb", "prod", 2);
    assert!(
        tables
            .replace(&second, &any, result("code", vec![7]))
            .unwrap()
    );
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&second));
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![7]));

    // MG-REQ-0526.4: the environment `dev` does not replace the table `prod` wrote.
    let own = |environment: &str| environment == "dev";
    let third = row("cccc", "dev", 3);
    assert!(!tables.replace(&third, &own, result("id", vec![9])).unwrap());
    assert_eq!(tables.rows().unwrap(), std::slice::from_ref(&second));
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![7]));

    // A result of no row keeps its columns.
    assert!(
        tables
            .replace(&second, &any, result("code", vec![]))
            .unwrap()
    );
    assert_eq!(stored(&tables), (vec!["code".to_owned()], vec![]));

    // MG-REQ-0526.3 and MG-REQ-0526.5: a use moves the time; only an unused table is dropped.
    tables.used(&[TABLE.to_owned()], at(20)).unwrap();
    assert_eq!(tables.rows().unwrap()[0].used_at, at(20));
    assert_eq!(tables.rows().unwrap()[0].written_at, at(2));
    assert_eq!(tables.drop_unused(at(20)).unwrap(), Vec::<String>::new());
    assert_eq!(tables.drop_unused(at(21)).unwrap(), [TABLE]);
    assert_eq!(tables.rows().unwrap(), []);
    assert!(tables.read(TABLE, &mut |_| Ok(())).is_err());

    // A cancelled run stores nothing more.
    let cancel = CancelToken::new();
    tables.interrupt_on(&cancel);
    assert_eq!(tables.rows().unwrap(), []);
    cancel.cancel();
    assert!(tables.replace(&first, &any, result("id", vec![1])).is_err());
}
