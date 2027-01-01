//! Models written in Pauta, through the real binary on real DuckDB files: what each rule of a
//! declaration, of its names and of its SQL does to a run. The tests skip when the DuckDB
//! extensions are not cached and cannot be downloaded and `CI` is unset.

mod breaking;
mod conformance;
mod declared;
mod examples;
mod kept;
mod layers;
mod locks;
mod names;
mod renames;
mod sql;
mod trust;

use std::path::{Path, PathBuf};

use mergus_ports::real::RealFileSystem;
use mergus_ports::{DatabaseConnection, FileSystem, SqlText};
use serde_json::Value;

use crate::new_rows_run::in_shop;
use crate::support::{has_extensions, mergus, new_project, store_of, texts, write};

/// A new project for the test `name` whose connection `shop` loads what `tables` of its file, a
/// line of `code/sources/shop.toml` each, says; `None` skips the test.
#[cfg(test)]
fn shop(name: &str, tables: &str, statements: &[&str]) -> Option<PathBuf> {
    let root = has_extensions().then(|| new_project(name))?;
    source(&root, "shop", tables);
    in_shop(&root, statements);
    Some(root)
}

/// The connection `name` of `root`, which loads `tables` of `shop.duckdb`.
#[cfg(test)]
fn source(root: &Path, name: &str, tables: &str) {
    let text =
        format!("kind = \"database\"\nengine = \"duckdb\"\nlocation = \"shop.duckdb\"\n\n{tables}");
    write(&root.join(format!("code/sources/{name}.toml")), &text);
}

/// Writes the declaration `text`, after its version, in the file `<path>.model.yaml` of the
/// models of `root`, and `sql` beside it.
#[cfg(test)]
fn model(root: &Path, path: &str, text: &str, sql: &str) {
    let path = root.join("code/models").join(path);
    let file = path.file_name().unwrap().to_str().unwrap().to_owned();
    let code = path.with_file_name(format!("{file}.sql"));
    write(&code, sql);
    let text = format!("pauta: 1\n{text}code: {{duckdb: '{file}.sql'}}\n");
    write(&path.with_file_name(format!("{file}.model.yaml")), &text);
}

/// Writes the declaration of the loaded table `raw.<name>` of `root`, with `columns`.
#[cfg(test)]
fn external(root: &Path, name: &str, columns: &str) {
    let text = format!("pauta: 1\nname: raw.{name}\nexternal: true\ncolumns: {{{columns}}}\n");
    write(&root.join(format!("code/sources/{name}.model.yaml")), &text);
}

/// Removes the file or the folder at `path` of `root`.
#[cfg(test)]
fn removed(root: &Path, path: &str) {
    let path = root.join(path);
    let done = RealFileSystem.remove_file(&path);
    done.or_else(|_| RealFileSystem.remove_dir_all(&path))
        .unwrap();
}

/// The events of `mergus <args> --json` in `root`, which ends with `exit`.
#[cfg(test)]
fn events(root: &Path, args: &[&str], exit: i32) -> Vec<Value> {
    let mut all = args.to_vec();
    all.push("--json");
    let (events, code, stderr) = mergus(root, &all);
    let said = events.iter().filter(|event| event["type"] == "diagnostic");
    let said: Vec<_> = said
        .map(|event| (&event["rule"], &event["message"]))
        .collect();
    assert_eq!(code, Some(exit), "{args:?}: {said:#?}\n{stderr}");
    events
}

/// The diagnostics of `mergus <args> --json` in `root`, which ends with `exit`: of each its code,
/// its rule of Pauta, the file and the line, and its message.
#[cfg(test)]
fn told(root: &Path, args: &[&str], exit: i32) -> Vec<[String; 4]> {
    let events = events(root, args, exit);
    let own = events.iter().filter(|event| event["type"] == "diagnostic");
    own.map(|event| {
        let text = |value: &Value| value.as_str().unwrap_or("-").to_owned();
        let place = &event["location"];
        let line = place["line"].as_i64();
        let line = line.map_or_else(|| "-".to_owned(), |line| line.to_string());
        [
            text(&event["code"]),
            text(&event["rule"]),
            format!("{}:{line}", text(&place["file"])),
            text(&event["message"]),
        ]
    })
    .collect()
}

