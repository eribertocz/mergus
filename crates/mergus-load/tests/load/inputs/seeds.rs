//! Seeds that cannot be loaded, and the row of a `raw_off` extraction (MG-REQ-0645.4,
//! MG-REQ-0517.1).

use mergus_adapter::StorageAdapter;
use mergus_load::{LOADS, table_loads};
use mergus_ports::CancelToken;

use crate::inputs::PROJECT;
use crate::inputs::world::{self, ERP, World, texts};

// size: one seed that fails, the message it gives, and the load recorded
#[test]
fn mg_req_0645_seed_that_cannot_be_loaded_fails_with_its_line() {
    let cases = [
        ("code,population\nPE,34000000\nBO,many\n", "line 3"),
        ("code,population\nPE\n", "line 2: the record has 1 values"),
        (
            "code,population\nPE,\"34\n",
            "line 2: a quoted value is never closed",
        ),
        (
            "code,population\nPE,1\n\u{ff}",
            "line 3: the file is not UTF-8",
        ),
    ];
    for (csv, expected) in cases {
        let bytes: Vec<u8> = if expected.contains("UTF-8") {
            let mut bytes = csv.replace('\u{ff}', "").into_bytes();
            bytes.push(0xff);
            bytes
        } else {
            csv.as_bytes().to_vec()
        };
        let world = World::new(&[
            ("code/project.toml", PROJECT),
            (
                "code/sources/seed__countries.model.yaml",
                "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
                 columns: {code: string, population: int64}\n",
            ),
            (
                "code/models/codes.model.yaml",
                "pauta: 1\nname: intermediate.codes\n\
                 inputs: {seed__countries: raw.seed__countries}\ncode: {duckdb: codes.sql}\n\
                 columns: {code: string}\n",
            ),
            ("code/models/codes.sql", "SELECT code FROM seed__countries"),
        ]);
        world.write("code/seeds/countries.csv", &bytes);
        let failure = world.try_extract().unwrap_err();
        assert_eq!(failure.code, Some("MG-0630"), "{expected}: {failure:?}");
        assert!(
            failure.message.to_string().contains("seed `countries`"),
            "{failure:?}"
        );
        assert!(
            failure.message.to_string().contains(expected),
            "{expected}: {failure:?}"
        );

        // Nothing is written to raw, and the load is recorded failed.
        assert!(!world.store.has("raw.seed__countries"));
        let ops = world.store.version().unwrap();
        let loads = table_loads(&world.store, &ops, "seed", "countries").unwrap();
        assert_eq!(loads.recorded.len(), 1);
        assert!(loads.ok.is_empty());
        let rows = world.store.0.lock().unwrap().read_at(LOADS, &ops).unwrap();
        let rows: Vec<_> = rows.map(Result::unwrap).collect();
        assert_eq!(texts(&rows[0], "error_code"), ["MG-0630"]);
    }
}

#[test]
fn mg_req_0704_a_model_reading_changes_extracts_the_table() {
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", ERP),
        (
            "code/sources/sales__changes.model.yaml",
            "pauta: 1\nname: raw.sales__changes\nexternal: true\n\
             columns: {id: int64, sale_id: int64}\n",
        ),
        (
            "code/models/history.model.yaml",
            "pauta: 1\nname: intermediate.history\ninputs: {sales__changes: raw.sales__changes}\n\
             code: {duckdb: history.sql}\ncolumns: {sale_id: int64}\n",
        ),
        (
            "code/models/history.sql",
            "SELECT sale_id FROM sales__changes",
        ),
    ]);
    // Stage 1 knows the `__changes` of a source that keeps raw (MG-REQ-0667).
    let project = world.read();
    let plan = world::plan(&project, &Default::default());
    let inputs = world.inputs(&project, &plan);
    let columns = &inputs.columns()["raw.sales__changes"];
    assert_eq!(columns.len(), 8);
    assert_eq!(columns, &inputs.columns()["raw.sales"]);
    let mut extractions = inputs.extractions();
    assert_eq!(extractions.len(), 1);
    extractions[0](&CancelToken::new()).unwrap();
    assert!(world.store.has("raw.sales__changes"));
}
