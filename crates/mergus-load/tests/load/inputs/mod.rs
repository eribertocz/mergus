//! The inputs of a run: the extractions of the tables the plan reads, run before any segment,
//! and the loads of its seeds (MG-REQ-0704, MG-REQ-0645, MG-REQ-0517), written through
//! storage adapters in memory, from a source answered by the simulated `Database` port.

mod files;
use crate::incremental::fixture;
mod attached;
mod bounded;
mod complete;
mod in_place_errors;
use crate::raw::memory;
mod pii;
mod raw_off;
mod report;
mod scanned;
mod seeds;
mod shared;
mod tokens;
mod watermarks;
pub(crate) mod world;

use std::sync::{Arc, Mutex};

use arrow::array::AsArray;
use arrow::datatypes::{DataType, Int64Type};
use mergus_cycle::{Run, Work};
use mergus_load::{LOADS, table_loads};
use mergus_plan::Plan;
use mergus_ports::{CancelToken, FileSystem};

use world::{ERP, Probe, World, texts};

/// `code/project.toml`, with the seed `countries`.
pub const PROJECT: &str = "name = \"sales\"\n\
\n\
[seeds.countries]\n\
columns = { code = \"VARCHAR\", population = \"BIGINT\" }\n";

/// `code/seeds/countries.csv`, two rows.
pub const COUNTRIES: &str = "code,population\nPE,34000000\n\"B,O\",12000000\n";

// size: one run: its project, its plan, its stores and the order of its steps
#[test]
fn mg_req_0704_extraction_runs_before_segments() {
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/sources/erp.toml", ERP),
        ("code/seeds/countries.csv", COUNTRIES),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, sale_id: int64}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: intermediate.sales\ninputs: {raw_sales: raw.sales}\n\
             code: {duckdb: sales.sql}\ncolumns: {sale_id: int64}\n",
        ),
        ("code/models/sales.sql", "SELECT sale_id FROM raw_sales"),
        (
            "code/sources/seed__countries.model.yaml",
            "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
             columns: {code: string, population: int64}\n",
        ),
        (
            "code/models/codes.model.yaml",
            "pauta: 1\nname: intermediate.codes\ninputs: {seed__countries: raw.seed__countries}\n\
             code: {duckdb: codes.sql}\ncolumns: {code: string}\n",
        ),
        ("code/models/codes.sql", "SELECT code FROM seed__countries"),
    ]);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    // Nothing is read before the loads run.
    let loads = world.loads(&project);
    assert!(!world.store.has("raw.sales"));
    world::run_all(&loads).unwrap();
    columns_of_raw(&world);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut work = Work {
        raw_snapshot: None,
        models: world.probes(&project, &seen),
        bytes_scanned: None,
    };
    run.execute(&adopted, &world::cleared(), &mut work).unwrap();
    drop(work);
    world::end(run);

    // Each segment found every table the plan reads already loaded and recorded.
    let mut seen = seen.lock().unwrap().clone();
    seen.sort();
    assert_eq!(
        seen,
        [
            Probe::saw("intermediate.codes", &["raw.sales", "raw.seed__countries"]),
            Probe::saw("intermediate.sales", &["raw.sales", "raw.seed__countries"]),
        ]
    );
    let ops = world.store.version().unwrap();
    let loads = table_loads(&world.store, &ops, "erp", "sales").unwrap();
    assert_eq!(loads.ok.len(), 1);
    let sales = world.store.latest("raw.sales");
    assert_eq!(sales.num_rows(), 2);
}

