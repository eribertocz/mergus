//! Stages 1 to 5, and what they say.

use mergus_contracts::hash::sha256_hex;
use mergus_cycle::StepRequest;
use mergus_ports::FileSystem as _;
use mergus_sim::SimEnvironment;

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
    machine.on_file("till.duckdb", statements);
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
    // What a directory without its catalogs holds is not raw.
    let project = sha256_hex(machine.root().as_os_str().as_encoded_bytes());
    let own = format!("cache/mergus/dev/{}/dev-ana/raw", &project[..16]);
    let own = machine.directory.join(own);
    machine.files.create_dir_all(&own).unwrap();
    let left = own.join("left.txt");
    machine.files.write(&left, b"left").unwrap();
    machine.preview(&orders);
    machine.run(&["orders"]);
    machine.preview(&orders);
    machine.plan(&["orders"]);
    assert!(!machine.files.exists(&left).unwrap());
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

/// The source with a label on one of its columns.
const LABELLED: &str = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"<directory>/till.duckdb\"\n\n\
                  [tables.sales]\nkey = \"id\"\n[pii]\n\
                  \"sales.phone\" = { allow = true, reason = \"support\" }\n";

/// What the loads and the detector of personal data say is in the report of the run, and the
/// examples of a failed test hide the values of a labelled column under the key.
#[test]
fn mg_req_0406_a_run_says_what_its_loads_found() {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_ducklake() {
        return;
    }
    sold(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, amount BIGINT, phone VARCHAR)",
            "INSERT INTO sales VALUES (1, 10, '1'), (2, 20, '2')",
        ],
    );
    machine.write("sources/till.toml", LABELLED);
    machine.write(
        "sources/files.toml",
        "kind = \"files\"\nlocation = \"<directory>/files\"\n[tables.notes]\npath = \"*.csv\"\n\
         format = \"csv\"\ncolumns = { id = \"BIGINT\" }\n",
    );
    machine.write(
        "models/noted.sql",
        "SELECT _load_id FROM raw.files__notes\n",
    );
    machine.write(
        "models/apart.sql",
        "SELECT id, phone FROM raw.till__sales\n",
    );
    machine.write(
        "models/mergus.toml",
        "[apart]\nwarnings = { expect = [\"id > 1\"] }\n",
    );
    machine
        .files
        .create_dir_all(&machine.directory.join("files"))
        .unwrap();
    machine.run(&["apart", "noted"]);
    let key = "k".repeat(32);
    machine.environment = SimEnvironment::new([("MERGUS_SECRET_PII_KEY", key)], None);
    sold(
        &machine,
        &[
            "ALTER TABLE sales ADD COLUMN email VARCHAR",
            "ALTER TABLE sales ADD COLUMN note VARCHAR",
            "INSERT INTO sales SELECT i, i, i, 'ana' || i || '@shop.example', 'n' \
             FROM range(3, 60) AS r(i)",
        ],
    );
    machine.run(&["apart", "noted"]);
    assert_story!(machine, "found");
}

/// A model stored in raw is not computed again when work holds no result of it.
#[test]
fn mg_req_0526_3_a_stored_result_is_not_computed_again() {
    let mut machine = Machine::new(&[
        SHOP[0],
        SHOP[1],
        (
            "models/cities.sql",
            "SELECT id, city FROM raw.seed__codes\n",
        ),
        ("models/mergus.toml", "[cities]\nmaterialize = true\n"),
    ]);
    if !machine.has_ducklake() {
        return;
    }
    machine.run(&[]);
    let work = machine.root().join(".mergus/work/candidates");
    machine.files.remove_dir_all(&work).unwrap();
    machine.run(&[]);
    assert_story!(machine, "stored");
}
