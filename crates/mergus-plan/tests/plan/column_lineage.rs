//! Which input columns each output column of a SQL model takes, from the tree DuckDB's parser
//! gives (MG-REQ-1035.2, MG-REQ-1035.3, MG-REQ-1035.7).

use std::collections::BTreeSet;

use mergus_plan::{ColumnLineage, LineageEntry, column_lineage};
use serde_json::{Value, json};

use crate::common::trees::tree;

/// The lineage of `sql`, an entry after another: `n < orders.id, orders.city`, or
/// `* < orders - id`; `opaque` when an output column does not resolve.
fn lineage(sql: &str) -> String {
    shown(tree(sql))
}

/// The lineage of `tree`, as [`lineage`] writes it.
fn shown(tree: &Value) -> String {
    let joined = |names: BTreeSet<String>| names.into_iter().collect::<Vec<_>>().join(", ");
    match column_lineage(tree) {
        ColumnLineage::Opaque => "opaque".to_owned(),
        ColumnLineage::Resolved(entries) => entries
            .into_iter()
            .map(|entry| match entry {
                LineageEntry::Column { name, sources } => {
                    let sources = sources
                        .into_iter()
                        .map(|source| format!("{}.{}", source.input, source.column));
                    format!("{name} < {}", joined(sources.collect()))
                }
                LineageEntry::Star { input, except } => format!("* < {input} - {}", joined(except)),
            })
            .collect::<Vec<_>>()
            .join("; "),
    }
}

/// The tree of `sql` with `value` at `at`, a place of its output columns.
#[cfg(test)]
fn with(sql: &str, at: &str, value: Value) -> Value {
    let mut tree = tree(sql).clone();
    let place = format!("/statements/0/node/select_list/{at}");
    *tree.pointer_mut(&place).unwrap() = value;
    tree
}

/// Checks the lineage of each SQL text of `cases`.
#[track_caller]
fn check(cases: &[(&str, &str)]) {
    for (sql, expected) in cases {
        assert_eq!(lineage(sql), *expected, "{sql}");
    }
}

#[test]
fn mg_req_1035_2_a_column_takes_what_its_expression_names() {
    check(&[
        ("SELECT City FROM Orders", "city < orders.city"),
        ("SELECT city AS Town FROM orders", "town < orders.city"),
        ("SELECT o.city FROM orders AS O", "city < orders.city"),
        ("SELECT orders.city FROM orders", "city < orders.city"),
        ("SELECT id FROM Raw.Till__Sales", "id < raw.till__sales.id"),
        (
            "SELECT upper(city) || name AS label, 1 AS one FROM orders",
            "label < orders.city, orders.name; one < ",
        ),
        (
            "SELECT CASE WHEN a > 1 THEN b ELSE c END AS chosen FROM orders",
            "chosen < orders.a, orders.b, orders.c",
        ),
        ("SELECT 1 AS id", "id < "),
    ]);
}

#[test]
fn mg_req_1035_2_a_column_that_only_filters_or_orders_passes_nothing() {
    check(&[(
        "SELECT o.id AS id, count(*) AS n FROM orders AS o JOIN people AS p ON o.owner = p.id \
         WHERE p.age > 1 GROUP BY o.id, o.day HAVING max(o.total) > 1 ORDER BY o.day",
        "id < orders.id; n < ",
    )]);
}

#[test]
fn mg_req_1035_2_a_column_of_a_join_takes_each_table_that_may_hold_it() {
    check(&[
        (
            "SELECT city, p.name FROM orders JOIN people AS p ON owner = p.id",
            "city < orders.city, people.city; name < people.name",
        ),
        (
            "SELECT city FROM (SELECT id FROM orders) AS o, people",
            "city < people.city",
        ),
    ]);
}

#[test]
fn mg_req_1035_2_a_column_is_followed_through_subqueries_and_common_tables() {
    check(&[
        (
            "SELECT t.town FROM (SELECT city AS town FROM orders) AS T",
            "town < orders.city",
        ),
        (
            "WITH Large AS (SELECT id, city AS town FROM orders), \
             named AS (SELECT town FROM large) SELECT town FROM named",
            "town < orders.city",
        ),
        // The nearest common table of a name is the one read; a table of a schema is no
        // common table.
        (
            "WITH a AS (SELECT x AS v FROM t) \
             SELECT v FROM (WITH a AS (SELECT y AS v FROM t) SELECT v FROM a) AS s",
            "v < t.y",
        ),
        (
            "WITH codes AS (SELECT x AS v FROM t) SELECT v FROM raw.codes",
            "v < raw.codes.v",
        ),
    ]);
}

