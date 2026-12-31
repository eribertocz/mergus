//! MG-REQ-0906.6 in a real PostgreSQL: a stop between the commit and the pointer, and a load that
//! commits while a publication has its rows ready.

use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, RecordBatchIterator};
use mergus_adapter::{BatchStream, StorageAdapter as _, WriteMode};
use mergus_adapter_ducklake::DuckLakeAdapter;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment};
use mergus_ports::{DuckLakeCatalog, Environment as _};

use super::store::{THERE, database, done, project};
use crate::one_transaction_run::a_stop_before_the_pointer;

#[test]
fn mg_req_0906_4_the_next_run_ends_a_publication_in_postgresql() {
    let root = project("one-transaction-server");
    let Some(lake) = database(&root, "mergus_e2e_transaction") else {
        return;
    };
    done(&root, &lake, &["run"]);
    done(&root, &lake, &[&THERE[..], &["--yes"]].concat());
    a_stop_before_the_pointer(&root, &lake);
}

/// One row.
fn row(id: i64) -> BatchStream {
    let ids: ArrayRef = Arc::new(Int64Array::from(vec![id]));
    let batch = RecordBatch::try_from_iter([("id", ids)]).unwrap();
    let schema = batch.schema();
    Box::new(RecordBatchIterator::new([Ok(batch)], schema))
}

#[test]
fn mg_req_0906_5_a_load_commits_meanwhile_in_postgresql() {
    let root = project("one-transaction-load");
    let Some(lake) = database(&root, "mergus_e2e_meanwhile") else {
        return;
    };
    let data = root.join("lake").display().to_string();
    let catalog = DuckLakeCatalog {
        alias: "store".to_owned(),
        metadata: format!("postgres:{lake}"),
        data_path: format!("{}/", data.replace('\\', "/")),
        encrypted: false,
        writer: None,
    };
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let open = || DuckLakeAdapter::open(&database, &catalog, Arc::new(RealClock::new())).unwrap();
    let (mut gold, mut load) = (open(), open());
    let rows = |adapter: &DuckLakeAdapter, table: &str| -> usize {
        let version = adapter.latest().unwrap().unwrap();
        let read = adapter.read_at(table, &version).unwrap();
        read.map(|batch| batch.unwrap().num_rows()).sum()
    };
    for turn in 1..=5 {
        let id = i64::try_from(turn).unwrap();
        gold.write("gold.sales", WriteMode::Append, row(id))
            .unwrap();
        load.write("raw.sales", WriteMode::Append, row(id)).unwrap();
        // Both commit at once: the one that comes second goes over what the first one wrote.
        let committed = std::thread::scope(|scope| {
            let both = [&mut gold, &mut load].map(|adapter| scope.spawn(|| adapter.commit()));
            both.map(|commit| commit.join().unwrap().unwrap())
        });
        assert_ne!(committed[0], committed[1]);
        assert_eq!(
            (rows(&gold, "gold.sales"), rows(&load, "raw.sales")),
            (turn, turn)
        );
    }
}
