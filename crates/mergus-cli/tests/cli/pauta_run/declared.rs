//! `mergus declare` and the first load write the declaration of a table, and never change one by
//! themselves (MG-REQ-0609).

use std::path::Path;

use mergus_ports::FileSystem as _;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::{events, model, removed, seen, shop, told};
use crate::new_rows_run::in_shop;
use crate::support::write;

/// The text of the file at `path` of `root`; empty when it is not there.
#[cfg(test)]
fn text(root: &Path, path: &str) -> String {
    let bytes = RealFileSystem.read(&root.join(path)).unwrap_or_default();
    String::from_utf8(bytes).unwrap().replace("\r\n", "\n")
}

/// What `mergus declare <args> --json` said that it drafted in `root`, and whether it wrote it.
#[cfg(test)]
fn drafted(root: &Path, args: &[&str]) -> Value {
    let args: Vec<&str> = std::iter::once("declare")
        .chain(args.iter().copied())
        .collect();
    let events = events(root, &args, 0);
    events.last().unwrap()["result"]["declared"].clone()
}

const ORDERS: &str = "code/sources/orders.model.yaml";
const CLEAN: &str = "code/models/clean.model.yaml";

/// Ten columns of every kind, one of them with a name that Pauta does not take, and one of persons.
#[cfg(test)]
const TABLES: [&str; 2] = [
    "CREATE TABLE orders AS SELECT 1::BIGINT AS id, DATE '2026-01-01' AS \"Order Date\", \
     'a@b.c' AS email, 3.5::DECIMAL(10,2) AS amount, 'x' AS note, true AS paid, 1::INT AS qty, \
     TIMESTAMP '2026-01-01' AS made, 2.5::DOUBLE AS weight, 'k' AS kind",
    "CREATE TABLE customers AS SELECT 1::BIGINT AS id, 'north' AS zone",
];

const SOURCE: &str = "[tables.orders]\nkey = \"id\"\n\n[tables.customers]\nkey = \"id\"\n\n\
                      [pii]\n\"orders.email\" = { allow = true, reason = \"a test\" }\n";

const LOADED: &str = "pauta: 1\nname: raw.orders\nexternal: true\nkey: [id]\ncolumns:\n  \
                      id: int64\n  Order_Date: {type: date, description: \"Order Date\"}\n  \
                      email: {type: string, personal_data: true}\n  amount: \"decimal(10,2)\"\n  \
                      note: string\n  paid: boolean\n  qty: int32\n  made: timestamp\n  \
                      weight: float64\n  kind: string\n";

const DRAFTED: &str = "pauta: 1\nname: intermediate.clean\ncode: {duckdb: clean.sql}\n\
                       stored: false\ninputs:\n  orders: raw.orders\ncolumns:\n  id: int64\n  \
                       Order_Date: date\n  amount: \"decimal(10,2)\"\n  note: string\n  \
                       paid: boolean\n  qty: int32\n  made: timestamp\n  weight: float64\n  \
                       kind: string\n  twice: int64\n";

