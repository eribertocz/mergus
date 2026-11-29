//! A source with `raw = false`, a real DuckDB file, read in place by a real segment in the
//! same run (MG-REQ-0517).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema};
use mergus_adapter::StorageAdapter;
use mergus_ports::real::{RealFileSystem, RealRandom};
use mergus_ports::{Database, DatabaseLocation, FileSystem, Random};
use mergus_project::Source;
use mergus_runtime::{
    CancelToken, Executed, InPlace, InPlaceTable, LOADS, ModelWork, Run, RunInputs, SqlWork,
    StepFailure, Work, table_loads,
};
use mergus_source::{SourceCare, attach_duckdb_file};

use crate::world::{self, ERP, World, column_names, modes};

/// A DuckDB file holding `sales` with three rows, in a new directory of the test target.
#[cfg(test)]
fn erp_file(database: &dyn Database) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "mergus-raw-off-{:016x}",
        RealRandom::new().next_u64()
    ));
    RealFileSystem.create_dir_all(&dir).unwrap();
    let path = dir.join("erp.duckdb");
    let mut file = database
        .connect(&DatabaseLocation::File(path.clone()))
        .unwrap();
    file.execute(
        "CREATE TABLE sales (sale_id BIGINT, amount BIGINT, updated_at TIMESTAMP, removed BOOLEAN)",
        &[],
    )
    .unwrap();
    file.execute(
        "INSERT INTO sales VALUES (1, 10, NULL, false), (2, 20, NULL, false), (3, 30, NULL, true)",
        &[],
    )
    .unwrap();
    path
}

#[test]
fn mg_req_0517_raw_off_source_read_in_same_run() {
    let erp = ERP.replace(
        "kind = \"database\"\n",
        "kind = \"database\"\nraw = false\n",
    );
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", &erp),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
    ]);
    let path = erp_file(&world.database);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let mut attach = |source: &Source, _care: &SourceCare| {
        attach_duckdb_file(&world.database, &source.name, &path).map_err(|error| StepFailure {
            name: source.name.clone(),
            code: error.code(),
            message: error.to_string(),
        })
    };
    let inputs = world.inputs_with(&project, &plan, &mut attach);
    columns_and_tables(&inputs);
    // A table read from its source is not in DuckLake: it scans no file (MG-REQ-0718.2).
    assert!(inputs.scanned(&plan).is_empty());

    // The segment attaches the source read-only and reads it in place.
    let source_table = inputs.raw_off()[0].source_table.clone();
    let mut models: BTreeMap<String, Box<dyn ModelWork + '_>> = BTreeMap::new();
    models.insert(
        "sales".to_owned(),
        Box::new(read_in_place(&world, &path, source_table)),
    );
    let mut work = Work {
        extractions: inputs.extractions(),
        raw_snapshot: None,
        models,
        bytes_scanned: None,
    };
    let executed = run.execute(&adopted, &world::cleared(), &mut work).unwrap();
    drop(work);
    world::end(run);
    let Executed::Finished { rows } = executed else {
        panic!("not finished: {executed:?}");
    };
    assert_eq!(rows["sales"], 2);
    recorded_raw_off(&world);
}

/// The model reads the source under the name of its raw table, with its columns only.
#[cfg(test)]
fn columns_and_tables(inputs: &RunInputs<'_>) {
    assert_eq!(
        column_names(&inputs.columns()["raw.erp__sales"]),
        [
            "sale_id BIGINT",
            "amount BIGINT",
            "updated_at TIMESTAMP",
            "removed BOOLEAN",
        ]
    );
    let read = inputs.raw_off();
    assert_eq!(read.len(), 1);
    assert_eq!(
        (read[0].table.as_str(), read[0].source.as_str()),
        ("raw.erp__sales", "erp")
    );
}

/// The work of `sales`, which reads `source_table` of the DuckDB file at `path` in place.
#[cfg(test)]
fn read_in_place<'a>(world: &'a World, path: &Path, source_table: String) -> SqlWork<'a> {
    let in_place = InPlace {
        duckdb_files: vec![(
            "mergus_source_erp".to_owned(),
            path.to_path_buf(),
            "`erp`".to_owned(),
        )],
        postgres: Vec::new(),
        tables: vec![InPlaceTable {
            name: "erp__sales".to_owned(),
            alias: "mergus_source_erp".to_owned(),
            table: source_table,
        }],
        aliases: vec![("mergus_source_erp".to_owned(), "erp".to_owned())],
    };
    SqlWork {
        database: &world.database,
        files: &world.files,
        sql: "SELECT sale_id FROM raw.erp__sales WHERE NOT removed".to_owned(),
        params: Vec::new(),
        macros: Vec::new(),
        inputs: Vec::new(),
        catalogs: Vec::new(),
        in_place,
        output: Arc::new(Schema::new(vec![Field::new(
            "sale_id",
            DataType::Int64,
            true,
        )])),
    }
}

/// MG-REQ-0517.1: the extraction recorded a `raw_off` row and wrote nothing to raw.
#[cfg(test)]
fn recorded_raw_off(world: &World) {
    assert_eq!(world.raw.version(), None);
    let ops = world.ops.version().unwrap();
    let loads = world.ops.0.lock().unwrap().read_at(LOADS, &ops).unwrap();
    let loads: Vec<_> = loads.map(Result::unwrap).collect();
    assert_eq!(modes(&loads), [("sales".to_owned(), "raw_off".to_owned())]);
    let recorded = table_loads(&world.ops, &ops, "erp", "sales").unwrap();
    assert_eq!(recorded.ok.len(), 1);
}

#[test]
fn a_source_that_cannot_be_attached_is_named_without_its_text() {
    let world = World::new(&[("project.toml", "name = \"sales\"\n")]);
    let in_place = InPlace {
        duckdb_files: vec![(
            "mergus_source_erp".to_owned(),
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-dir/erp.duckdb"),
            "`erp`".to_owned(),
        )],
        postgres: Vec::new(),
        tables: Vec::new(),
        aliases: vec![("mergus_source_erp".to_owned(), "erp".to_owned())],
    };
    let work = SqlWork {
        database: &world.database,
        files: &world.files,
        sql: "SELECT 1 AS id".to_owned(),
        params: Vec::new(),
        macros: Vec::new(),
        inputs: Vec::new(),
        catalogs: Vec::new(),
        in_place,
        output: Arc::new(Schema::new(vec![Field::new("id", DataType::Int32, true)])),
    };
    let inputs = BTreeMap::new();
    let scratch = world::at("scratch");
    world.files.create_dir_all(&scratch).unwrap();
    let output = scratch.join("result.arrow");
    let context = mergus_runtime::StepContext {
        model: "sales",
        inputs: &inputs,
        output: &output,
        scratch: &scratch,
        cancel: &CancelToken::new(),
        raw_snapshot: None,
    };
    let failure = work.run(&context).unwrap_err();
    assert_eq!(
        failure.message,
        "source `erp` cannot be attached read-only: the connection failed"
    );
    // The code attaching the file at extraction reports, never an internal error.
    assert_eq!(failure.code, Some("MG-0404"));
}
