//! MG-REQ-0531: `mergus run` keeps every result in the store, with
//! the real binary on a real DuckLake catalog. The test skips when the DuckDB extensions
//! are not cached and cannot be downloaded and `CI` is unset; in CI it fails instead.

use std::path::Path;

use arrow::array::AsArray;
use mergus_adapter_ducklake::store_catalog;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Database, DatabaseLocation, DuckLakeAccess, Environment, FileSystem, SqlText, quote_identifier,
    sql,
};
use mergus_project::read_configuration;

use crate::new_rows_run::{actions, succeeded};
use crate::support::{declare, has_extensions, mergus, new_project, work_of, write};
use mergus_sim::WrittenModel;

/// Every value of `query`, as text, on the store of `root` attached as `mergus_store`.
#[cfg(test)]
fn in_store(root: &Path, query: &SqlText) -> Vec<Vec<String>> {
    let configuration = read_configuration(&RealFileSystem, root).unwrap();
    let catalog = store_catalog(&configuration.warehouse(root), None).unwrap();
    let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
    let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
    let access = DuckLakeAccess {
        read_only: true,
        snapshot: None,
    };
    session.attach_ducklake(&catalog, &access).unwrap();
    let query = sql!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({query})", query);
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

/// The one row of `mergus.stored` of `model`: the table, the model, the environment, the
/// fingerprint and when it was written.
#[cfg(test)]
fn row(root: &Path, model: &str) -> [String; 5] {
    let query = sql!(
        "SELECT physical, model, environment, fingerprint, written_at \
         FROM mergus_store.mergus.stored"
    );
    let mut rows = in_store(root, &query);
    rows.retain(|row| row[1] == model);
    assert_eq!(rows.len(), 1, "{rows:?}");
    rows[0].clone().try_into().unwrap()
}

/// `model` with `action`, as `plan_ready` gives them.
#[cfg(test)]
fn step(model: &str, action: &str) -> (String, String) {
    (model.to_owned(), action.to_owned())
}

// size: one project over four runs: stored, reused, replaced
#[test]
fn mg_req_0531_stored_intermediates_in_the_store() {
    if !has_extensions() {
        return;
    }
    let root = new_project("stored-intermediates");
    let models = root.join("code/models");
    let doubled = models.join("doubled.sql");
    let (seed, id) = ("raw.seed__codes", ["id: int64"]);
    let double = "SELECT id * 2 AS id FROM codes";
    declare(
        &root,
        &[
            WrittenModel::external(seed, &id),
            WrittenModel::sql(
                "intermediate.codes",
                &[seed],
                &id,
                "SELECT id FROM seed__codes",
            ),
            WrittenModel::sql("gold.sales.doubled", &["intermediate.codes"], &id, double),
        ],
    );
    let both = |action: &str| {
        [
            step("intermediate.codes", action),
            step("gold.sales.doubled", action),
        ]
    };

    // The table is in the schema `intermediate`, with its row, and only it; that of gold has one
    // too.
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    let [table, model, environment, fingerprint, written] = row(&root, "intermediate.codes");
    let hash = table.strip_prefix("codes__").unwrap();
    assert!(
        hash.len() == 8 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "{table}"
    );
    assert_eq!(
        (model.as_str(), environment.as_str()),
        ("intermediate.codes", "prod")
    );
    let ids = |table: &str| {
        in_store(
            &root,
            &sql!(
                "SELECT id FROM mergus_store.intermediate.{table} ORDER BY id",
                table = quote_identifier(table)
            ),
        )
    };
    assert_eq!(ids(&table), [["7"], ["8"]]);
    let [sold, ..] = row(&root, "gold.sales.doubled");
    assert!(sold.starts_with("gold.sales.doubled__"), "{sold}");
    let tables = sql!(
        "SELECT table_name FROM duckdb_tables() WHERE database_name = 'mergus_store' \
                  AND schema_name = 'intermediate' ORDER BY table_name"
    );
    assert_eq!(in_store(&root, &tables), [[table.clone()]]);

    // Nothing changed: it is skipped, and nothing is written of it. Without its candidate, the
    // model that reads it reads the stored table.
    RealFileSystem
        .remove_dir_all(&work_of(&root).join("candidates"))
        .unwrap();
    write(&doubled, "SELECT id * 3 AS id FROM codes");
    // A plan reads the store too.
    let (planned, code, stderr) = mergus(&root, &["plan", "--json"]);
    assert_eq!(code, Some(0), "{planned:?}\n{stderr}");
    let expected = [
        step("intermediate.codes", "skip"),
        step("gold.sales.doubled", "compute"),
    ];
    assert_eq!(actions(&planned), expected);
    assert_eq!(actions(&succeeded(&root)), expected);
    let [same, _, _, still, when] = row(&root, "intermediate.codes");
    assert_eq!((&same, &still, &when), (&table, &fingerprint, &written));

    // A change of its inputs replaces the table and its row together.
    write(&root.join("code/seeds").join("codes.csv"), "id\n9\n");
    assert_eq!(actions(&succeeded(&root)), both("compute"));
    let [same, _, _, other, _] = row(&root, "intermediate.codes");
    assert_eq!(same, table);
    assert_ne!(other, fingerprint);
    assert_eq!(ids(&table), [["9"]]);
}