/// The rows that `mergus preview <table>` gives in `root`, sorted, `NULL` for one that is not
/// there.
#[cfg(test)]
fn seen(root: &Path, table: &str) -> Vec<Vec<String>> {
    let events = events(root, &["preview", table], 0);
    let preview = &events.last().unwrap()["result"]["preview"];
    let cells = |row: Vec<Option<String>>| {
        let cells = row.into_iter();
        cells
            .map(|cell| cell.unwrap_or_else(|| "NULL".to_owned()))
            .collect()
    };
    let mut rows: Vec<Vec<String>> = texts(preview).into_iter().map(cells).collect();
    rows.sort();
    rows
}

/// The one number that `query` gives in the store of `root`, which DuckDB alone reads.
#[cfg(test)]
fn number(root: &Path, query: &str) -> i64 {
    let (mut session, alias) = store_of(root);
    session
        .execute(&SqlText::external(format!("USE \"{alias}\"")), &[])
        .unwrap();
    first(session.as_mut(), query)
}

/// The first number of the rows of `query`.
#[cfg(test)]
fn first(session: &mut dyn DatabaseConnection, query: &str) -> i64 {
    use arrow::array::AsArray as _;
    use arrow::compute::cast;
    use arrow::datatypes::{DataType, Int64Type};

    let query = SqlText::external(query.to_owned());
    let rows = session.query_arrow(&query, &[]).unwrap();
    let number = cast(rows[0].column(0), &DataType::Int64).unwrap();
    number.as_primitive::<Int64Type>().value(0)
}

/// The first two cells of each of `told`: its code and its rule.
#[cfg(test)]
fn rules(told: &[[String; 4]]) -> Vec<(&str, &str)> {
    let told = told.iter();
    told.map(|[code, rule, ..]| (code.as_str(), rule.as_str()))
        .collect()
}

/// The commit of Pauta that `vendor/pauta/SOURCE` says.
#[cfg(test)]
fn vendored() -> String {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vendor/pauta/SOURCE");
    let source = String::from_utf8(RealFileSystem.read(&source).unwrap()).unwrap();
    let mut lines = source.lines();
    let commit = lines.find_map(|line| line.strip_prefix("commit "));
    commit.unwrap().to_owned()
}

