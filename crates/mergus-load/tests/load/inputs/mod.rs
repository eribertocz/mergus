//! The inputs of a run: the extractions of the tables the plan reads, run before any segment,
//! and the loads of its seeds (MG-REQ-0704, MG-REQ-0645, MG-REQ-0517), written through
//! storage adapters in memory, from a source answered by the simulated `Database` port.

mod files;
use crate::incremental::fixture;
mod bounded;
mod in_place_errors;
use crate::raw::memory;
mod pii;
mod raw_off;
mod report;
mod scanned;
mod seeds;
mod shared;
mod tokens;
pub(crate) mod world;

use std::sync::{Arc, Mutex};

use arrow::array::AsArray;
use arrow::datatypes::{DataType, Int64Type};
use mergus_cycle::{Executed, Run, RunError, Work};
use mergus_load::{Extraction, RunInputs, table_loads};
use mergus_plan::{Plan, StepFailure};
use mergus_ports::{CancelToken, FileSystem};

use world::{ERP, Probe, World, column_names, texts};

/// `project.toml`, with the seed `countries`.
pub const PROJECT: &str = "name = \"sales\"\n\
\n\
[seeds.countries]\n\
columns = { code = \"VARCHAR\", population = \"BIGINT\" }\n";

/// `seeds/countries.csv`, two rows.
pub const COUNTRIES: &str = "code,population\nPE,34000000\n\"B,O\",12000000\n";

#[test]
fn mg_req_0704_extraction_runs_before_segments() {
    let world = World::new(&[
        ("project.toml", PROJECT),
        ("sources/erp.toml", ERP),
        ("seeds/countries.csv", COUNTRIES),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
        ("models/codes.sql", "SELECT code FROM raw.seed__countries"),
    ]);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let inputs = world.inputs(&project, &plan);

    columns_before_anything_runs(&inputs);
    // Nothing is extracted before stage 5.
    assert!(!world.raw.has("erp__sales"));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut work = Work {
        extractions: inputs.extractions(),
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
            Probe::saw("codes", &["erp__sales", "seed__countries"]),
            Probe::saw("sales", &["erp__sales", "seed__countries"]),
        ]
    );
    let ops = world.ops.version().unwrap();
    let loads = table_loads(&world.ops, &ops, "erp", "sales").unwrap();
    assert_eq!(loads.ok.len(), 1);
    let sales = world.raw.latest("erp__sales");
    assert_eq!(sales.num_rows(), 2);
}

/// The plan made after the extractions, with the token they left, is the one executed: its
/// fingerprints differ from the first's, and nothing is extracted twice (MG-REQ-0704.3).
#[test]
fn mg_req_0704_execution_matches_plan_made_after_extractions() {
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", ERP),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
    ]);
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let first = world::plan(&project, run.available());
    let inputs = world.inputs(&project, &first);
    let cleared = world::cleared();
    let ended = run.extract(&cleared, inputs.extractions()).unwrap();
    assert!(ended.is_none(), "{ended:?}");
    assert!(world.raw.has("erp__sales"));
    let commits = world.commits();

    let ops = world.ops.version().unwrap();
    let loads = table_loads(&world.ops, &ops, "erp", "sales").unwrap();
    let token = loads.last.unwrap().load_id;
    let second = world::plan_with(&project, run.available(), Some(&token));
    let print = |plan: &Plan| plan.document().steps[0].fingerprint.clone();
    assert_ne!(print(&first), print(&second));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut work = Work {
        extractions: Vec::new(),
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

/// An extraction that fails, or a run cancelled before it, ends stage 5 there.
#[test]
fn mg_req_0704_extraction_that_does_not_end_stops_the_run() {
    let world = World::new(&[("project.toml", "name = \"sales\"\n")]);
    let cancel = CancelToken::new();
    let run = Run::begin(&world.files, world::root(), "run1", cancel.clone()).unwrap();
    let fails: Extraction<'_> = Box::new(|_cancel| {
        Err(StepFailure {
            name: "raw.erp__sales".to_owned(),
            code: None,
            message: "no network".to_owned(),
        })
    });
    let error = run.extract(&world::cleared(), vec![fails]).unwrap_err();
    assert!(matches!(error, RunError::Extraction(_)), "{error:?}");
    cancel.cancel();
    let never: Extraction<'_> = Box::new(|_cancel| panic!("extracted after the cancellation"));
    let ended = run.extract(&world::cleared(), vec![never]).unwrap();
    assert!(matches!(ended, Some(Executed::Cancelled)), "{ended:?}");
    world::end(run);
}

