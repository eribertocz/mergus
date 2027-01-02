//! `stored`: whether the rows of a table are kept, or computed when they are read (MG-REQ-0640).

use super::layers::warned;
use super::{events, external, model, number, removed, seen, shop, told};
use crate::new_rows_run::{computed, in_shop};
use crate::support::write;

// size: one project whose tables are stored and computed, from its connection to what reads it
#[test]
fn mg_req_0640_stored_or_computed_when_read() {
    let tables = "[tables.orders]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE orders (id BIGINT, amount BIGINT)",
        "INSERT INTO orders VALUES (1, 10), (2, 20)",
    ];
    let Some(root) = shop("pauta-kept", tables, &statements) else {
        return;
    };
    external(&root, "orders", "id: int64, amount: int64");
    let columns = "columns: {id: int64, amount: int64}\n";
    // A chain of three: two that are not stored, and the gold that reads the second. Both golds
    // read the first too.
    model(
        &root,
        "one",
        &format!(
            "name: intermediate.one\ninputs: {{o: raw.orders}}\n{columns}key: [id]\nstored: false\n"
        ),
        "SELECT id, amount + 1 AS amount FROM o",
    );
    model(
        &root,
        "two",
        &format!(
            "name: intermediate.two\ninputs: {{o: intermediate.one}}\n{columns}stored: false\n"
        ),
        "WITH o2 AS (SELECT * FROM o) SELECT id, amount * 2 AS amount FROM o2",
    );
    model(
        &root,
        "sales",
        &format!(
            "name: gold.sales\ninputs: {{t: intermediate.two, o: intermediate.one}}\n{columns}"
        ),
        "SELECT t.id, t.amount + o.amount AS amount FROM t JOIN o USING (id)",
    );
    model(
        &root,
        "kept",
        &format!("name: intermediate.kept\ninputs: {{o: intermediate.one}}\n{columns}"),
        "SELECT * FROM o",
    );
    model(
        &root,
        "other",
        &format!(
            "name: gold.other\ninputs: {{o: intermediate.one, k: intermediate.kept}}\n{columns}"
        ),
        "SELECT o.* FROM o JOIN k USING (id)",
    );
    let run = events(&root, &["run"], 0);
    // Each is computed once in the run, however many read it.
    let all = [
        "gold.other",
        "gold.sales",
        "intermediate.kept",
        "intermediate.one",
        "intermediate.two",
    ];
    assert_eq!(computed(&run), all);
    assert_eq!(seen(&root, "gold.sales"), [["1", "33"], ["2", "63"]]);
    assert_eq!(seen(&root, "intermediate.two"), [["1", "22"], ["2", "42"]]);
    assert!(computed(&events(&root, &["run"], 0)).is_empty());

    // DuckDB alone reads the view, and no table has its rows.
    let sum = "SELECT sum(amount) FROM intermediate.two";
    assert_eq!(number(&root, sum), 64);
    for (made, name, count) in [
        (
            "SELECT count(*) FROM duckdb_tables() WHERE starts_with(table_name, 'two__')",
            "two",
            0,
        ),
        (
            "SELECT count(*) FROM duckdb_views() WHERE starts_with(view_name, 'two__')",
            "two",
            1,
        ),
        (
            "SELECT count(*) FROM duckdb_tables() WHERE starts_with(table_name, 'kept__')",
            "kept",
            1,
        ),
        (
            "SELECT count(*) FROM duckdb_views() WHERE starts_with(view_name, 'kept__')",
            "kept",
            0,
        ),
    ] {
        assert_eq!(number(&root, made), count, "{name}: {made}");
    }
    // It has what raw has now.
    in_shop(&root, &["INSERT INTO orders VALUES (3, 30)"]);
    events(&root, &["load"], 0);
    assert_eq!(number(&root, sum), 64 + 62);
    assert_eq!(number(&root, "SELECT count(*) FROM gold.sales"), 2);
    events(&root, &["run"], 0);
    assert_eq!(number(&root, "SELECT count(*) FROM gold.sales"), 3);

    // Its checks are those of any table.
    in_shop(&root, &["UPDATE orders SET amount = NULL WHERE id = 3"]);
    model(
        &root,
        "two",
        "name: intermediate.two\ninputs: {o: intermediate.one}\n\
         columns: {id: int64, amount: {type: int64, required: true}}\nstored: false\n",
        "SELECT id, amount * 2 AS amount FROM o",
    );
    let failed = told(&root, &["run"], 2);
    assert!(failed.iter().any(|it| it[1] == "T206"), "{failed:?}");
    // Nothing was published: the view is the one before, of what raw has now.
    assert_eq!(number(&root, sum), 64);
}

