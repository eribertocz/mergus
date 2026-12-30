//! MG-REQ-0018, MG-REQ-0532, MG-REQ-0538 and what depends on them, with the real binary: one
//! project in four parts, whose store is one catalog that other programs read without Mergus. The
//! tests skip when the DuckDB extensions are not cached and cannot be downloaded, or when Menura
//! is not on `PATH`, and `CI` is unset; in CI they fail instead.

#![cfg(test)]

mod parts;
mod reading;
mod writers;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use arrow::array::AsArray;
use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
use mergus_ports::{
    Database, DatabaseConnection, DatabaseLocation, EntryKind, Environment, Extension, FileSystem,
    PortError, Process, ProcessCommand, SqlText, quote_literal, quote_qualified, sql,
};
use serde_json::Value;

use crate::new_rows_run::{in_shop, orders_project, shop_source};
use crate::support::{mergus, write};

/// A text of one row of the source, which must be in the store alone.
const PRIVATE: &str = "a private text of a buyer";

/// A project that loads `orders` of a DuckDB file, stores `stg_orders` and publishes
/// `gold.sales.orders`, with `toml` added to its `code/project.toml`.
fn shop(name: &str, toml: &str) -> PathBuf {
    let root = orders_project(name);
    let rows = sql!(
        "INSERT INTO orders SELECT i, 10 * i, {remark} FROM range(1, 201) r(i)",
        remark = quote_literal(PRIVATE)
    );
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT, remark VARCHAR)",
            rows.as_str(),
        ],
    );
    shop_source(&root, "key = \"order_id\"\ndeletes = \"none\"\n");
    write(
        &root.join("code/models/mergus.toml"),
        "[stg_orders]\nmaterialize = true\n",
    );
    add(&root, toml);
    root
}

/// Adds `toml` to `code/project.toml` of `root`.
fn add(root: &Path, toml: &str) {
    let path = root.join("code/project.toml");
    let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
    write(&path, &format!("{text}\n{toml}"));
}

/// The events of `mergus <args>` in `root`, which succeeds.
fn done(root: &Path, args: &[&str]) -> Vec<Value> {
    let (events, code, stderr) = ran(root, args);
    assert_eq!(code, Some(0), "{args:?}: {events:#?}\n{stderr}");
    events
}

/// What `mergus <args> --json` printed in `root`.
fn ran(root: &Path, args: &[&str]) -> (Vec<Value>, Option<i32>, String) {
    let mut all = args.to_vec();
    all.push("--json");
    mergus(root, &all)
}

/// The code and the message of the errors of `mergus <args>` in `root`, which fails.
fn refused(root: &Path, args: &[&str]) -> Vec<(String, String)> {
    let (events, code, stderr) = ran(root, args);
    assert_ne!(code, Some(0), "{args:?}: {events:#?}\n{stderr}");
    told(&events, "error")
}

/// The code and the message of the diagnostics of `events` with `severity`.
fn told(events: &[Value], severity: &str) -> Vec<(String, String)> {
    let text = |event: &Value, key: &str| event[key].as_str().unwrap().to_owned();
    let found = events
        .iter()
        .filter(|event| event["type"] == "diagnostic" && event["severity"] == severity);
    found
        .map(|event| (text(event, "code"), text(event, "message")))
        .collect()
}

/// Every file under `folder`, by its path relative to it, with its bytes.
fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for path in RealFileSystem.list_dir(&next).unwrap() {
            if RealFileSystem.entry(&path).unwrap().kind == EntryKind::Directory {
                folders.push(path);
            } else {
                let name = path.strip_prefix(folder).unwrap().display().to_string();
                found.insert(name.replace('\\', "/"), RealFileSystem.read(&path).unwrap());
            }
        }
    }
    found
}

/// Whether a file of `files` holds `text`.
fn holds(files: &BTreeMap<String, Vec<u8>>, text: &str) -> bool {
    files.values().any(|bytes| {
        bytes
            .windows(text.len())
            .any(|part| part == text.as_bytes())
    })
}

/// The lines that `mergus catalog open` writes for the store of `root`.
fn opening(root: &Path) -> Vec<String> {
    let command = ProcessCommand {
        program: env!("CARGO_BIN_EXE_mergus").to_owned(),
        args: vec!["catalog".to_owned(), "open".to_owned()],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    };
    let output = RealProcess.run(&command).unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.code, Some(0), "{text}");
    let (duckdb, python) = text.split_once("# Python\n").unwrap();
    assert!(python.contains("import duckdb"), "{text}");
    let lines = duckdb
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("--"));
    lines.map(str::to_owned).collect()
}

/// A program that is not Mergus: a DuckDB of its own, where `opening` opened the store.
struct Reader(Box<dyn DatabaseConnection>);

impl Reader {
    fn open(opening: &[String]) -> Result<Self, PortError> {
        // The extensions are those that the tests already have.
        let database = RealDatabase::new(&RealEnvironment.cache_dir().unwrap());
        let mut session = database.connect(&DatabaseLocation::InMemory)?;
        for extension in [Extension::DuckLake, Extension::Sqlite, Extension::Httpfs] {
            session.load_extension(extension)?;
        }
        for line in opening.iter().filter(|line| !line.starts_with("INSTALL")) {
            session.execute(&SqlText::external(line.as_str()), &[])?;
        }
        Ok(Self(session))
    }

    /// The first two columns of `sql`, as text.
    fn rows(&mut self, query: &str) -> Result<Vec<(String, String)>, PortError> {
        let query = SqlText::external(query);
        let query = sql!("SELECT COLUMNS(*)::VARCHAR FROM ({query})", query);
        let batches = self.0.query_arrow(&query, &[])?;
        let mut rows = Vec::new();
        for batch in &batches {
            let column = |at: usize| batch.column(at).as_string::<i32>().clone();
            let (first, second) = (column(0), column(1));
            rows.extend(
                (0..batch.num_rows())
                    .map(|row| (first.value(row).to_owned(), second.value(row).to_owned())),
            );
        }
        Ok(rows)
    }

    /// The rows of each table and view of the store, by its name with its schema.
    fn tables(&mut self) -> Result<BTreeMap<String, u64>, PortError> {
        let names = self.rows(
            "SELECT schema_name, table_name FROM duckdb_tables() WHERE database_name = 'store' \
             UNION ALL SELECT schema_name, view_name FROM duckdb_views() \
             WHERE database_name = 'store' AND NOT internal",
        )?;
        let mut tables = BTreeMap::new();
        for (schema, table) in names {
            let of = quote_qualified(&["store", &schema, &table]);
            let count = sql!("SELECT count(*), 0 FROM (SELECT * FROM {of})", of);
            let count = self.rows(count.as_str())?;
            tables.insert(format!("{schema}.{table}"), count[0].0.parse().unwrap());
        }
        Ok(tables)
    }
}
