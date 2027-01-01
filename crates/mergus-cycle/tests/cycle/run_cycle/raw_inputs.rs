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
use mergus_adapter_ducklake::{DuckLakeAdapter, STORE, store_catalog};
use mergus_cycle::{Executed, InPlace, InPlaceTable, ModelWork, Run, SqlRead, SqlWork, Work};
use mergus_load::{RAW, SqlCatalog, Watermarks, load_raw, open_store, take_raw_snapshot};
use mergus_plan::StepFailure;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{CancelToken, Environment, FileSystem, SqlText};
use mergus_project::{Catalog, Warehouse};
use mergus_publish::{CANDIDATES, RESULT};
use mergus_sim::SimFileSystem;

use crate::run_cycle::fixture::{cleared, fingerprint, plan, project, read, work as folder};
use crate::run_cycle::on_disk::{clock, extension_unavailable, orders, scratch};

/// The model: each order with the name of its country.
const NAMED: &str = "SELECT o.id, c.name FROM orders AS o \
                     JOIN countries AS c ON o.country = c.code";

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
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64, country: string}\n",
        ),
        (
            "code/sources/seed__countries.model.yaml",
            "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
             columns: {code: string, name: string}\n",
        ),
        (
            "code/models/named_orders.model.yaml",
            "pauta: 1\nname: intermediate.named_orders\n\
             inputs: {orders: raw.orders, countries: raw.seed__countries}\n\
             code: {duckdb: named_orders.sql}\ncolumns: {id: int64, name: string}\n",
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
    let mut work = named_work(files, database, store);
    {
        let mut raw = open_store(database, &RealFileSystem, store, clock()).unwrap();
        load_orders(&mut raw, &[(1, "PE"), (2, "CL")]);
        write_seed(&mut raw);
    }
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
    assert_eq!(rows.get("intermediate.named_orders"), Some(&2));
    let result = folder()
        .join(CANDIDATES)
        .join(fingerprint(&planned, "intermediate.named_orders"))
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

/// The work of the run: the model `named_orders`, which reads raw directly.
#[cfg(test)]
pub(crate) fn named_work<'a>(
    files: &'a SimFileSystem,
    database: &'a RealDatabase,
    store: &SqlCatalog,
) -> Work<'a> {
    let output: SchemaRef = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true),
        Field::new("name", DataType::Utf8, true),
    ]));
    let named = SqlWork {
        database,
        files,
        sql: SqlText::external(NAMED),
        shaped: None,
        path: None,
        personal: false,
        reads: raw_reads(),
        inputs: Vec::new(),
        catalogs: vec![store.clone()],
        in_place: raw_tables(),
        output,
    };
    let mut models: std::collections::BTreeMap<String, Box<dyn ModelWork + 'a>> =
        std::collections::BTreeMap::new();
    models.insert("intermediate.named_orders".to_owned(), Box::new(named));
    Work {
        raw_snapshot: None,
        models,
        bytes_scanned: None,
    }
}

/// The two tables of raw the model reads, in the store.
#[cfg(test)]
fn raw_tables() -> InPlace {
    let tables = ["orders", "seed__countries"].map(|name| InPlaceTable {
        name: format!("raw.{name}"),
        place: vec![STORE.to_owned(), RAW.to_owned(), name.to_owned()],
    });
    InPlace {
        tables: tables.into(),
        ..InPlace::default()
    }
}

/// The names that the model reads them by, with the columns that it declares.
#[cfg(test)]
fn raw_reads() -> Vec<SqlRead> {
    let text = |name: &str| Field::new(name, DataType::Utf8, true);
    let id = Field::new("id", DataType::Int64, true);
    [
        ("orders", "raw.orders", vec![id, text("country")]),
        (
            "countries",
            "raw.seed__countries",
            vec![text("code"), text("name")],
        ),
    ]
    .into_iter()
    .map(|(name, table, columns)| SqlRead {
        named: std::collections::BTreeMap::new(),
        name: name.to_owned(),
        table: table.to_owned(),
        columns: Arc::new(Schema::new(columns)),
    })
    .collect()
}

/// Loads `rows` as `raw.orders`, as a run does.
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
        snapshot: None,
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
            writer: None,
        },
        name: "{ secret = \"warehouse_catalog\" }".to_owned(),
        snapshot: None,
    };
    assert!(!format!("{raw:?}").contains("hunter2"), "{raw:?}");
    let files = SimFileSystem::new();
    let work = SqlWork {
        database: &database,
        files: &files,
        sql: SqlText::external(NAMED),
        shaped: None,
        path: None,
        personal: false,
        reads: Vec::new(),
        inputs: Vec::new(),
        catalogs: vec![raw.clone()],
        in_place: InPlace::default(),
        output: Arc::new(Schema::new(vec![Field::new("id", DataType::Int64, true)])),
    };
    let inputs = std::collections::BTreeMap::new();
    let cancel = CancelToken::new();
    let context = mergus_cycle::StepContext {
        model: "intermediate.named_orders",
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
