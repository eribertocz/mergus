//! The runs of a project that loads a source, and what they write down.

use mergus_ports::{
    Clock as _, Database as _, DatabaseLocation, Extension, SqlText, SqlValue, sql,
};

use super::running::SHOP;
use super::{Machine, ask, assert_story, flag, option, word};

/// The project of [`SHOP`] whose orders are the sales of a till, a database; `None` without
/// DuckLake.
fn till() -> Option<Machine> {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return None;
    }
    let directory = machine.directory.display().to_string().replace('\\', "/");
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    );
    machine.write(
        "code/sources/till.toml",
        &format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{directory}/till.duckdb\"\n\
             [tables.sales]\nkey = \"id\"\nincremental = \"sold_at\"\ndeletes = \"none\"\n"
        ),
    );
    machine.write("code/models/orders.sql", "SELECT id FROM raw.till__sales\n");
    sell(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT, sold_at TIMESTAMP)",
            "INSERT INTO sales VALUES (1, '2026-11-20 10:00:00'), (2, '2026-11-21 10:00:00')",
        ],
    );
    Some(machine)
}

/// Runs `statements` on the till of `machine`.
fn sell(machine: &Machine, statements: &[&'static str]) {
    let till = DatabaseLocation::File(machine.directory.join("till.duckdb"));
    let mut session = machine.database.connect(&till).unwrap();
    for &statement in statements {
        session.execute(&SqlText::external(statement), &[]).unwrap();
    }
}

/// Runs `statement`, which fails when it does not find what it looks for, on the operations of
/// `machine`.
fn operations_say(machine: &Machine, statement: &'static str) {
    let mut session = machine
        .database
        .connect(&DatabaseLocation::InMemory)
        .unwrap();
    let file = machine.ops.file().unwrap().display().to_string();
    session.load_extension(Extension::Sqlite).unwrap();
    let attach = sql!("ATTACH ? AS operations (TYPE sqlite, READ_ONLY)");
    session.execute(&attach, &[SqlValue::Text(file)]).unwrap();
    session.execute(&SqlText::external(statement), &[]).unwrap();
}

#[test]
fn mg_req_1331_the_loads_of_a_model_say_how_far_they_read() {
    let Some(mut machine) = till() else {
        return;
    };
    ask!(machine, run, RunRequest);
    ask!(machine, why, WhyRequest, word("sales"));
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "watermarks");
}

#[test]
fn mg_req_1121_2_a_table_that_is_not_fresh_is_in_breach() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write("code/macros/one.sql", "CREATE MACRO same(a) AS a;\n");
    machine.write(
        "code/models/gold/trade/sales.sql",
        "SELECT same(id) AS id FROM orders\n",
    );
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    ask!(machine, run, RunRequest);
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, status, StatusRequest);
    ask!(machine, why, WhyRequest, word("sales"));
    // A project that cannot be read, here for its macros, judges no table.
    machine.write("code/macros/one.sql", "CREATE MACRO same(a) AS;\n");
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "breach");
}

/// A run that loads nothing of what `sales` reads ends with a breach of `sales`.
#[test]
fn mg_req_0732_1_a_breach_at_the_end_of_a_run_opens_an_incident() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    machine.write("code/models/gold/trade/apart.sql", "SELECT 1 AS id\n");
    ask!(machine, run, RunRequest);
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 0 THEN error('a breach') END FROM operations.main.alerts \
         WHERE kind = 'freshness_breach'",
    );
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, run, RunRequest, word("apart"));
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 1 THEN error('no breach') END FROM operations.main.alerts \
         WHERE kind = 'freshness_breach'",
    );
}

#[test]
fn mg_req_1102_2_a_run_writes_down_what_it_loads_and_checks() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "code/models/mergus.toml",
        "[orders.warnings]\nnot_null = [\"id\"]\n",
    );
    ask!(machine, run, RunRequest);
    sell(
        &machine,
        &[
            "ALTER TABLE sales ADD COLUMN quantity BIGINT",
            "INSERT INTO sales VALUES (3, '2026-11-22 10:00:00', 4)",
        ],
    );
    ask!(machine, run, RunRequest);
    // What reads the gold tables refuses their schema, and the gate is forced.
    machine.git.refuses = true;
    let totals = "SELECT count(*) AS total FROM sales\n";
    machine.write("code/models/gold/trade/totals.sql", totals);
    ask!(machine, run, RunRequest);
    let reason = option("--reason", "agreed");
    ask!(machine, run, RunRequest, flag("--force-schema"), reason);
    assert_story!(machine, "written_down");
    for statement in [
        "SELECT CASE WHEN count(*) = 0 THEN error('no loads') END FROM operations.main.loads",
        "SELECT CASE WHEN count(*) = 0 THEN error('no lineage') END FROM operations.main.lineage",
    ] {
        operations_say(&machine, statement);
    }
}