/// The name of an intermediate gives the rows of its last result, whatever it was before; one that
/// only Mergus computes has no name.
#[test]
fn mg_req_0544_1_an_intermediate_is_found_by_its_name() {
    let tables = "[tables.orders]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE orders (id BIGINT)",
        "INSERT INTO orders VALUES (1), (2)",
    ];
    let Some(root) = shop("pauta-names-of-kept", tables, &statements) else {
        return;
    };
    external(&root, "orders", "id: int64");
    let columns = "columns: {id: int64}\n";
    let reader = format!("name: gold.total\ninputs: {{m: intermediate.m}}\n{columns}");
    model(
        &root,
        "total",
        &reader,
        "SELECT sum(id)::BIGINT AS id FROM m",
    );
    let text = format!("name: intermediate.m\ninputs: {{o: raw.orders}}\n{columns}stored: ");
    for (stored, sql, sum) in [
        (false, "SELECT id FROM o", 3),
        (true, "SELECT id + 1 AS id FROM o", 5),
        (false, "SELECT id + 2 AS id FROM o", 7),
        (true, "SELECT id + 1 AS id FROM o", 5),
    ] {
        model(&root, "m", &format!("{text}{stored}\n"), sql);
        events(&root, &["run"], 0);
        for query in [
            "SELECT sum(id) FROM intermediate.m",
            "SELECT sum(id) FROM gold.total",
        ] {
            assert_eq!(number(&root, query), sum, "{query} {stored} {sql}");
        }
    }
    removed(&root, "code/models/m.sql");
    write(
        &root.join("code/models/m.py"),
        "import polars as pl\n\n\ndef model(o):\n    return o.select(pl.col(\"id\") + 9)\n",
    );
    let declaration = format!("pauta: 1\n{text}false\ncode: {{python: m.py}}\n");
    write(&root.join("code/models/m.model.yaml"), &declaration);
    events(&root, &["run"], 0);
    assert_eq!(number(&root, "SELECT sum(id) FROM gold.total"), 21);
    let named = "SELECT count(*) FROM duckdb_views() WHERE view_name = 'm'";
    assert_eq!(number(&root, named), 0);
}

#[test]
fn mg_req_0640_3_gold_that_is_not_stored_warns() {
    let tables = "[tables.orders]\nkey = \"id\"\n";
    let statements = [
        "CREATE TABLE orders (id BIGINT)",
        "INSERT INTO orders VALUES (1), (2)",
    ];
    let Some(root) = shop("pauta-kept-gold", tables, &statements) else {
        return;
    };
    external(&root, "orders", "id: int64");
    model(
        &root,
        "live",
        "name: gold.live\ninputs: {o: raw.orders}\ncolumns: {id: int64}\nstored: false\n",
        "SELECT id FROM o",
    );
    let warnings = warned(&root, &["run"], 0);
    let [[code, place, message, _]] = &warnings[..] else {
        panic!("{warnings:?}");
    };
    assert_eq!(code, "MG-0663");
    assert_eq!(place, "code/models/live.model.yaml:5");
    assert!(message.contains("`gold.live`"), "{message}");
    assert_eq!(number(&root, "SELECT count(*) FROM gold.live"), 2);
    in_shop(&root, &["INSERT INTO orders VALUES (3)"]);
    events(&root, &["load"], 0);
    assert_eq!(number(&root, "SELECT count(*) FROM gold.live"), 3);

    changes_to_stored(&root);

    // In Python no report could read it.
    write(
        &root.join("code/models/made.py"),
        "def model(o):\n    return o\n",
    );
    let text = "pauta: 1\nname: gold.made\ninputs: {o: raw.orders}\ncolumns: {id: int64}\n\
                stored: false\ncode: {python: made.py}\n";
    write(&root.join("code/models/made.model.yaml"), text);
    let told = told(&root, &["validate"], 1);
    let error = told.iter().find(|it| it[1] == "T214").unwrap();
    assert_eq!(error[2], "code/models/made.model.yaml:5");
    assert!(error[3].contains("only Mergus computes it"), "{error:?}");
}

/// `gold.live` of `root` stored and not stored, one after the other, with nothing else changed.
#[cfg(test)]
fn changes_to_stored(root: &std::path::Path) {
    // Stored from now on, it has the rows of its last run, and the other way round.
    events(root, &["run"], 0);
    for (stored, rows, load) in [
        ("true", 3, "INSERT INTO orders VALUES (4)"),
        ("false", 5, "INSERT INTO orders VALUES (5)"),
        ("true", 5, "INSERT INTO orders VALUES (6)"),
    ] {
        let text = "name: gold.live\ninputs: {o: raw.orders}\ncolumns: {id: int64}\nstored: ";
        let text = format!("{text}{stored}\n");
        model(root, "live", &text, "SELECT id FROM o");
        let made = computed(&events(root, &["run"], 0));
        assert_eq!(made, ["gold.live"], "{stored}");
        in_shop(root, &[load]);
        events(root, &["load"], 0);
        let held = number(root, "SELECT count(*) FROM gold.live");
        assert_eq!(held, rows, "{stored}");
        events(root, &["run"], 0);
    }
}