#[test]
fn mg_req_1035_2_a_name_given_before_in_the_list_is_that_column() {
    check(&[
        (
            "SELECT price * 2 AS double, double + 1 AS more FROM (SELECT price FROM t) AS s",
            "double < t.price; more < t.price",
        ),
        // With a qualifier it is the column of the table.
        (
            "SELECT price AS cost, t.cost AS paid FROM t",
            "cost < t.price; paid < t.cost",
        ),
    ]);
}

#[test]
fn mg_req_1035_2_a_star_passes_every_column_but_those_excluded() {
    check(&[
        ("SELECT * FROM orders", "* < orders - "),
        (
            "SELECT * EXCLUDE (Id, city) FROM orders",
            "* < orders - city, id",
        ),
        (
            "SELECT p.* FROM orders AS o JOIN people AS P ON o.id = p.id",
            "* < people - ",
        ),
        (
            "SELECT * EXCLUDE (id) FROM (SELECT id, city FROM orders) AS o",
            "city < orders.city",
        ),
        (
            "SELECT * EXCLUDE (id) FROM (SELECT * EXCLUDE (city) FROM orders) AS o",
            "* < orders - city, id",
        ),
        // A column the inner star excludes is nowhere.
        (
            "SELECT city FROM (SELECT * EXCLUDE (city) FROM orders) AS o",
            "opaque",
        ),
        (
            "SELECT name FROM (SELECT * EXCLUDE (city) FROM orders) AS o",
            "name < orders.name",
        ),
    ]);
}

#[test]
fn mg_req_1035_2_a_union_takes_every_branch_by_position() {
    check(&[
        (
            "SELECT id, city FROM orders UNION ALL SELECT number, town FROM old",
            "id < old.number, orders.id; city < old.town, orders.city",
        ),
        (
            "SELECT id FROM a UNION SELECT id FROM b UNION SELECT id FROM c",
            "id < a.id, b.id, c.id",
        ),
        (
            "SELECT id FROM a UNION ALL SELECT id, city FROM b",
            "opaque",
        ),
        ("SELECT * FROM a UNION ALL SELECT * FROM b", "opaque"),
    ]);
}

/// Older trees give an excluded column as an object.
#[test]
fn mg_req_1035_2_an_excluded_column_is_read_in_each_form_of_the_tree() {
    let sql = "SELECT * EXCLUDE (id) FROM (SELECT id, city FROM orders) AS o";
    for excluded in [
        json!("ID"),
        json!({ "column_names": ["o", "Id"] }),
        json!({ "exclude_name": "id" }),
    ] {
        let tree = with(sql, "0/exclude_list", json!([excluded]));
        assert_eq!(shown(&tree), "city < orders.city", "{excluded}");
    }
}

/// A name may be both a column of the table and one given before: it takes what both take.
#[test]
fn mg_req_1035_2_a_name_given_before_may_be_a_column_too() {
    let sql = "SELECT price AS cost, t.cost AS paid FROM t";
    let tree = with(sql, "1/column_names", json!(["cost"]));
    assert_eq!(shown(&tree), "cost < t.price; paid < t.cost, t.price");
}

/// A star that writes another expression over a column does not pass it.
#[test]
fn mg_req_1035_3_a_star_that_does_more_than_leave_out_is_opaque() {
    let replaced = tree("SELECT * REPLACE (id + 1 AS id) FROM orders");
    let replaced = replaced.pointer("/statements/0/node/select_list/0/replace_list");
    let sql = "SELECT * EXCLUDE (id) FROM (SELECT id, city FROM orders) AS o";
    let tree = with(sql, "0/replace_list", replaced.unwrap().clone());
    assert_eq!(shown(&tree), "opaque");
    // So is `COLUMNS(*)`, a star without an expression.
    assert_eq!(shown(&with(sql, "0/columns", true.into())), "opaque");
}

/// Every output column then takes every input column.
#[test]
fn mg_req_1035_3_what_the_parse_does_not_resolve_is_opaque() {
    for sql in [
        // An output column without a name of its own.
        "SELECT upper(city) FROM orders",
        "SELECT (SELECT max(id) FROM people) AS last FROM orders",
        "SELECT list_transform(ids, lambda x: x + 1) AS more FROM orders",
        "SELECT nobody.id FROM orders",
        "SELECT id",
        "SELECT * REPLACE (id + 1 AS id) FROM orders",
        "SELECT COLUMNS('i.*') FROM orders",
        "SELECT nobody.* FROM orders",
        "SELECT id FROM orders AS o(id, city)",
        "WITH o(id) AS (SELECT number FROM orders) SELECT id FROM o",
        "SELECT id FROM other.main.orders",
        "SELECT i FROM range(3) AS r(i)",
        "SELECT id FROM orders; SELECT id FROM orders",
        "SELEC id FROM orders",
        "FROM (VALUES (1)) AS v",
    ] {
        assert_eq!(lineage(sql), "opaque", "{sql}");
    }
    assert_eq!(shown(&Value::Null), "opaque");
}
