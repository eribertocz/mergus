//! MG-REQ-0517: `mergus run`, the real binary on real DuckDB files, reads the sources with
//! `raw = false` in place, in the same run as the seeds it loads into raw. The tests skip
//! when the DuckDB extensions the run loads are not cached and cannot be downloaded and `CI`
//! is unset; in CI they fail instead.

use std::path::Path;

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem, SqlValue, sql};
use mergus_sim::WrittenModel;
use serde_json::Value;

use crate::polars_inputs_run::append;
use crate::support;

use support::{declare, has_extensions, new_project, run, write};

/// The source `name`, with `raw = false`, of the table `sales` of the DuckDB file at
/// `location` under `root`, which holds the sale ids `ids`.
#[cfg(test)]
pub(crate) fn raw_off_source(root: &Path, name: &str, location: &str, ids: &[i64]) {
    let source = format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{location}\"\nraw = false\n\
         \n[tables.sales]\nkey = \"sale_id\"\ndeletes = \"none\"\n"
    );
    write(
        &root.join("code/sources").join(format!("{name}.toml")),
        &source,
    );
    let path = root.join(location);
    RealFileSystem
        .create_dir_all(path.parent().unwrap())
        .unwrap();
    let database = RealDatabase::new(&root.join("cache"));
    let mut file = database.connect(&DatabaseLocation::File(path)).unwrap();
    file.execute(&sql!("CREATE TABLE sales (sale_id BIGINT)"), &[])
        .unwrap();
    for id in ids {
        file.execute(
            &sql!("INSERT INTO sales VALUES (?)"),
            &[SqlValue::Integer(*id)],
        )
        .unwrap();
    }
}

/// The rows the step of `model` wrote, from its `step_finished` event.
#[cfg(test)]
fn rows(events: &[Value], model: &str) -> Value {
    let finished = events
        .iter()
        .find(|event| event["type"] == "step_finished" && event["model"] == model)
        .unwrap_or_else(|| panic!("no step of `{model}`: {events:?}"));
    assert_eq!(finished["status"], "succeeded", "{finished}");
    finished["rows"].clone()
}

#[test]
fn mg_req_0517_cli_run_reads_raw_off_source_in_place() {
    if !has_extensions() {
        return;
    }
    let root = new_project("raw-off-run");
    raw_off_source(&root, "erp", "erp.duckdb", &[1, 2, 3]);
    // One model reads the source in place and raw together, another raw only.
    let both = "SELECT sale_id FROM sales UNION ALL SELECT id FROM seed__codes";
    let (id, seed) = (["id: int64"], "raw.seed__codes");
    declare(
        &root,
        &[
            WrittenModel::external("raw.sales", &["sale_id: int64"]),
            WrittenModel::external(seed, &id),
            WrittenModel::sql(
                "intermediate.both",
                &["raw.sales", seed],
                &["sale_id: int64"],
                both,
            ),
            WrittenModel::sql(
                "intermediate.codes",
                &[seed],
                &id,
                "SELECT id FROM seed__codes",
            ),
        ],
    );
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "intermediate.both"), 5);
    assert_eq!(rows(&events, "intermediate.codes"), 2);
}

#[test]
fn mg_req_0517_raw_off_sources_with_same_file_stem_do_not_collide() {
    if !has_extensions() {
        return;
    }
    let root = new_project("raw-off-stems");
    // Two sources whose files share the stem `erp`, and one whose file is named `raw`.
    raw_off_source(&root, "east", "east/erp.duckdb", &[1, 2]);
    raw_off_source(&root, "west", "west/erp.duckdb", &[3]);
    raw_off_source(&root, "store", "raw.duckdb", &[4]);
    let id = ["sale_id: int64"];
    // Each has a table `sales`, so each says the name of its own (MG-REQ-0387).
    for name in ["east", "west", "store"] {
        let file = root.join("code/sources").join(format!("{name}.toml"));
        append(&file, &format!("name = \"{name}_sales\"\n"));
        declare(
            &root,
            &[WrittenModel::external(&format!("raw.{name}_sales"), &id)],
        );
    }
    let sql = "SELECT sale_id FROM east_sales \
               UNION ALL SELECT sale_id FROM west_sales \
               UNION ALL SELECT sale_id FROM store_sales \
               UNION ALL SELECT id FROM seed__codes";
    let inputs = [
        "raw.east_sales",
        "raw.west_sales",
        "raw.store_sales",
        "raw.seed__codes",
    ];
    declare(
        &root,
        &[
            WrittenModel::external("raw.seed__codes", &["id: int64"]),
            WrittenModel::sql("intermediate.all_ids", &inputs, &id, sql),
        ],
    );
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "intermediate.all_ids"), 6);
}
