//! MG-REQ-0526: `mergus run` keeps an intermediate with `materialize = true` in the raw store,
//! with the real binary on a real DuckLake catalog. The test skips when the DuckDB extensions
//! are not cached and cannot be downloaded and `CI` is unset; in CI it fails instead.

use std::path::Path;

use arrow::array::AsArray;
use mergus_adapter_ducklake::{Zone, zone_storage};
use mergus_load::raw_catalog;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeAccess, Environment, FileSystem, quote_identifier,
};
use mergus_project::read_configuration;
use serde_json::Value;

use crate::new_rows_run::{actions, succeeded};
use crate::support::{has_extensions, mergus, new_project, run, write};

/// Every value of `query`, as text, on the raw catalog of `root` attached as `raw`: it is
/// attached encrypted, so an unencrypted one fails.
#[cfg(test)]
fn in_raw(root: &Path, query: &str) -> Vec<Vec<String>> {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let zones = zone_storage(&configuration);
    let raw = zones.iter().find(|zone| zone.zone == Zone::Raw).unwrap();
    let catalog = raw_catalog(&RealFileSystem, raw, root, None).unwrap();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    session
        .attach_ducklake_encrypted(&catalog, &access)
        .unwrap();
    // sql: identifiers quoted by quote_identifier
    let query = format!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({query})");
    let mut rows = Vec::new();
    for batch in session.query_arrow(&query, &[]).unwrap() {
        for row in 0..batch.num_rows() {
            let columns = batch.columns().iter();
            rows.push(
                columns
                    .map(|column| column.as_string::<i32>().value(row).to_owned())
                    .collect(),
            );
        }
    }
    rows
}

/// The one row of `intermediate.mergus_stored`: the table, the model, the environment, the
/// fingerprint and when it was used.
#[cfg(test)]
fn row(root: &Path) -> [String; 5] {
    let rows = in_raw(
        root,
        "SELECT physical, model, environment, fingerprint, used_at FROM raw.intermediate.mergus_stored",
    );
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0].clone().try_into().unwrap()
}

/// `model` with `action`, as `plan_ready` gives them.
#[cfg(test)]
fn step(model: &str, action: &str) -> (String, String) {
    (model.to_owned(), action.to_owned())
}

// size: one project over four runs: stored, reused, replaced, then without a raw store
#[test]
fn mg_req_0526_stored_intermediates_in_raw_store() {
    if !has_extensions() {
        return;
    }
    let root = new_project("stored-intermediates");
    // The test reads the raw store from its own directory, not from that of the project.
    let toml = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    let lake = format!("location = '{}'", root.join("lake").join("raw").display());
    write(&toml, &text.replace("location = \"lake/raw\"", &lake));
    let models = root.join("models");
    let (codes, doubled) = (models.join("codes.sql"), models.join("doubled.sql"));
    write(&codes, "SELECT id FROM raw.seed__codes");
    write(&doubled, "SELECT id * 2 AS id FROM codes");
    write(&models.join("mergus.toml"), "[codes]\nmaterialize = true\n");
    let both = |action: &str| [step("codes", action), step("doubled", action)];

    // 1, 2. The table is in the schema `intermediate`, with its row, and only it.
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    let [table, model, environment, fingerprint, used] = row(&root);
    let hash = table.strip_prefix("codes__").unwrap();
    assert!(
        hash.len() == 8 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{table}"
    );
    assert_eq!((model.as_str(), environment.as_str()), ("codes", "prod"));
    let ids = |table: &str| {
        in_raw(
            &root,
            &format!(
                // sql: identifiers quoted by quote_identifier
                "SELECT id FROM raw.intermediate.{} ORDER BY id",
                quote_identifier(table)
            ),
        )
    };
    assert_eq!(ids(&table), [["7"], ["8"]]);
    let tables = "SELECT table_name FROM duckdb_tables() WHERE database_name = 'raw' \
                  AND schema_name = 'intermediate' ORDER BY table_name";
    assert_eq!(
        in_raw(&root, tables),
        [[table.clone()], ["mergus_stored".to_owned()]]
    );

    // 3. Nothing changed: it is skipped, and its use is recorded. Without its candidate, the
    // model that reads it reads the stored table.
    let work = root.join(".mergus").join("work");
    RealFileSystem
        .remove_dir_all(&work.join("candidates"))
        .unwrap();
    write(&doubled, "SELECT id * 3 AS id FROM codes");
    // A plan reads the raw store too, and uses nothing.
    let (planned, code, stderr) = mergus(&root, &["plan", "--json"]);
    assert_eq!(code, Some(0), "{planned:?}\n{stderr}");
    let expected = [step("codes", "skip"), step("doubled", "compute")];
    assert_eq!(actions(&planned), expected);
    assert_eq!(row(&root)[4], used);
    assert_eq!(actions(&succeeded(&root)), expected);
    let [same, _, _, still, later] = row(&root);
    assert_eq!((&same, &still), (&table, &fingerprint));
    assert!(later > used, "{later} {used}");

    // A change of its inputs replaces the table and its row together.
    write(&root.join("seeds").join("codes.csv"), "id\n9\n");
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    let [same, _, _, other, _] = row(&root);
    assert_eq!(same, table);
    assert_ne!(other, fingerprint);
    assert_eq!(ids(&table), [["9"]]);

    // 7. Without a raw store the run fails: it never goes on as if the table were stored.
    let seed = "[seeds.codes]\ncolumns = { id = \"BIGINT\" }\n";
    write(&toml, &format!("name = \"sales\"\n\n{seed}"));
    write(&codes, "SELECT 1 AS id");
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let codes: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
        .map(|event| &event["code"])
        .collect();
    assert_eq!(codes, ["MG-0709"]);
}