// size: one project, from its first load to a source that changes
#[test]
fn mg_req_0609_declaration_drafted_and_never_changed_alone() {
    let Some(root) = shop("pauta-declared", SOURCE, &TABLES) else {
        return;
    };
    let sql = "SELECT id, Order_Date, amount, note, paid, qty, made, weight, kind, \
               2 * id AS twice FROM orders";
    write(&root.join("code/models/clean.sql"), sql);

    // .6 What nothing says is not guessed: the table was never loaded.
    let refused = told(&root, &["declare", "intermediate.clean"], 2);
    assert_eq!(refused[0][0], "MG-0664");
    assert!(refused[0][3].contains("`raw.orders` was never loaded"));
    assert_eq!(text(&root, CLEAN), "");
    removed(&root, "code/models/clean.sql");

    // .4 The first load writes the declaration of the table that a model reads, and only it.
    model(
        &root,
        "first",
        "name: gold.first\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
        "SELECT id FROM orders",
    );
    events(&root, &["run"], 0);
    assert_eq!(text(&root, ORDERS), LOADED);
    assert_eq!(text(&root, "code/sources/customers.model.yaml"), "");
    assert_eq!(seen(&root, "gold.first"), [["1"]]);

    // .1, .2 The draft of a model of ten columns, tried first and then written.
    write(&root.join("code/models/clean.sql"), sql);
    let tried = drafted(&root, &["intermediate.clean", "--dry-run"]);
    assert_eq!(tried["written"], false);
    assert_eq!(text(&root, CLEAN), "");
    let wrote = drafted(&root, &["code/models/clean.sql"]);
    assert_eq!(wrote["written"], true);
    assert_eq!(wrote["files"], tried["files"]);
    assert_eq!(text(&root, CLEAN), DRAFTED);
    // .6 What it does not know it says.
    let unknown = wrote["unknown"].to_string();
    assert!(unknown.contains("key"), "{unknown}");
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "intermediate.clean")[0].len(), 10);

    // .1 Two tables of one name: without a terminal it is an error that lists them.
    write(
        &root.join("code/models/customers.sql"),
        "SELECT id, zone FROM customers",
    );
    drafted(&root, &["code/models/customers.sql"]);
    assert!(text(&root, "code/sources/customers.model.yaml").contains("zone: string"));
    let report = "code/models/gold/report.sql";
    write(&root.join(report), "SELECT id, zone FROM customers");
    let refused = told(&root, &["declare", report], 2);
    for table in ["`intermediate.customers`", "`raw.customers`"] {
        assert!(refused[0][3].contains(table), "{refused:?}");
    }
    chosen(&root, report);

    // .5 A source with a new column: the declaration is as the person left it until they agree.
    let own = "# mine\npauta: 1\nname: raw.orders   # the shop\nexternal: true\ncolumns:\n  \
               id: int64\n  note: {type: string, description: \"kept\"}\n  \
               email: {type: string, personal_data: true}\n  Order_Date: date\n  \
               amount: 'decimal(10,2)'\n  paid: boolean\n  qty: int32\n  made: timestamp\n  \
               weight: float64\n  kind: string\n\
               key: [id]\nextensions: {com.other: {colour: red}}\n";
    write(&root.join(ORDERS), own);
    in_shop(
        &root,
        &["ALTER TABLE orders ADD COLUMN city VARCHAR DEFAULT 'x'"],
    );
    events(&root, &["run"], 0);
    assert_eq!(text(&root, ORDERS), own, "a load changes no declaration");
    let refused = told(&root, &["declare", "raw.orders"], 1);
    assert_eq!(refused[0][0], "MG-1317");
    assert_eq!(text(&root, ORDERS), own);
    let tried = drafted(&root, &["raw.orders", "--dry-run"]);
    let wrote = drafted(&root, &["raw.orders", "--yes"]);
    assert_eq!(wrote["files"], tried["files"]);
    let lines = wrote["files"][0]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1, "{lines:?}");
    let with_city = own.replace("  kind: string\n", "  kind: string\n  city: string\n");
    assert_eq!(text(&root, ORDERS), with_city);
    let nothing = drafted(&root, &["raw.orders"]);
    assert_eq!(nothing["files"], Value::Array(Vec::new()));
    events(&root, &["run"], 0);
}

/// A person at a terminal says which of two tables the name in the code at `report` is.
#[cfg(test)]
#[cfg(target_os = "linux")]
fn chosen(root: &Path, report: &str) {
    use mergus_ports::real::RealProcess;
    use mergus_ports::{Process as _, ProcessCommand};

    let declare = format!("{} declare {report}", env!("CARGO_BIN_EXE_mergus"));
    let asked = format!("printf 'raw.customers\\n' | script -qec '{declare}' /dev/null");
    let output = RealProcess.run(&ProcessCommand {
        program: "sh".to_owned(),
        args: vec!["-c".to_owned(), asked],
        current_dir: Some(root.to_path_buf()),
        env: Vec::new(),
        clear_env: false,
    });
    let output = output.unwrap();
    let shown = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.code, Some(0), "{shown}");
    assert!(shown.contains("Which one?"), "{shown}");
    let declaration = text(root, "code/models/gold/report.model.yaml");
    assert!(
        declaration.contains("  customers: raw.customers\n"),
        "{declaration}"
    );
    // A table of gold says nothing of `stored`.
    assert!(!declaration.contains("stored"), "{declaration}");
}

/// Only Linux has the `script` that gives a terminal: the person writes the line of the input.
#[cfg(all(test, not(target_os = "linux")))]
fn chosen(root: &Path, _report: &str) {
    let declaration = "name: gold.report\ninputs: {customers: raw.customers}\n\
                       columns: {id: int64, zone: string}\n";
    model(
        root,
        "gold/report",
        declaration,
        "SELECT id, zone FROM customers",
    );
}
