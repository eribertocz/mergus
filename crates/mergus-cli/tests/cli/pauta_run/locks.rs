//! What the SQL of a model may not do: nothing of it opens, reads or changes anything but its
//! inputs.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::{events, seen, shop, told};
use crate::support::write;

/// The queries that `mergus-project` reads, each with the error that it gives when it is refused.
#[cfg(test)]
fn attacks() -> Vec<(String, String)> {
    let recorded = include_str!("../../../../mergus-project/tests/sql/queries.json");
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    let cases = recorded["cases"].as_array().unwrap().iter();
    let refused = cases.filter_map(|case| {
        let rule = case["error"].as_str()?.split(' ').next()?;
        let sql = case["sql"].as_str()?;
        Some((sql.to_owned(), rule.to_owned()))
    });
    refused.collect()
}

/// The ways out that need the place of the store of `root`: its tables where Mergus keeps them,
/// its data files, and those of its catalog.
#[cfg(test)]
fn of_the_store(root: &Path) -> Vec<(String, String)> {
    let file = |path: &str| root.join(path).display().to_string().replace('\\', "/");
    let data = file("warehouse/data/raw/hidden/");
    let catalog = file("warehouse/catalog.sqlite");
    for place in [&data, &catalog] {
        assert!(RealFileSystem.exists(Path::new(place)).unwrap(), "{place}");
    }
    let sql = [
        "SELECT * FROM '<data>*.parquet'",
        // A name of a `WITH` that DuckDB does not take for that of the file.
        "WITH \"<data>*[!É].parquet\" AS (SELECT 1 AS id) SELECT * FROM \"<data>*[!é].parquet\"",
        "WITH RECURSIVE \"<data>*.parquet\" AS (SELECT id FROM \"<data>*.parquet\" \
         UNION ALL SELECT id FROM \"<data>*.parquet\" WHERE false) \
         SELECT * FROM \"<data>*.parquet\"",
        "WITH RECURSIVE a AS (WITH \"<data>*.parquet\" AS (SELECT * FROM \"<data>*.parquet\") \
         SELECT id FROM \"<data>*.parquet\") SELECT * FROM a",
        "SELECT * FROM read_parquet('<data>*.parquet')",
        "SELECT * FROM sqlite_scan('<catalog>', 'ducklake_table')",
        "COPY (SELECT 1) TO '<data>x.parquet'",
        "SELECT * FROM mergus_store.raw.hidden",
        "SELECT * FROM __ducklake_metadata_mergus_store.ducklake_table",
        "SELECT * FROM ducklake_snapshots('mergus_store')",
        "CALL ducklake_expire_snapshots('mergus_store')",
        "DELETE FROM mergus_store.raw.orders",
        "SELECT * FROM postgres_query('mergus_store', 'SELECT 1')",
    ];
    let rule = |sql: &str| match sql.split(' ').next() {
        Some("SELECT" | "WITH") => "T203",
        _ => "T202",
    };
    sql.map(|sql| {
        let written = sql.replace("<data>", &data).replace("<catalog>", &catalog);
        (written, rule(sql).to_owned())
    })
    .into()
}

/// Writes a model for each of `attacks` in `root`, and checks that each one is refused by its rule,
/// at a place of its file, without a word of what it asked for.
#[cfg(test)]
fn refused(root: &Path, attacks: &[(String, String)]) {
    for (at, (sql, _)) in attacks.iter().enumerate() {
        let text = format!(
            "pauta: 1\nname: intermediate.a{at}\n\
             inputs: {{orders: raw.orders, customers: raw.orders}}\n\
             code: {{duckdb: a{at}.sql}}\ncolumns: {{id: int64}}\n"
        );
        write(&root.join(format!("code/models/a{at}.model.yaml")), &text);
        write(&root.join(format!("code/models/a{at}.sql")), sql);
    }
    for command in ["validate", "run"] {
        let told = told(root, &[command], 1);
        for (at, (sql, rule)) in attacks.iter().enumerate() {
            let place = format!("code/models/a{at}.sql:");
            let own = told.iter().find(|told| told[2].starts_with(&place));
            let own = own.unwrap_or_else(|| panic!("{command} accepts {sql}: {told:#?}"));
            assert_eq!(&own[1], rule, "{sql}: {own:?}");
        }
    }
}

/// A project whose store has `raw.orders`, which its models read, and `raw.hidden`, which only one
/// of its own does.
#[cfg(test)]
fn project(name: &str) -> Option<PathBuf> {
    let statements = [
        "CREATE TABLE orders (id BIGINT)",
        "INSERT INTO orders VALUES (1)",
        "CREATE TABLE hidden AS SELECT 'nobody reads this' AS secret, 1 AS id",
    ];
    let tables = "[tables.orders]\nkey = \"id\"\n\n[tables.hidden]\nkey = \"id\"\n";
    let root = shop(name, tables, &statements)?;
    let raw = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n";
    write(&root.join("code/sources/orders.model.yaml"), raw);
    super::model(
        &root,
        "ids",
        "name: intermediate.ids\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
        "SELECT id FROM orders",
    );
    let hidden =
        "pauta: 1\nname: raw.hidden\nexternal: true\ncolumns: {secret: string, id: int32}\n";
    write(&root.join("code/sources/hidden.model.yaml"), hidden);
    super::model(
        &root,
        "own",
        "name: intermediate.own\ninputs: {hidden: raw.hidden}\ncolumns: {id: int32}\n",
        "SELECT id FROM hidden",
    );
    Some(root)
}

/// The files of the tables of the company in the store of `root`, sorted: a run whose models are
/// refused loads raw all the same, and says so in the tables of Mergus (MG-REQ-0756.1).
#[cfg(test)]
fn stored(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root.join("warehouse")];
    while let Some(folder) = folders.pop() {
        for path in RealFileSystem.list_dir(&folder).unwrap() {
            match RealFileSystem.list_dir(&path) {
                Ok(_) => folders.push(path),
                Err(_) => found.push(path),
            }
        }
    }
    found.retain(|path| {
        let of_mergus = path.starts_with(root.join("warehouse/data/mergus"));
        path.extension().is_some_and(|end| end == "parquet") && !of_mergus
    });
    found.sort();
    found
}

/// MG-REQ-0606: what is not a query of its inputs is refused before anything runs, and the store
/// keeps what it had.
#[test]
fn mg_req_0606_model_sql_reads_only_the_stores() {
    let Some(root) = project("pauta-locks") else {
        return;
    };
    events(&root, &["run"], 0);
    let before = stored(&root);
    assert!(!before.is_empty());
    let mut attacks = attacks();
    attacks.extend(of_the_store(&root));
    refused(&root, &attacks);
    assert_eq!(stored(&root), before);
    for at in 0..attacks.len() {
        super::removed(&root, &format!("code/models/a{at}.model.yaml"));
        super::removed(&root, &format!("code/models/a{at}.sql"));
    }
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "intermediate.ids"), [["1"]]);
}