// size: one project: its loads, its plan and what ran
/// The plan made after the extractions, with the token they left, is the one executed: its
/// fingerprints differ from the first's, and nothing is extracted twice (MG-REQ-0704.3).
#[test]
fn mg_req_0704_execution_matches_plan_made_after_extractions() {
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", ERP),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\n\
             columns: {sale_id: int64, amount: int64}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: intermediate.sales\ninputs: {raw_sales: raw.sales}\n\
             code: {duckdb: sales.sql}\ncolumns: {sale_id: int64}\n",
        ),
        ("code/models/sales.sql", "SELECT sale_id FROM raw_sales"),
    ]);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let first = world::plan(&project, run.available());
    let cleared = world::cleared();
    world::run_all(&world.loads(&project)).unwrap();
    assert!(world.store.has("raw.sales"));
    let commits = world.commits();

    let ops = world.store.version().unwrap();
    let loads = table_loads(&world.store, &ops, "erp", "sales").unwrap();
    let token = loads.last.unwrap().load_id;
    let second = world::plan_with(&project, run.available(), Some(&token));
    let print = |plan: &Plan| plan.document().steps[0].fingerprint.clone();
    assert_ne!(print(&first), print(&second));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut work = Work {
        raw_snapshot: None,
        models: world.probes(&project, &seen),
        bytes_scanned: None,
    };
    let adopted = run.adopt(&second).unwrap();
    run.execute(&adopted, &cleared, &mut work).unwrap();
    drop(work);
    world::end(run);
    assert_eq!(seen.lock().unwrap().len(), 1);
    assert_eq!(world.commits(), commits);

    // The result is available under the fingerprint of the plan executed.
    let next = Run::begin(&world.files, world::root(), "run2", CancelToken::new()).unwrap();
    assert!(next.available().contains(&print(&second)));
    assert!(!next.available().contains(&print(&first)));
    world::end(next);
}

/// The columns of each table of raw: the source's, then the four of its metadata; and those a
/// seed declares.
fn columns_of_raw(world: &World) {
    let names = |table: &str| {
        let schema = world.store.latest(table).schema();
        let fields = schema.fields().iter();
        fields.map(|field| field.name().clone()).collect::<Vec<_>>()
    };
    let source = ["sale_id", "amount", "updated_at", "removed"];
    let metadata = ["_load_id", "_extracted_at", "_deleted", "_deleted_at"];
    assert_eq!(names("raw.sales"), [source, metadata].concat());
    assert_eq!(names("raw.seed__countries")[..2], ["code", "population"]);
}

// size: one seed through its runs, in order: loaded, unchanged, changed
#[test]
fn mg_req_0645_unchanged_seed_not_loaded_again() {
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/seeds/countries.csv", COUNTRIES),
        (
            "code/sources/seed__countries.model.yaml",
            "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
             columns: {code: string, population: int64}\n",
        ),
        (
            "code/models/codes.model.yaml",
            "pauta: 1\nname: intermediate.codes\ninputs: {seed__countries: raw.seed__countries}\n\
             code: {duckdb: codes.sql}\ncolumns: {code: string}\n",
        ),
        ("code/models/codes.sql", "SELECT code FROM seed__countries"),
    ]);
    world.extract();

    // The CSV is cast to the declared types and loaded as `raw.seed__countries`, source
    // `seed`, with its hash as `watermark_after`.
    let countries = world.store.latest("raw.seed__countries");
    let schema = countries.schema();
    assert_eq!(
        schema.field_with_name("population").unwrap().data_type(),
        &DataType::Int64
    );
    assert_eq!(texts(&countries, "code"), ["PE", "B,O"]);
    let population = countries.column_by_name("population").unwrap();
    let population = population.as_primitive::<Int64Type>();
    assert_eq!(population.values().to_vec(), [34_000_000, 12_000_000]);
    let hash = world.read().seeds.seeds[0].hash.clone();
    let ops = world.store.version().unwrap();
    let loads = table_loads(&world.store, &ops, "seed", "countries").unwrap();
    assert_eq!(loads.ok.len(), 1);
    assert_eq!(loads.last.unwrap().watermark_after, Some(hash));

    // The same file again: nothing is loaded nor recorded.
    let commits = world.commits();
    world.extract();
    assert_eq!(world.commits(), commits);

    // A changed file is loaded again.
    world
        .files
        .write(
            &world::at("code/seeds/countries.csv"),
            b"code,population\nCL,19000000\n",
        )
        .unwrap();
    world.extract();
    assert_eq!(
        texts(&world.store.latest("raw.seed__countries"), "code"),
        ["CL"]
    );
    let ops = world.store.version().unwrap();
    let loads = table_loads(&world.store, &ops, "seed", "countries").unwrap();
    assert_eq!(loads.ok.len(), 2);
}

