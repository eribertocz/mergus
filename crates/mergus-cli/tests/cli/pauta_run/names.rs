//! The names of tables and columns: whose they are, how they are read and what a schema says.

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::{events, model, removed, rules, seen, shop, source, told};
use crate::new_rows_run::computed;
use crate::support::{published_in, write};

/// A declaration of the loaded table `name` with `columns`.
#[cfg(test)]
fn external(name: &str, columns: &str) -> String {
    format!("pauta: 1\nname: {name}\nexternal: true\ncolumns: {{{columns}}}\n")
}

// size: one project whose tables have names of any language, from its connection to gold
/// `Año`, a word of SQL and a name that starts with a digit go from a connection to gold. The
/// models say them in another case or in other code points of the same letters.
#[test]
fn mg_req_0608_names_of_any_language() {
    let tables = "[tables.\"Año\"]\nkey = \"señal\"\n\n[tables.order]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE \"Año\" (\"señal\" BIGINT, \"select\" VARCHAR)",
        "INSERT INTO \"Año\" VALUES (1, 'uno'), (2, 'dos')",
        "CREATE TABLE \"order\" (id BIGINT, \"Group\" BIGINT)",
        "INSERT INTO \"order\" VALUES (7, 1)",
    ];
    let Some(root) = shop("pauta-names", tables, &statements) else {
        return;
    };
    let year = external("raw.Año", "señal: int64, select: string");
    write(&root.join("code/sources/Año.model.yaml"), &year);
    let order = external("raw.order", "id: int64, Group: int64");
    write(&root.join("code/sources/order.model.yaml"), &order);
    // `n` and a tilde of its own is the letter `ñ`.
    model(
        &root,
        "AÑO_2",
        "name: intermediate.AÑO_2\ninputs: {Año: raw.an\u{303}o, order: raw.ORDER}\n\
         columns: {señal: int64, select: string}\n",
        "SELECT \"señal\", \"select\" FROM \"año\" JOIN \"order\" ON \"group\" = \"señal\"",
    );
    model(
        &root,
        "select",
        "name: gold.ventas.select\ninputs: {table: intermediate.año_2}\n\
         columns: {señal: int64, 2x: string}\nkey: [señal]\n",
        "SELECT \"señal\", \"select\" AS \"2x\" FROM \"table\"",
    );
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "gold.ventas.select"), [["1", "uno"]]);
    assert_eq!(seen(&root, "intermediate.año_2"), [["1", "uno"]]);
    assert!(computed(&events(&root, &["run"], 0)).is_empty());
    // A person names them as they like too.
    let to_run = events(&root, &["ls", "gold.VENTAS.Select"], 0);
    assert!(
        to_run
            .last()
            .unwrap()
            .to_string()
            .contains("gold.ventas.select")
    );
    for args in [
        &["why", "gold.VENTAS.select"][..],
        &["explain", "intermediate.an\u{303}o_2"],
        &["lineage", "gold.VENTAS.select.SEÑAL", "--upstream"],
    ] {
        assert!(told(&root, args, 0).is_empty(), "{args:?}");
    }

    // Two names that are one in the way that names are compared.
    model(
        &root,
        "again/Select",
        "name: gold.VENTAS.Select\ncolumns: {id: int32}\n",
        "SELECT 1 AS id",
    );
    let told = told(&root, &["validate"], 1);
    assert_eq!(rules(&told), [("MG-0658", "T004")], "{told:?}");
}

