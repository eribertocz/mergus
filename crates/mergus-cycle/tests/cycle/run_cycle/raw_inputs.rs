//! A `.sql` model reads the raw tables of a source and of a seed, attached encrypted and
//! read-only at the one snapshot of the store the run took after its extractions (MG-REQ-0704,
//! MG-REQ-0532). It runs on the real DuckDB, and returns at once when an extension is not
//! cached and cannot be downloaded, except in CI (`CI` set), where that fails the test.

use std::path::Path;
use std::sync::Arc;

use arrow::array::{ArrayRef, AsArray, RecordBatch, StringArray};
use arrow::datatypes::{DataType, Field, Int64Type, Schema, SchemaRef};
use arrow::ipc::reader::FileReader;
use mergus_adapter::{StorageAdapter, WriteMode};
use mergus_adapter_ducklake::{DuckLakeAdapter, STORE, latest_snapshot, store_catalog};
use mergus_cycle::{Executed, InPlace, InPlaceTable, ModelWork, Run, RunError, SqlWork, Work};
use mergus_load::{
    RAW, SqlCatalog, Watermarks, load_raw, open_store, read_store, take_raw_snapshot,
};
use mergus_plan::StepFailure;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{CancelToken, Environment, FileSystem, SqlText};
use mergus_project::{Catalog, Warehouse};
use mergus_publish::{CANDIDATES, RESULT};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{cleared, fingerprint, plan, project, read, work as folder};
use crate::run_cycle::on_disk::{clock, extension_unavailable, orders, scratch};

/// The model: each order with the name of its country.
const NAMED: &str = "SELECT o.id, c.name FROM raw.app__orders AS o \
                     JOIN raw.seed__countries AS c ON o.country = c.code";

/// A macro that tries to write to the store.
const INTRUDER: &str = "CREATE TABLE mergus_store.raw.intruder AS SELECT 1 AS id";

#[test]
fn mg_req_0704_sql_segment_reads_raw_read_only() {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache_dir) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return;
    };
    let database = RealDatabase::new(&cache_dir);
    let store = raw_store(&scratch());
    match open_store(&database, &RealFileSystem, &store, clock()) {
        Ok(adapter) => drop(adapter),
        Err(error) if extension_unavailable(&error) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            return;
        }
        Err(error) => panic!("{error}"),
    }
    let files = raw_project();
    run_reads_raw(&files, &database, &store);
    segment_cannot_write_raw(&files, &database, &store);
}

/// The project: the model `named_orders` reads the source table `app.orders` and the seed
/// `countries` from raw.
#[cfg(test)]
pub(crate) fn raw_project() -> SimFileSystem {
    project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n\n[seeds.countries]\n\
             columns = { code = \"VARCHAR\", name = \"VARCHAR\" }\n",
        ),
        ("code/seeds/countries.csv", "code,name\nPE,Peru\nCL,Chile\n"),
        (
            "code/sources/app.toml",
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"data/app.duckdb\"\n\
             [tables.orders]\nkey = \"id\"\n",
        ),
        ("code/models/named_orders.sql", NAMED),
    ])
}

/// The run extracts the orders and the seed into raw, takes its snapshot, then commits one
/// more order: the model reads raw at the snapshot, so its candidate holds the two orders
/// of the extraction only.
#[cfg(test)]
fn run_reads_raw(files: &SimFileSystem, database: &RealDatabase, store: &SqlCatalog) {
    let project = read(files);
    let run = Run::begin(files, folder(), "run1", CancelToken::new()).unwrap();
    let planned = plan(&project, run.available(), 1);
    let adopted = run.adopt(&planned).unwrap();
    let taken = std::cell::Cell::new(None);
    let mut work = named_work(files, database, store, Vec::new());
    work.extractions.push(Box::new(|_cancel: &CancelToken| {
        let mut raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
        load_orders(&mut raw, &[(1, "PE"), (2, "CL")]);
        write_seed(&mut raw);
        Ok(())
    }));
    work.raw_snapshot = Some(Box::new(|| {
        let snapshot = take_raw_snapshot(database, store.clone())()?;
        taken.set(snapshot);
        // A commit after the snapshot, which the segment must not see.
        let mut raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
        load_orders(&mut raw, &[(3, "PE")]);
        Ok(snapshot)
    }));
    let executed = run.execute(&adopted, &cleared(), &mut work).unwrap();
    drop(work);
    let report = run.finish(Ok(executed.clone()));
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let Executed::Finished { rows } = executed else {
        panic!("not finished");
    };
    assert_eq!(rows.get("named_orders"), Some(&2));
    let result = folder()
        .join(CANDIDATES)
        .join(fingerprint(&planned, "named_orders"))
        .join(RESULT);
    let mut named = named_rows(files, &result);
    named.sort();
    assert_eq!(
        named,
        [(1, "Peru".to_owned()), (2, "Chile".to_owned())],
        "the segment reads raw at the run's snapshot"
    );
    assert!(
        taken.get().is_some(),
        "raw has a snapshot after the extractions"
    );
}