#[test]
fn a_seed_of_a_header_only_loads_no_rows() {
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/seeds/countries.csv", "code,population\n"),
        (
            "code/sources/seed__countries.model.yaml",
            "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
             columns: {code: string, population: int64}\n",
        ),
        (
            "code/models/codes.model.yaml",
            "pauta: 1\nname: intermediate.codes\ninputs: {seed__countries: raw.seed__countries}\n\
             code: {duckdb: codes.sql}\ncolumns: {code: string}\n",
        ),
        ("code/models/codes.sql", "SELECT code FROM seed__countries"),
    ]);
    world.extract();
    let countries = world.store.latest("raw.seed__countries");
    assert_eq!(countries.num_rows(), 0);
    let schema = countries.schema();
    assert_eq!(
        schema.field_with_name("population").unwrap().data_type(),
        &DataType::Int64
    );
}

#[test]
fn a_cancelled_load_changes_nothing_and_the_next_one_goes_on() {
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", ERP),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\n\
             columns: {sale_id: int64, amount: int64}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: intermediate.sales\ninputs: {raw_sales: raw.sales}\n\
             code: {duckdb: sales.sql}\ncolumns: {sale_id: int64}\n",
        ),
        ("code/models/sales.sql", "SELECT sale_id FROM raw_sales"),
    ]);
    let project = world.read();
    let cancelled = CancelToken::new();
    cancelled.cancel();
    let loads = world.loads(&project);
    assert!(loads.extractions()[0].run(&cancelled).is_err());
    drop(loads);

    // Nothing of it is in the store, and the load is not recorded.
    assert!(!world.store.has("raw.sales__changes"));
    assert!(!world.store.has("raw.sales"));
    assert!(!world.store.has(LOADS));

    // The next run resumes it and records it.
    world.extract();
    let ops = world.store.version().unwrap();
    let loads = table_loads(&world.store, &ops, "erp", "sales").unwrap();
    assert_eq!(loads.ok.len(), 1);
    assert_eq!(world.store.latest("raw.sales").num_rows(), 2);
}

#[test]
fn the_end_of_the_loads_releases_the_stores() {
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/sources/erp.toml", ERP),
        ("code/seeds/countries.csv", COUNTRIES),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\n\
             columns: {sale_id: int64, amount: int64}\n",
        ),
        (
            "code/sources/seed__countries.model.yaml",
            "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
             columns: {code: string, population: int64}\n",
        ),
        (
            "code/models/sales.model.yaml",
            "pauta: 1\nname: intermediate.sales\ninputs: {raw_sales: raw.sales}\n\
             code: {duckdb: sales.sql}\ncolumns: {sale_id: int64}\n",
        ),
        ("code/models/sales.sql", "SELECT sale_id FROM raw_sales"),
        (
            "code/models/codes.model.yaml",
            "pauta: 1\nname: intermediate.codes\ninputs: {seed__countries: raw.seed__countries}\n\
             code: {duckdb: codes.sql}\ncolumns: {code: string}\n",
        ),
        ("code/models/codes.sql", "SELECT code FROM seed__countries"),
    ]);
    let project = world.read();
    let loads = world.loads(&project);
    let mut extractions = loads.extractions();
    assert_eq!(extractions.len(), 2);
    for extraction in &mut extractions {
        extraction.run(&CancelToken::new()).unwrap();
        // One that failed may be tried again, so the store stays open until they end.
        assert_eq!(Arc::strong_count(&world.store.0), 2);
    }
    loads.end(None).unwrap();
    // The store is closed before any segment attaches it, though the loads live on.
    assert_eq!(Arc::strong_count(&world.store.0), 1);
    assert!(extractions[0].run(&CancelToken::new()).is_err());
}