// size: one project, each option of the file and what it changes
/// `mergus.toml` says when a model runs and how its files are laid out: nothing in it computes a
/// table again, and what decides the table is not there.
#[test]
fn mg_req_0391_folder_file_says_when_and_how() {
    let Some(root) = orders("pauta-when") else {
        return;
    };
    events(&root, &["run"], 0);
    let rows = seen(&root, "gold.sales.orders");
    for options in [
        "[all]\nfresh = \"30 minutes\"\nevery = \"1 day 12 hours\"\nwall_time = \"90 seconds\"\n",
        "[all]\nmemory = \"1.5 GB\"\nrun_alone = true\n[all.warnings]\nrow_count_change = 5\n",
        "[orders]\npartitioned_by = [\"id\"]\norder_by = [\"id\"]\ninherit = false\n",
    ] {
        write(&root.join("code/models/mergus.toml"), options);
        assert!(
            computed(&events(&root, &["run"], 0)).is_empty(),
            "{options}"
        );
        assert_eq!(seen(&root, "gold.sales.orders"), rows, "{options}");
    }
    for (options, says) in [
        ("[all]\norder_by = [\"id\"]\n", "`all.order_by`"),
        ("[all]\npartitioned_by = [\"id\"]\n", "`all.partitioned_by`"),
        ("[all]\ninherit = false\n", "`all.inherit`"),
        ("[orders]\nrefresh = \"full\"\n", "`parts` / `history`"),
        ("[orders]\nevery = \"P1D\"\n", "P1D"),
        ("[missing]\nevery = \"1 day\"\n", "missing"),
    ] {
        write(&root.join("code/models/mergus.toml"), options);
        let told = told(&root, &["validate"], 1);
        let [[_, _, place, message]] = told.as_slice() else {
            panic!("{options}: {told:?}");
        };
        assert!(place.starts_with("code/models/mergus.toml:"), "{place}");
        assert!(message.contains(says), "{message}");
    }
}

/// The files of a project whose table `orders` is in the connection, in `intermediate` and in
/// gold, each reading the one before it.
#[cfg(test)]
fn orders(name: &str) -> Option<std::path::PathBuf> {
    let statements = [
        "CREATE TABLE orders (id BIGINT, hidden BIGINT)",
        "INSERT INTO orders VALUES (1, 10), (2, 20)",
    ];
    let root = shop(name, "[tables.orders]\nkey = \"id\"\n", &statements)?;
    let raw = external("raw.orders", "id: int64");
    write(&root.join("code/sources/orders.model.yaml"), &raw);
    model(
        &root,
        "clean/orders",
        "name: intermediate.orders\ninputs: {orders: raw.orders}\ncolumns: {id: int64}\n",
        "SELECT id * 10 AS id FROM orders",
    );
    model(
        &root,
        "orders",
        "name: gold.sales.orders\ninputs: {orders: intermediate.orders, first: raw.orders}\n\
         columns: {id: int64}\n",
        "SELECT id FROM orders UNION ALL SELECT id FROM first",
    );
    Some(root)
}

// size: one project: its folders, its connections and the schemas that no model has
#[test]
fn mg_req_0387_declaration_names_the_table() {
    let Some(root) = orders("pauta-declared") else {
        return;
    };
    events(&root, &["run"], 0);
    // The folder says nothing: in another one, at another depth, it is the same model.
    for name in ["orders.model.yaml", "orders.sql"] {
        let of = root.join("code/models/clean").join(name);
        let text = String::from_utf8(RealFileSystem.read(&of).unwrap()).unwrap();
        write(&root.join("code/models/gold/a/b/c").join(name), &text);
    }
    removed(&root, "code/models/clean");
    assert!(computed(&events(&root, &["run"], 0)).is_empty());

    // Two connections with a table of one name, until one of them gives it another.
    source(&root, "erp", "[tables.orders]\nkey = \"id\"\n");
    let two = told(&root, &["validate"], 1);
    assert_eq!(two.len(), 1, "{two:?}");
    assert_eq!(two[0][0], "MG-0317");
    for part in ["erp", "`shop`", "name = \"shop_orders\""] {
        assert!(two[0][3].contains(part), "{two:?}");
    }
    source(
        &root,
        "erp",
        "[tables.orders]\nname = \"erp_orders\"\nkey = \"id\"\n",
    );
    let raw = external("raw.erp_orders", "hidden: int64");
    write(&root.join("code/sources/erp_orders.model.yaml"), &raw);
    model(
        &root,
        "both",
        "name: intermediate.both\ninputs: {a: raw.orders, b: raw.erp_orders}\n\
         columns: {id: int64, hidden: int64}\n",
        "SELECT a.id, b.hidden FROM a JOIN b ON b.hidden = a.id * 10",
    );
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "intermediate.both"), [["1", "10"], ["2", "20"]]);

    let declaration = |schema: &str| format!("name: {schema}.x\ncolumns: {{id: int32}}\n");
    for schema in ["mergus", "raw", "main", "temp", "pg_catalog", "MAIN"] {
        model(&root, "x", &declaration(schema), "SELECT 1 AS id");
        let refused = told(&root, &["validate"], 1);
        assert_eq!(refused[0][0], "MG-0318", "{refused:?}");
    }
}

