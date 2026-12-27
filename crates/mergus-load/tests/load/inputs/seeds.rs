//! Seeds that cannot be loaded, and the row of a `raw_off` extraction (MG-REQ-0645.4,
//! MG-REQ-0517.1).

use arrow::array::{Array, AsArray};
use arrow::datatypes::Int64Type;
use mergus_adapter::StorageAdapter;
use mergus_load::{LOADS, table_loads};
use mergus_ports::CancelToken;

use crate::inputs::PROJECT;
use crate::inputs::world::{self, ERP, World, texts};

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
            ("project.toml", PROJECT),
            ("models/codes.sql", "SELECT code FROM raw.seed__countries"),
        ]);
        world.write("seeds/countries.csv", &bytes);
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
        assert_eq!(world.raw.version(), None);
        let ops = world.ops.version().unwrap();
        let loads = table_loads(&world.ops, &ops, "seed", "countries").unwrap();
        assert_eq!(loads.recorded.len(), 1);
        assert!(loads.ok.is_empty());
        let rows = world.ops.0.lock().unwrap().read_at(LOADS, &ops).unwrap();
        let rows: Vec<_> = rows.map(Result::unwrap).collect();
        assert_eq!(texts(&rows[0], "error_code"), ["MG-0630"]);
    }
}

#[test]
fn mg_req_0517_raw_off_row_has_no_rows_and_no_watermarks() {
    let erp = ERP.replace(
        "kind = \"database\"\n",
        "kind = \"database\"\nraw = false\n",
    );
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", &erp),
        ("models/sales.sql", "SELECT sale_id FROM raw.erp__sales"),
    ]);
    let project = world.read();
    let plan = world::plan(&project, &Default::default());
    for mut extraction in world.inputs(&project, &plan).extractions() {
        extraction(&CancelToken::new()).unwrap();
    }
    let ops = world.ops.version().unwrap();
    let rows = world.ops.0.lock().unwrap().read_at(LOADS, &ops).unwrap();
    let rows: Vec<_> = rows.map(Result::unwrap).collect();
    let row = &rows[0];
    let counted = row
        .column_by_name("rows")
        .unwrap()
        .as_primitive::<Int64Type>();
    assert_eq!(counted.values().to_vec(), [0]);
    for watermark in ["watermark_before", "watermark_after"] {
        assert!(
            row.column_by_name(watermark).unwrap().is_null(0),
            "{watermark}"
        );
    }
}

#[test]
fn mg_req_0704_a_model_reading_changes_extracts_the_table() {
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", ERP),
        (
            "models/history.sql",
            "SELECT sale_id FROM raw.erp__sales__changes",
        ),
    ]);
    // Stage 1 knows the `__changes` of a source that keeps raw (MG-REQ-0667).
    let project = world.read();
    let plan = world::plan(&project, &Default::default());
    let inputs = world.inputs(&project, &plan);
    let columns = &inputs.columns()["raw.erp__sales__changes"];
    assert_eq!(columns.len(), 8);
    assert_eq!(columns, &inputs.columns()["raw.erp__sales"]);
    let mut extractions = inputs.extractions();
    assert_eq!(extractions.len(), 1);
    extractions[0](&CancelToken::new()).unwrap();
    assert!(world.raw.has("erp__sales__changes"));
}

#[test]
fn mg_req_0667_changes_of_a_raw_off_source_are_unknown() {
    let erp = ERP.replace(
        "kind = \"database\"\n",
        "kind = \"database\"\nraw = false\n",
    );
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", &erp),
        (
            "models/history.sql",
            "SELECT sale_id FROM raw.erp__sales__changes",
        ),
    ]);
    let error = world.try_read().unwrap_err();
    assert!(
        format!("{error:?}").contains("UnknownReference"),
        "{error:?}"
    );
}
