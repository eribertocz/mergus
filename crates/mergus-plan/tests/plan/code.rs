//! What of its text a SQL model's code keeps, and what the plan takes from it
//! (MG-REQ-1204.1, MG-REQ-1201.2).

use mergus_plan::{physical_name, sql_code};
use mergus_ports::SqlParser as _;
use mergus_ports::real::RealSqlParser;
use serde_json::{Value, json};

/// The tree of `sql`.
#[cfg(test)]
fn tree(sql: &str) -> Value {
    serde_json::from_str(&RealSqlParser::new().parse(sql).unwrap()).unwrap()
}

#[test]
fn mg_req_1204_1_the_code_is_the_tree_without_its_locations() {
    assert_eq!(
        sql_code(&json!({
            "b": [{ "query_location": 7, "query_location_length": 2, "c": "x" }, 1],
            "a": { "query_location": 9 },
        })),
        r#"{"a":{},"b":[{"c":"x"},1]}"#
    );
    let code = |sql| sql_code(&tree(sql));
    let written = code("SELECT id, upper(city) AS town FROM orders WHERE id > 1");
    for same in [
        "select id, UPPER(city) as town from orders where id > 1",
        "-- The towns.\r\nSELECT id,\r\n    upper(city) AS town\r\nFROM orders /* all */\r\nWHERE id > 1\r\n",
    ] {
        assert_eq!(code(same), written, "{same}");
    }
    for other in [
        "SELECT id, upper(city) AS town FROM orders WHERE id > 2",
        "SELECT id, lower(city) AS town FROM orders WHERE id > 1",
    ] {
        assert_ne!(code(other), written, "{other}");
    }
}

/// DuckDB writes what it keeps in a hash table in an order that depends on the system.
#[test]
fn mg_req_1204_1_the_code_is_the_same_on_every_system() {
    let of = |name: &str, items: [&str; 3]| {
        let items = items.map(|key| json!({ "key": key, "value": 1 }));
        sql_code(&json!({ "statements": [{ name: items }] }))
    };
    for name in [
        "exclude_list",
        "named_param_map",
        "qualified_exclude_list",
        "rename_list",
        "replace_list",
    ] {
        let sorted = of(name, ["a", "b", "c"]);
        assert_eq!(of(name, ["c", "a", "b"]), sorted, "{name}");
        assert_ne!(of(name, ["a", "b", "d"]), sorted, "{name}");
    }
    // The columns of a query are in the order it writes them.
    let written = of("select_list", ["a", "b", "c"]);
    assert_ne!(of("select_list", ["c", "a", "b"]), written);
}

#[test]
fn mg_req_1201_2_a_physical_table_ends_with_the_start_of_the_definition() {
    assert_eq!(
        physical_name("daily_sales", "0123456789abcdef"),
        "daily_sales__01234567"
    );
}