/// A segment whose macro writes to raw fails, even with raw attached at its latest snapshot,
/// and raw keeps its snapshots and tables.
#[cfg(test)]
fn segment_cannot_write_raw(files: &SimFileSystem, database: &RealDatabase, store: &SqlCatalog) {
    let project = read(files);
    let run = Run::begin(files, folder(), "run2", CancelToken::new()).unwrap();
    // Nothing is available, so that the model runs again.
    let planned = plan(&project, &std::collections::BTreeSet::new(), 1);
    let adopted = run.adopt(&planned).unwrap();
    let before = latest(database, store);
    let mut work = named_work(files, database, store, vec![INTRUDER.to_owned()]);
    work.raw_snapshot = Some(Box::new(|| Ok(None)));
    let outcome = run.execute(&adopted, &cleared(), &mut work);
    drop(work);
    let error = outcome.clone().err().unwrap();
    let RunError::Step(failure) = &error else {
        panic!("{error}");
    };
    // DuckDB rejects the write itself: raw is attached read-only.
    assert!(
        failure
            .message
            .to_string()
            .contains("attached in read-only mode"),
        "{failure:?}"
    );
    let _ = run.finish(outcome);
    assert_eq!(latest(database, store), before, "raw was written");
    // The snapshot the CLI takes after the extractions is raw's latest.
    let take = take_raw_snapshot(database, store.clone());
    assert_eq!(take().unwrap(), before);
    let raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
    let version = raw.latest().unwrap().unwrap();
    assert!(raw.read_at("raw.intruder", &version).is_err());
}

/// The work of the run: the model `named_orders`, which reads raw directly, with `macros`.
#[cfg(test)]
pub(crate) fn named_work<'a>(
    files: &'a SimFileSystem,
    database: &'a RealDatabase,
    store: &SqlCatalog,
    macros: Vec<String>,
) -> Work<'a> {
    let output: SchemaRef = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("name", DataType::Utf8, true),
    ]));
    let named = SqlWork {
        database,
        files,
        sql: SqlText::external(NAMED),
        params: Vec::new(),
        macros,
        inputs: Vec::new(),
        catalogs: vec![store.clone()],
        in_place: raw_tables(),
        output,
    };
    let mut models: std::collections::BTreeMap<String, Box<dyn ModelWork + 'a>> =
        std::collections::BTreeMap::new();
    models.insert("named_orders".to_owned(), Box::new(named));
    Work {
        extractions: Vec::new(),
        raw_snapshot: None,
        models,
        bytes_scanned: None,
    }
}

/// The two tables of raw the model reads, in the store.
#[cfg(test)]
fn raw_tables() -> InPlace {
    let tables = ["app__orders", "seed__countries"].map(|name| InPlaceTable {
        name: name.to_owned(),
        place: vec![STORE.to_owned(), RAW.to_owned(), name.to_owned()],
    });
    InPlace {
        tables: tables.into(),
        ..InPlace::default()
    }
}

/// Loads `rows` as `raw.app__orders`, as a run does.
#[cfg(test)]
pub(crate) fn load_orders(store: &mut DuckLakeAdapter, rows: &[(i64, &str)]) {
    let previous = store.latest().unwrap();
    let marks = Watermarks {
        before: None,
        after: None,
        deletes_checked_at: None,
    };
    let clock = clock();
    let load = orders(rows);
    load_raw(
        (store, None),
        clock.as_ref(),
        &load,
        previous.as_ref(),
        &marks,
    )
    .unwrap();
}