// size: one project: each way to say a name that is not of an input
#[test]
fn mg_req_0388_code_reads_inputs_by_local_name() {
    let Some(root) = orders("pauta-local") else {
        return;
    };
    let whole = [["1"], ["10"], ["2"], ["20"]];
    // The same rows when it is tried, when it runs and when it is published.
    events(&root, &["run", "intermediate.orders"], 0);
    assert_eq!(seen(&root, "gold.sales.orders"), whole);
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "gold.sales.orders"), whole);
    let sql = |text: &str| write(&root.join("code/models/orders.sql"), text);
    for (text, line, says) in [
        // A table of the project that is not an input, with the line that it lacks.
        ("SELECT id\nFROM codes", 2, "codes"),
        // The whole name of an input.
        ("SELECT id FROM intermediate.orders", 1, "`orders`"),
        // The table where Mergus keeps it.
        ("SELECT id FROM mergus_store.raw.orders", 1, "`first`"),
    ] {
        sql(text);
        let told = told(&root, &["run"], 1);
        assert_eq!(rules(&told), [("MG-0661", "T203")], "{told:?}");
        assert_eq!(told[0][2], format!("code/models/orders.sql:{line}"));
        assert!(told[0][3].contains(says), "{told:?}");
    }
    // A column of the table that its declaration does not have is not there.
    sql("SELECT hidden AS id FROM first");
    let hidden = told(&root, &["validate"], 1);
    assert_eq!(rules(&hidden), [("MG-0661", "T202")], "{hidden:?}");
    assert!(hidden[0][3].contains("hidden"), "{hidden:?}");
    // An expression of the query hides the input of its name.
    sql("WITH first AS (SELECT 5::BIGINT AS id)\nSELECT id FROM first");
    events(&root, &["run"], 0);
    assert_eq!(seen(&root, "gold.sales.orders"), [["5"]]);

    // A model that reads itself is a loop.
    model(
        &root,
        "own",
        "name: intermediate.own\ninputs: {own: intermediate.own}\ncolumns: {id: int64}\n",
        "SELECT id FROM own",
    );
    let own = told(&root, &["validate"], 1);
    assert_eq!(rules(&own), [("MG-0659", "T102")], "{own:?}");
}

/// Gold is published, and nothing else is: a model of another schema is told.
#[test]
fn mg_req_0389_schema_says_what_is_published() {
    let Some(root) = orders("pauta-schemas") else {
        return;
    };
    // Any schema reads any other.
    model(
        &root,
        "beside",
        "name: staging.beside\ninputs: {orders: gold.sales.orders}\ncolumns: {id: int64}\n",
        "SELECT id FROM orders WHERE id > 5",
    );
    let warned = told(&root, &["validate"], 0);
    assert_eq!(rules(&warned), [("MG-0319", "-")], "{warned:?}");
    assert!(warned[0][3].contains("staging.beside"), "{warned:?}");
    events(&root, &["run"], 0);
    let status = events(&root, &["ls"], 0);
    assert!(status.last().unwrap().to_string().contains("beside"));
    let catalog = published_in(&root).join("catalog/manifests");
    let manifests = RealFileSystem.list_dir(&catalog).unwrap();
    let manifest = RealFileSystem.read(&manifests[0]).unwrap();
    let manifest: Value = serde_json::from_slice(&manifest).unwrap();
    let tables = manifest["tables"].as_array().unwrap().iter();
    let tables: Vec<&Value> = tables.map(|table| &table["name"]).collect();
    assert_eq!(tables, ["gold.sales.orders"]);
    assert_eq!(seen(&root, "staging.beside"), [["10"], ["20"]]);
}
