//! Stages 1 to 5, and what they say.

use mergus_cycle::StepRequest;
use mergus_ports::{Database, DatabaseLocation, SqlText};

use super::{Machine, assert_story};

/// A project of a seed, a source and the models that read them.
const SHOP: [(&str, &str); 9] = [
    (
        "project.toml",
        "name = \"shop\"\n[parameters]\nleast = 2\n[raw]\nprofile = \"local\"\n\
         location = \"<directory>/raw\"\n[ops]\nprofile = \"local\"\n\
         location = \"<directory>/ops\"\n[environments.dev-ana]\n[seeds.codes]\ncolumns = { id = \"BIGINT\", city = \"VARCHAR\" }\n",
    ),
    ("seeds/codes.csv", "id,city\n1,Lima\n2,Cusco\n"),
    (
        "sources/till.toml",
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\n\
         [tables.sales]\nkey = \"id\"\n",
    ),
    (
        "models/orders.sql",
        "SELECT id, amount FROM raw.till__sales WHERE id >= $least\n",
    ),
    (
        "models/cities.sql",
        "SELECT c.city, sum(o.amount) AS total FROM orders o JOIN raw.seed__codes c USING (id) \
         GROUP BY c.city\n",
    ),
    (
        "models/copied.sql",
        "SELECT id, amount AS \"1\", amount AS \"Total\" FROM orders\n",
    ),
    (
        "models/mergus.toml",
        "[orders.checks]\nnot_null = [\"id\"]\nunique = [\"id\"]\n[copied.warnings]\nexpect = [\"id > 5\"]\n[cities]\nmaterialize = true\n",
    ),
    ("models/apart.sql", "SELECT 1 AS id\n"),
    ("models/after.sql", "SELECT id FROM apart\n"),
];

/// Runs `statements` on the source.
fn sold(machine: &Machine, statements: &[&str]) {
    let file = DatabaseLocation::File(machine.directory.join("till.duckdb"));
    let mut till = machine.database.connect(&file).unwrap();
    for statement in statements {
        till.execute(&SqlText::external(*statement), &[]).unwrap();
    }
}

#[test]
fn mg_req_0704_a_run_extracts_computes_and_tests() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
        ],
    );
    machine.run(&[]);
    machine.plan(&[]);
    machine.run(&["cities"]);
    sold(&machine, &["INSERT INTO sales VALUES (3, 30)"]);
    machine.run(&["cities"]);
    machine.plan(&["cities"]);
    assert_story!(machine, "computed");
}

#[test]
fn mg_req_0705_a_run_that_stops_keeps_what_ended() {
    let mut machine = Machine::new(&SHOP);
    machine.write("models/apart.sql", "SELECT error('apart') AS id\n");
    machine.run(&["apart", "after"]);
    machine.write("models/apart.sql", "SELECT 1 AS id UNION ALL SELECT 2\n");
    machine.write(
        "models/mergus.toml",
        "[apart.checks]\nexpect = [\"id > 1\"]\n",
    );
    machine.run(&["apart", "after"]);
    machine.limits.rows_written = Some(1);
    machine.write("models/mergus.toml", "");
    machine.run(&["apart"]);
    machine.cancel.cancel();
    machine.run(&["after"]);
    assert_story!(machine, "stopped");
}

#[test]
fn mg_req_1205_a_developer_loads_raw_of_their_own() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let orders = StepRequest {
        model: "orders",
        step: None,
        offset: 0,
        limit: 10,
    };
    // Nothing was loaded, and the source has no such table.
    machine.preview(&orders);
    sold(&machine, &["CREATE TABLE sale (id BIGINT)"]);
    machine.run(&["orders"]);
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT)",
            "INSERT INTO sales VALUES (1, 10), (2, 20)",
        ],
    );
    machine.run(&["orders"]);
    machine.preview(&orders);
    machine.env = "dev-ana";
    machine.preview(&orders);
    machine.run(&["orders"]);
    machine.preview(&orders);
    machine.plan(&["orders"]);
    assert_story!(machine, "own_raw");
}

/// The columns of raw, as the last load left them, tell the type of a column made from them.
#[test]
fn mg_req_0604_a_type_no_run_carries_is_found_through_raw() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    let made = [
        "CREATE TABLE sales (id BIGINT, amount BIGINT)",
        "INSERT INTO sales VALUES (1, 10)",
    ];
    sold(&machine, &made);
    machine.run(&["orders"]);
    machine.write(
        "models/apart.sql",
        "SELECT id::VARIANT AS odd FROM raw.till__sales\n",
    );
    machine.plan(&["apart"]);
    machine.check();
    assert_story!(machine, "carried");
}