/// The rows `(id, name)` of the Arrow IPC file at `path`.
#[cfg(test)]
fn named_rows(files: &SimFileSystem, path: &Path) -> Vec<(i64, String)> {
    let reader = FileReader::try_new(files.open(path).unwrap(), None).unwrap();
    let mut rows = Vec::new();
    for batch in reader {
        let batch = batch.unwrap();
        let ids = batch.column(0).as_primitive::<Int64Type>();
        let names = batch.column(1).as_string::<i32>();
        for row in 0..batch.num_rows() {
            rows.push((ids.value(row), names.value(row).to_owned()));
        }
    }
    rows
}

/// The latest snapshot of the store.
#[cfg(test)]
pub(crate) fn latest(database: &RealDatabase, store: &SqlCatalog) -> Option<i64> {
    let mut session = read_store(database, store).unwrap();
    latest_snapshot(session.as_mut(), STORE).unwrap()
}

/// Writes the seed `countries` to `raw.seed__countries`, as a seed load would.
#[cfg(test)]
pub(crate) fn write_seed(raw: &mut DuckLakeAdapter) {
    let schema = Arc::new(Schema::new(vec![
        Field::new("code", DataType::Utf8, true),
        Field::new("name", DataType::Utf8, true),
    ]));
    let codes: ArrayRef = Arc::new(StringArray::from(vec!["PE", "CL"]));
    let names: ArrayRef = Arc::new(StringArray::from(vec!["Peru", "Chile"]));
    let batch = RecordBatch::try_new(Arc::clone(&schema), vec![codes, names]).unwrap();
    let stream = arrow::record_batch::RecordBatchIterator::new([Ok(batch)], schema);
    raw.write("raw.seed__countries", WriteMode::Replace, Box::new(stream))
        .unwrap();
    raw.commit().unwrap();
}

/// A store with its catalog and data under `dir`, outside the project.
#[cfg(test)]
pub(crate) fn raw_store(dir: &Path) -> SqlCatalog {
    let warehouse = Warehouse {
        location: dir.to_path_buf(),
        catalog: Catalog::Sqlite {
            file: dir.join("catalog.sqlite"),
        },
        data: dir.join("data"),
        published: dir.join("published"),
        encrypted: false,
    };
    SqlCatalog {
        catalog: store_catalog(&warehouse, None).unwrap(),
        name: warehouse.catalog.name(),
    }
}

#[test]
fn mg_req_0532_segment_errors_hide_the_connection_of_the_store() {
    let database = other_encryption();
    let raw = SqlCatalog {
        catalog: mergus_ports::DuckLakeCatalog {
            alias: STORE.to_owned(),
            metadata: "postgres:password=hunter2".to_owned(),
            data_path: "s3://raw/".to_owned(),
            encrypted: false,
        },
        name: "{ secret = \"warehouse_catalog\" }".to_owned(),
    };
    assert!(!format!("{raw:?}").contains("hunter2"), "{raw:?}");
    let files = SimFileSystem::new();
    let work = SqlWork {
        database: &database,
        files: &files,
        sql: SqlText::external(NAMED),
        params: Vec::new(),
        macros: Vec::new(),
        inputs: Vec::new(),
        catalogs: vec![raw.clone()],
        in_place: InPlace::default(),
        output: Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)])),
    };
    let inputs = std::collections::BTreeMap::new();
    let cancel = CancelToken::new();
    let context = mergus_cycle::StepContext {
        model: "named_orders",
        inputs: &inputs,
        output: Path::new("/work/result"),
        scratch: Path::new("/work"),
        cancel: &cancel,
        raw_snapshot: Some(3),
        session: None,
    };
    hides_the_connection(&work.run(&context).err().unwrap());

    let failure = take_raw_snapshot(&database, raw)().err().unwrap();
    assert_eq!(failure.code, Some("MG-0512"));
    hides_the_connection(&failure);
}

/// A simulated database whose store, of connection `password=hunter2`, is encrypted although
/// the project says that it is not.
#[cfg(test)]
fn other_encryption() -> mergus_sim::SimDatabase {
    let database = mergus_sim::SimDatabase::new(1, mergus_sim::DatabaseFaults::default());
    database.record_encryption("postgres:password=hunter2", true);
    database
}

/// `failure` names the catalog by its secret reference, never by its connection.
#[cfg(test)]
fn hides_the_connection(failure: &StepFailure) {
    assert!(
        !failure.message.to_string().contains("hunter2"),
        "{failure:?}"
    );
    assert!(
        failure
            .message
            .to_string()
            .contains("{ secret = \"warehouse_catalog\" }"),
        "{failure:?}"
    );
}