/// The columns of each raw table the plan reads, before anything executes: the source's, then
/// the four metadata columns; a seed's, from its declaration.
fn columns_before_anything_runs(inputs: &RunInputs<'_>) {
    assert_eq!(
        column_names(&inputs.columns()["raw.erp__sales"]),
        [
            "sale_id BIGINT",
            "amount BIGINT",
            "updated_at TIMESTAMP",
            "removed BOOLEAN",
            "_load_id VARCHAR",
            "_extracted_at TIMESTAMP WITH TIME ZONE",
            "_deleted BOOLEAN",
            "_deleted_at TIMESTAMP WITH TIME ZONE",
        ]
    );
    assert_eq!(
        column_names(&inputs.columns()["raw.seed__countries"]),
        ["code VARCHAR", "population BIGINT"]
    );
}

#[test]
fn mg_req_0645_unchanged_seed_not_loaded_again() {
    let world = World::new(&[
        ("project.toml", PROJECT),
        ("seeds/countries.csv", COUNTRIES),
        ("models/codes.sql", "SELECT code FROM raw.seed__countries"),
    ]);
    world.extract();

    // The CSV is cast to the declared types and loaded as `raw.seed__countries`, source
    // `seed`, with its hash as `watermark_after`.
    let countries = world.raw.latest("seed__countries");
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
    let ops = world.ops.version().unwrap();
    let loads = table_loads(&world.ops, &ops, "seed", "countries").unwrap();
    assert_eq!(loads.ok.len(), 1);
    assert_eq!(loads.last.unwrap().watermark_after, Some(hash));

    // The same file again: nothing is loaded nor recorded.
    let (raw_commits, ops_commits) = world.commits();
    world.extract();
    assert_eq!(world.commits(), (raw_commits, ops_commits));

    // A changed file is loaded again.
    world
        .files
        .write(
            &world::at("seeds/countries.csv"),
            b"code,population\nCL,19000000\n",
        )
        .unwrap();
    world.extract();
    assert_eq!(texts(&world.raw.latest("seed__countries"), "code"), ["CL"]);
    let ops = world.ops.version().unwrap();
    let loads = table_loads(&world.ops, &ops, "seed", "countries").unwrap();
    assert_eq!(loads.ok.len(), 2);
}

#[test]
fn a_seed_of_a_header_only_loads_no_rows() {
    let world = World::new(&[
        ("project.toml", PROJECT),
        ("seeds/countries.csv", "code,population\n"),
        ("models/codes.sql", "SELECT code FROM raw.seed__countries"),
    ]);
    world.extract();
    let countries = world.raw.latest("seed__countries");
    assert_eq!(countries.num_rows(), 0);
    let schema = countries.schema();
    assert_eq!(
        schema.field_with_name("population").unwrap().data_type(),
        &DataType::Int64
    );
}

#[test]
fn a_cancelled_load_stops_between_chunks_and_resumes() {
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", ERP),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
    ]);
    let project = world.read();
    let plan = world::plan(&project, &Default::default());
    let cancelled = CancelToken::new();
    cancelled.cancel();
    let mut extractions = world.inputs(&project, &plan).extractions();
    assert!(extractions[0](&cancelled).is_err());

    // The first chunk is committed to `__changes`, and the load is not recorded.
    assert!(world.raw.has("erp__sales__changes"));
    assert!(!world.raw.has("erp__sales"));
    assert_eq!(world.ops.version(), None);

    // The next run resumes it and records it.
    world.extract();
    let ops = world.ops.version().unwrap();
    let loads = table_loads(&world.ops, &ops, "erp", "sales").unwrap();
    assert_eq!(loads.ok.len(), 1);
    assert_eq!(world.raw.latest("erp__sales").num_rows(), 2);
}

#[test]
fn the_last_extraction_releases_the_stores() {
    let world = World::new(&[
        ("project.toml", PROJECT),
        ("sources/erp.toml", ERP),
        ("seeds/countries.csv", COUNTRIES),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
        ("models/codes.sql", "SELECT code FROM raw.seed__countries"),
    ]);
    let project = world.read();
    let plan = world::plan(&project, &Default::default());
    let inputs = world.inputs(&project, &plan);
    let mut extractions = inputs.extractions();
    assert_eq!(extractions.len(), 2);
    extractions[0](&CancelToken::new()).unwrap();
    // The stores stay open while an extraction is left.
    assert_eq!(Arc::strong_count(&world.raw.0), 2);
    extractions[1](&CancelToken::new()).unwrap();
    // Raw and ops are closed before any segment attaches them, though the inputs live on.
    assert_eq!(Arc::strong_count(&world.raw.0), 1);
    assert_eq!(Arc::strong_count(&world.ops.0), 1);
    assert!(extractions[0](&CancelToken::new()).is_err());
    drop(inputs);
}
