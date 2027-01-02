//! A source with `raw = false`, a real DuckDB file, read in place by a real segment in the
//! same run (MG-REQ-0517).

use mergus_contracts::Text;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema};
use mergus_cycle::{
    Executed, InPlace, InPlaceFile, InPlaceTable, ModelWork, Run, SqlRead, SqlWork, Work,
};
use mergus_load::{RawLoads, RunInputs};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Database, DatabaseLocation, FileSystem, sql};
use mergus_project::Source;
use mergus_source::{SourceCare, attach_duckdb_file};

use crate::inputs::world::{self, ERP, World, column_names};

/// A DuckDB file holding `sales` with three rows, in a new directory of the test target.
#[cfg(test)]
fn erp_file(database: &dyn Database) -> PathBuf {
    let dir = crate::scratch::new_in(env!("CARGO_TARGET_TMPDIR"), "mergus-raw-off");
    let path = dir.join("erp.duckdb");
    let mut file = database
        .connect(&DatabaseLocation::File(path.clone()))
        .unwrap();
    file.execute(
        &sql!("CREATE TABLE sales (sale_id BIGINT, amount BIGINT, updated_at TIMESTAMP, removed BOOLEAN)"),
        &[],
    )
    .unwrap();
    file.execute(
        &sql!("INSERT INTO sales VALUES (1, 10, NULL, false), (2, 20, NULL, false), (3, 30, NULL, true)"),
        &[],
    )
    .unwrap();
    path
}

// size: one run: its project, its sources, and what the store and operations keep of it
#[test]
fn mg_req_0517_raw_off_source_read_in_same_run() {
    let erp = ERP.replace(
        "kind = \"database\"\n",
        "kind = \"database\"\nraw = false\n",
    );
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", &erp),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\n\
             columns: {sale_id: int64, amount: int64, updated_at: timestamp, removed: boolean}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: intermediate.sales\ninputs: {raw_sales: raw.sales}\n\
             code: {duckdb: sales.sql}\ncolumns: {sale_id: int64}\n",
        ),
        ("code/models/sales.sql", "SELECT sale_id FROM raw_sales"),
    ]);
    let path = erp_file(&world.database);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let attach = |source: &Source, _care: &SourceCare| {
        attach_duckdb_file(&world.database, &source.name, &path).map_err(|error| StepFailure {
            rule: None,
            name: source.name.clone(),
            code: error.code(),
            message: Text::verbatim(error.to_string()),
        })
    };
    let loads = world.loads_with(&project, Box::new(attach));
    world::run_all(&loads).unwrap();
    let mut attach = attach;
    let inputs = world.inputs_with(&project, &plan, &mut attach);
    columns_and_tables(&inputs);
    // A table read from its source is not in DuckLake: it scans no file (MG-REQ-0718.2).
    assert!(inputs.scanned(&plan).is_empty());

    // The segment attaches the source read-only and reads it in place.
    let source_table = inputs.raw_off()[0].source_table.clone();
    let mut models: BTreeMap<String, Box<dyn ModelWork + '_>> = BTreeMap::new();
    models.insert(
        "intermediate.sales".to_owned(),
        Box::new(read_in_place(&world, &path, source_table)),
    );
    let mut work = Work {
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
    assert_eq!(rows["intermediate.sales"], 2);
    // Its load gave a token of its own (MG-REQ-0711.1).
    let tokens = loads.direct_tokens();
    assert_eq!(tokens.keys().collect::<Vec<_>>(), ["raw.sales"]);
    assert!(!tokens["raw.sales"].is_empty());
    recorded_raw_off(&world, &loads);
}

/// The model reads the source under the name of its raw table, with its columns only.
#[cfg(test)]
fn columns_and_tables(inputs: &RunInputs<'_>) {
    assert_eq!(
        column_names(&inputs.columns()["raw.sales"]),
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
        ("raw.sales", "erp")
    );
}

/// The work of `sales`, which reads `source_table` of the DuckDB file at `path` in place.
#[cfg(test)]
fn read_in_place<'a>(world: &'a World, path: &Path, source_table: String) -> SqlWork<'a> {
    let in_place = InPlace {
        duckdb_files: vec![InPlaceFile {
            source: "erp".to_owned(),
            alias: "mergus_source_erp".to_owned(),
            path: path.to_path_buf(),
        }],
        postgres: Vec::new(),
        tables: vec![InPlaceTable {
            name: "raw.sales".to_owned(),
            place: vec!["mergus_source_erp".to_owned(), source_table],
        }],
    };
    SqlWork {
        database: &world.database,
        files: &world.files,
        sql: sql!("SELECT sale_id FROM sales WHERE NOT removed"),
        shaped: None,
        path: None,
        personal: false,
        reads: vec![SqlRead {
            named: std::collections::BTreeMap::new(),
            name: "sales".to_owned(),
            table: "raw.sales".to_owned(),
            columns: Arc::new(Schema::new(vec![
                Field::new("sale_id", DataType::Int64, true),
                Field::new("removed", DataType::Boolean, true),
            ])),
        }],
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

/// MG-REQ-0517.1: the extraction is recorded as `raw_off`, and nothing is written to the store.
#[cfg(test)]
fn recorded_raw_off(world: &World, loads: &RawLoads<'_>) {
    assert_eq!(world.store.version(), None);
    let recorded = loads.committed_loads();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0]["source"], "erp");
    assert_eq!(recorded[0]["table_name"], "sales");
    assert_eq!(recorded[0]["mode"], "raw_off");
    assert_eq!(recorded[0]["status"], "succeeded");
    // Neither rows nor marks, since nothing is loaded.
    assert_eq!(recorded[0]["rows"], 0);
    assert_eq!(recorded[0]["watermark"], serde_json::Value::Null);
}

#[test]
fn a_source_that_cannot_be_attached_is_named_without_its_text() {
    let world = World::new(&[("code/project.toml", "name = \"sales\"\n")]);
    let in_place = InPlace {
        duckdb_files: vec![InPlaceFile {
            source: "erp".to_owned(),
            alias: "mergus_source_erp".to_owned(),
            path: PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("no-such-dir/erp.duckdb"),
        }],
        postgres: Vec::new(),
        tables: Vec::new(),
    };
    let work = SqlWork {
        database: &world.database,
        files: &world.files,
        sql: sql!("SELECT 1 AS id"),
        shaped: None,
        path: None,
        personal: false,
        reads: Vec::new(),
        inputs: Vec::new(),
        catalogs: Vec::new(),
        in_place,
        output: Arc::new(Schema::new(vec![Field::new("id", DataType::Int32, true)])),
    };
    let inputs = BTreeMap::new();
    let scratch = world::at("scratch");
    world.files.create_dir_all(&scratch).unwrap();
    let output = scratch.join("result.arrow");
    let context = mergus_cycle::StepContext {
        model: "intermediate.sales",
        inputs: &inputs,
        output: &output,
        scratch: &scratch,
        cancel: &CancelToken::new(),
        raw_snapshot: None,
        session: None,
    };
    let failure = work.run(&context).unwrap_err();
    assert_eq!(
        failure.message,
        "source `erp` cannot be attached read-only: the connection failed"
    );
    // The code attaching the file at extraction reports, never an internal error.
    assert_eq!(failure.code, Some("MG-0404"));
}