/// What is wrong in a declaration or in its code, how it is told and with which exit code.
/// In `declaration` and `sql`, a model that reads `raw.orders`, whose columns are `id` and `day`.
#[cfg(test)]
struct Wrong {
    declaration: &'static str,
    sql: &'static str,
    told: (&'static str, &'static str, &'static str),
    exit: i32,
}

/// One for each code of an error of Pauta, before and while a model runs.
#[cfg(test)]
const WRONG: [Wrong; 8] = [
    // T0: a field that Pauta does not have, by its line.
    Wrong {
        declaration: "name: gold.a\ncolumns: {id: int64}\nrefresh: full\n",
        sql: "SELECT 1 AS id",
        told: ("MG-0658", "T0", "code/models/a.model.yaml:4"),
        exit: 1,
    },
    // T1: an input that nothing declares.
    Wrong {
        declaration: "name: gold.a\ninputs:\n  x: gold.missing\ncolumns: {id: int64}\n",
        sql: "SELECT id FROM x",
        told: ("MG-0659", "T101", "code/models/a.model.yaml:4"),
        exit: 1,
    },
    // T2 of the code: a whole name, which is a former form.
    Wrong {
        declaration: "name: gold.a\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
        sql: "SELECT id\nFROM raw.orders",
        told: ("MG-0661", "T203", "code/models/a.sql:2"),
        exit: 1,
    },
    // Extensions are for others, and one that is needed is not known.
    Wrong {
        declaration: "name: gold.a\ncolumns: {id: int64}\nrequires: [com.other]\nextensions: {com.other: {a: 1}}\n",
        sql: "SELECT 1::BIGINT AS id",
        told: ("MG-0661", "T211", "code/models/a.model.yaml:4"),
        exit: 1,
    },
    Wrong {
        declaration: "name: gold.a\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\nkey: [id]\n",
        sql: "SELECT id FROM orders UNION ALL SELECT id FROM orders",
        told: ("MG-0660", "T207", "-:-"),
        exit: 2,
    },
    Wrong {
        declaration: "name: gold.a\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\nkey: []\n",
        sql: "SELECT id FROM orders",
        told: ("MG-0660", "T207", "-:-"),
        exit: 2,
    },
    Wrong {
        declaration: "name: gold.a\ninputs: {orders: raw.orders}\ncolumns:\n  id: {type: int64, required: true}\n",
        sql: "SELECT nullif(id, 1) AS id FROM orders",
        told: ("MG-0660", "T206", "-:-"),
        exit: 2,
    },
    Wrong {
        declaration: "name: gold.a\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
        sql: "SELECT id, day FROM orders",
        told: ("MG-0661", "T204", "-:-"),
        exit: 1,
    },
];

// size: one project, and each error of a model of it
/// Every error of Pauta has its rule, its code and its exit code, and nothing runs when one is
/// known before.
#[test]
fn mg_req_0600_model_is_what_pauta_says() {
    let version = events(Path::new("."), &["--version"], 0);
    assert_eq!(version[0]["pauta"]["commit"], vendored());

    let statements = [
        "CREATE TABLE orders (id BIGINT, day DATE)",
        "INSERT INTO orders VALUES (1, '2026-01-01'), (2, NULL)",
    ];
    let Some(root) = shop(
        "pauta-errors",
        "[tables.orders]\nkey = \"id\"\n",
        &statements,
    ) else {
        return;
    };
    let raw = "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64, day: date}\n";
    write(&root.join("code/sources/orders.model.yaml"), raw);
    // One that has nothing wrong is computed only when the whole project has nothing wrong.
    let fine = "name: intermediate.fine\ncolumns: {id: int32}\n\
                extensions: {com.other: {anything: [1, 2]}}\n";
    model(&root, "fine", fine, "SELECT 1 AS id");
    for wrong in &WRONG {
        model(&root, "a", wrong.declaration, wrong.sql);
        let events = events(&root, &["run"], wrong.exit);
        let told = told(&root, &["run"], wrong.exit);
        let (code, rule, place) = wrong.told;
        let found = told.iter().find(|found| found[0] == code);
        let [_, own, at, message] = found.unwrap_or_else(|| panic!("{code}: {told:?}"));
        assert!(own.starts_with(rule), "{rule}: {own} {message}");
        assert!(message.contains(own.as_str()), "{own}: {message}");
        if place != "-:-" {
            assert_eq!(at, place, "{message}");
            let stepped = events.iter().any(|event| event["type"] == "step_started");
            assert!(!stepped, "{rule}: a model ran");
        }
    }
    removed(&root, "code/models/a.model.yaml");
    removed(&root, "code/models/a.sql");
    events(&root, &["validate"], 0);

    // The forms that a model had before.
    for (path, text, code, says) in [
        (
            "code/models/loose.sql",
            "SELECT 1 AS id",
            "MG-0662",
            "name: intermediate.loose",
        ),
        ("code/functions/tax.sql", "SELECT 1", "MG-0662", "DuckDB"),
        ("code/macros/tax.sql", "SELECT 1", "MG-0662", "DuckDB"),
        (
            "code/models/mergus.toml",
            "[fine]\nrefresh = \"full\"\n",
            "MG-0304",
            "refresh",
        ),
        (
            "code/models/mergus.toml",
            "[fine]\nkey = \"id\"\n",
            "MG-0304",
            "`key`",
        ),
    ] {
        write(&root.join(path), text);
        let told = told(&root, &["validate"], 1);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0][0], code, "{told:?}");
        assert!(told[0][2].starts_with(path), "{told:?}");
        assert!(told[0][3].contains(says), "{told:?}");
        removed(&root, path);
    }
    events(&root, &["validate"], 0);
}
