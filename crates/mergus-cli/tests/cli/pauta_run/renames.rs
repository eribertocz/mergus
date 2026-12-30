//! `mergus mv` through the real binary: a loaded table and a model take other names.

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{events, model, seen, shop, told};
use crate::new_rows_run::{computed, in_shop};
use crate::support::{mergus, write};

#[cfg(test)]
const CREATE: &str = "CREATE TABLE orders (id BIGINT, email VARCHAR)";

#[cfg(test)]
fn text(root: &std::path::Path, path: &str) -> String {
    String::from_utf8(RealFileSystem.read(&root.join(path)).unwrap()).unwrap()
}

// size: one project: the table before its name, with it, and after the next load
/// MG-REQ-0390.3: a renamed table goes on from its last load, and who reads it is not computed
/// again.
#[test]
fn mg_req_0390_3_the_next_load_goes_on_with_the_new_name() {
    let tables = "[tables.orders]\nkey = \"id\"\ndeletes = \"none\"\nincremental = \"id\"\n\n\
                  [pii]\n\"orders.email\" = { allow = true, reason = \"a test\" }\n";
    let statements = [
        CREATE,
        "INSERT INTO orders VALUES (1, 'a@b.c'), (2, 'd@e.f')",
    ];
    let Some(root) = shop("pauta-mv", tables, &statements) else {
        return;
    };
    let raw = "pauta: 1\nname: raw.orders\nexternal: true\n\
               columns: {id: int64, email: string}\n";
    write(&root.join("code/sources/orders.model.yaml"), raw);
    model(
        &root,
        "ids",
        "name: gold.sales.ids\ninputs:\n  orders: raw.orders\ncolumns: {id: int64}\n",
        "SELECT id FROM orders",
    );
    events(&root, &["run"], 0);

    let to = ["mv", "raw.orders", "raw.Pedidos"];
    let files = || {
        let own = ["code/sources/shop.toml", "code/models/ids.model.yaml"];
        own.map(|path| text(&root, path))
    };
    let before = files();
    // It says what it would do, and does nothing until a person types the environment.
    let shown = events(&root, &[&to[..], &["--dry-run"]].concat(), 0);
    let shown = &shown.last().unwrap()["result"]["table_renamed"];
    assert_eq!((&shown["rows"], &shown["changes"]), (&2.into(), &2.into()));
    assert_eq!(shown["renamed"], false);
    assert_eq!(shown["readers"], serde_json::json!(["gold.sales.ids"]));
    let (_, code, _) = mergus(&root, &[&to[..], &["--json"]].concat());
    assert_ne!(code, Some(0), "nobody confirmed");
    assert_eq!(files(), before);

    let done = events(&root, &[&to[..], &["--yes"]].concat(), 0);
    let done = &done.last().unwrap()["result"]["table_renamed"];
    assert_eq!(done["renamed"], true);
    let [connection, reader] = files();
    assert!(connection.contains("[tables.orders]\nname = \"Pedidos\"\n"));
    assert!(reader.contains("  orders: raw.Pedidos\n"), "{reader}");
    assert!(text(&root, "code/sources/Pedidos.model.yaml").contains("name: raw.Pedidos\n"));
    assert_eq!(text(&root, "code/models/ids.sql"), "SELECT id FROM orders");

    // Nothing to load: nothing is computed. A new row: only it is loaded.
    assert!(computed(&events(&root, &["run"], 0)).is_empty());
    in_shop(&root, &["INSERT INTO orders VALUES (3, 'g@h.i')"]);
    let next = events(&root, &["run"], 0);
    assert_eq!(computed(&next), ["gold.sales.ids"]);
    let loaded = next.iter().find(|event| event["type"] == "step_finished");
    assert!(loaded.is_some(), "{next:?}");
    assert_eq!(seen(&root, "gold.sales.ids"), [["1"], ["2"], ["3"]]);
    let gone = told(&root, &["mv", "raw.orders", "raw.x", "--yes"], 1);
    assert_eq!(gone[0][0], "MG-0320", "{gone:?}");
}
