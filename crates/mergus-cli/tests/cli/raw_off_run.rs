//! MG-REQ-0517: `mergus run`, the real binary on real DuckDB files, reads the sources with
//! `raw = false` in place, in the same run as the seeds it loads into raw. The tests skip
//! when the DuckDB extensions the run loads are not cached and cannot be downloaded and `CI`
//! is unset; in CI they fail instead.

use std::path::Path;

use mergus_ports::real::{RealDatabase, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, FileSystem, SqlValue, sql};
use serde_json::Value;

use crate::support;

use support::{has_extensions, new_project, run, write};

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
    let both = "SELECT sale_id FROM raw.erp__sales UNION ALL SELECT id FROM raw.seed__codes";
    write(&root.join("code/models").join("both.sql"), both);
    let codes = "SELECT id FROM raw.seed__codes";
    write(&root.join("code/models").join("codes.sql"), codes);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "both"), 5);
    assert_eq!(rows(&events, "codes"), 2);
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
    let sql = "SELECT sale_id FROM raw.east__sales \
               UNION ALL SELECT sale_id FROM raw.west__sales \
               UNION ALL SELECT sale_id FROM raw.store__sales \
               UNION ALL SELECT id FROM raw.seed__codes";
    write(&root.join("code/models").join("all_ids.sql"), sql);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    assert_eq!(rows(&events, "all_ids"), 6);
}
