//! The report lines of the loads of a run reach the run's inputs (MG-REQ-0408, MG-REQ-0420):
//! a name stored under a numbered raw name, and the very late rows of a `compare`.

use std::collections::BTreeSet;
use std::sync::Arc;

use arrow::array::{ArrayRef, Int64Array, RecordBatch, StringArray};
use mergus_load::{LoadReport, RunInputs};
use mergus_ports::{CancelToken, Database, DatabaseLocation, SqlValue};
use mergus_project::Source;
use mergus_sim::{DatabaseFaults, SimDatabase};
use mergus_source::{AttachedSource, DEFAULT_OVERLAP, DatabaseEngine, EngineIdentity, SourceCare};

use crate::inputs::fixture::{self, row};
use crate::inputs::world::{self, World, column_names};

/// The source `erp`, a DuckDB file declaring `people`, keyed by `id`.
const PEOPLE: &str = "kind = \"database\"\n\
engine = \"duckdb\"\n\
location = \"erp.duckdb\"\n\
\n\
[tables.people]\n\
key = \"id\"\n\
deletes = \"none\"\n";

/// The source `erp` declaring `sales`, whose deletes are compared at every run.
const SALES: &str = "kind = \"database\"\n\
engine = \"duckdb\"\n\
location = \"erp.duckdb\"\n\
\n\
[tables.sales]\n\
key = \"sale_id\"\n\
incremental = \"updated_at\"\n\
deletes = \"compare\"\n\
delete_check = \"every_run\"\n";

/// The text column `values`.
#[cfg(test)]
fn text(values: [&str; 3]) -> ArrayRef {
    Arc::new(StringArray::from(values.to_vec()))
}

/// `people` with the columns `id`, `City` and `city`, holding one row read in chunks of
/// `chunk` rows, attached as `erp` to a simulated database.
#[cfg(test)]
fn people(chunk: u32) -> AttachedSource {
    let database = SimDatabase::new(1, DatabaseFaults::default());
    let described = RecordBatch::try_from_iter([
        ("column_name", text(["id", "City", "city"])),
        ("column_type", text(["BIGINT", "VARCHAR", "VARCHAR"])),
    ])
    .unwrap();
    database.record_query(
        "SELECT column_name, column_type FROM (DESCRIBE \"erp\".\"people\")",
        Vec::new(),
        vec![described],
    );
    fixture::record_no_null_keys(&database, "\"erp\".\"people\"", "id");
    let rows = RecordBatch::try_from_iter([
        ("id", Arc::new(Int64Array::from(vec![1])) as ArrayRef),
        (
            "City",
            Arc::new(StringArray::from(vec!["Lima"])) as ArrayRef,
        ),
        (
            "city_1",
            Arc::new(StringArray::from(vec!["lima"])) as ArrayRef,
        ),
    ])
    .unwrap();
    let select = "SELECT \"id\", \"City\", \"city\" AS \"city_1\" FROM \"erp\".\"people\" \
                  ORDER BY \"id\" LIMIT ?";
    let limit = SqlValue::Integer(i64::from(chunk));
    database.record_query(select, vec![limit], vec![rows]);
    AttachedSource {
        connection: database.connect(&DatabaseLocation::InMemory).unwrap(),
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    }
}

/// Runs every extraction of `inputs` and returns what their loads reported.
#[cfg(test)]
fn extracted(inputs: &RunInputs<'_>) -> LoadReport {
    for mut extraction in inputs.extractions() {
        extraction(&CancelToken::new()).unwrap();
    }
    inputs.reported()
}

#[test]
fn mg_req_0408_run_reports_source_columns_equal_but_for_case() {
    let world = World::new(&[
        ("code/project.toml", "name = \"hr\"\n"),
        ("code/sources/erp.toml", PEOPLE),
        (
            "code/sources/people.model.yaml",
            "pauta: 1\nname: raw.people\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/people.model.yaml",
            "pauta: 1\nname: intermediate.people\ninputs: {raw_people: raw.people}\n\
             code: {duckdb: people.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/people.sql", "SELECT id FROM raw_people"),
    ]);
    let project = world.read();
    let plan = world::plan(&project, &BTreeSet::new());
    let mut attach = |_: &Source, care: &SourceCare| Ok(people(care.budget().chunk_rows.get()));
    let inputs = world.inputs_with(&project, &plan, &mut attach);
    // The models see the raw names, before anything is loaded.
    let columns = column_names(&inputs.columns()["raw.people"]);
    assert_eq!(
        columns[..3],
        ["id BIGINT", "City VARCHAR", "city_1 VARCHAR"]
    );
    let report = extracted(&inputs);
    assert_eq!(
        report.lines,
        ["people: city is stored as city_1, because City exists"]
    );
    assert!(report.late.is_empty());
}

#[test]
fn mg_req_0420_run_reports_very_late_rows() {
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", SALES),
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
    ]);
    let all = ["sale_id", "amount", "updated_at", "removed"];
    let project = world.read();
    let plan = world::plan(&project, &BTreeSet::new());
    let runs: [&[fixture::Row]; 2] = [
        &[row(1, 10, Some(10))],
        // Rows 2 and 3 arrive with values older than `10:00 − 1h`.
        &[
            row(1, 10, Some(10)),
            row(2, 20, Some(7)),
            row(3, 30, Some(5)),
            row(4, 40, Some(11)),
        ],
    ];
    let mut reports = Vec::new();
    for rows in runs {
        let mut attach = |_: &Source, care: &SourceCare| {
            let chunk = care.budget().chunk_rows.get();
            Ok(fixture::attach(rows, Some(chunk), DEFAULT_OVERLAP, &all))
        };
        let inputs = world.inputs_with(&project, &plan, &mut attach);
        reports.push(extracted(&inputs));
    }
    assert!(reports[0].late.is_empty());
    let late: Vec<String> = reports[1].late.iter().map(ToString::to_string).collect();
    assert_eq!(
        late,
        [
            "table erp.sales: 2 rows older than 2026-01-01 09:00:00 arrived late; run mergus \
             backfill --source erp --table sales --from 2026-01-01 05:00:00"
        ]
    );
}
