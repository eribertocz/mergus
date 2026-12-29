//! The runs of a project that loads a source, and what they write down.

use std::path::Path;

use mergus_ports::real::RealFileSystem;
use mergus_ports::{Clock as _, Database as _, DatabaseLocation, FileSystem as _, SqlText};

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
        "project.toml",
        &format!(
            "name = \"shop\"\n[gold]\nprofile = \"local\"\nlocation = \"<gold>\"\n\
             [raw]\nprofile = \"local\"\nlocation = \"{directory}/raw\"\n\
             [ops]\nprofile = \"local\"\nlocation = \"{directory}/ops\"\n"
        ),
    );
    machine.write(
        "sources/till.toml",
        &format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{directory}/till.duckdb\"\n\
             [tables.sales]\nkey = \"id\"\nincremental = \"sold_at\"\ndeletes = \"none\"\n"
        ),
    );
    machine.write("models/orders.sql", "SELECT id FROM raw.till__sales\n");
    for zone in ["raw", "ops"] {
        RealFileSystem
            .create_dir_all(&machine.directory.join(zone))
            .unwrap();
    }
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

/// The catalogs of the loads and the ops tables are real files: the files of the project of `machine` say they
/// are there.
fn show_catalogs(machine: &Machine) {
    for zone in ["raw", "ops"] {
        let catalog = machine.directory.join(zone).join("catalog.ducklake");
        let folder: &Path = catalog.parent().unwrap();
        machine.files.create_dir_all(folder).unwrap();
        machine.files.write(&catalog, b"").unwrap();
    }
    let ops = machine.directory.join("ops/ops.duckdb");
    machine.files.write(&ops, b"").unwrap();
}

#[test]
fn mg_req_1331_the_loads_of_a_model_say_how_far_they_read() {
    let Some(mut machine) = till() else {
        return;
    };
    ask!(machine, run, RunRequest);
    show_catalogs(&machine);
    ask!(machine, why, WhyRequest, word("sales"));
    ask!(machine, status, StatusRequest);
    assert_story!(machine, "watermarks");
}

#[test]
fn mg_req_1121_2_a_table_that_is_not_fresh_is_in_breach() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write("macros/one.sql", "CREATE MACRO same(a) AS a;\n");
    machine.write(
        "models/gold/trade/sales.sql",
        "SELECT same(id) AS id FROM orders\n",
    );
    machine.write(
        "models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    ask!(machine, run, RunRequest);
    show_catalogs(&machine);
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, status, StatusRequest);
    ask!(machine, why, WhyRequest, word("sales"));
    // A project that cannot be read, here for its macros, judges no table.
    machine.write("macros/one.sql", "CREATE MACRO same(a) AS;\n");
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
        "models/gold/trade/mergus.toml",
        "[sales]\nfresh = \"1 hour\"\n",
    );
    machine.write("models/gold/trade/apart.sql", "SELECT 1 AS id\n");
    ask!(machine, run, RunRequest);
    show_catalogs(&machine);
    let opens = |machine: &Machine, expected: &'static str| {
        let file = DatabaseLocation::File(machine.ops.file.clone());
        let mut session = machine.ops.connect(&file).unwrap();
        session.execute(&SqlText::external(expected), &[]).unwrap();
    };
    opens(
        &machine,
        "SELECT CASE WHEN count(*) <> 0 THEN error('a breach') END FROM ops.ops.alerts \
         WHERE kind = 'freshness_breach'",
    );
    machine
        .clock
        .sleep(std::time::Duration::from_secs(3 * 3600));
    ask!(machine, run, RunRequest, word("apart"));
    opens(
        &machine,
        "SELECT CASE WHEN count(*) <> 1 THEN error('no breach') END FROM ops.ops.alerts \
         WHERE kind = 'freshness_breach'",
    );
}

#[test]
fn mg_req_1102_2_a_run_writes_down_what_it_loads_and_checks() {
    let Some(mut machine) = till() else {
        return;
    };
    machine.write(
        "models/mergus.toml",
        "[orders.warnings]\nnot_null = [\"id\"]\n",
    );
    ask!(machine, run, RunRequest);
    show_catalogs(&machine);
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
    machine.write("models/gold/trade/totals.sql", totals);
    ask!(machine, run, RunRequest);
    let reason = option("--reason", "agreed");
    ask!(machine, run, RunRequest, flag("--force-schema"), reason);
    assert_story!(machine, "written_down");
    let ops = DatabaseLocation::File(machine.ops.file.clone());
    let mut session = machine.ops.connect(&ops).unwrap();
    for statement in [
        "SELECT CASE WHEN count(*) = 0 THEN error('no loads') END FROM ops.ops.loads",
        "SELECT CASE WHEN count(*) = 0 THEN error('no lineage') END FROM ops.ops.lineage",
    ] {
        session.execute(&SqlText::external(statement), &[]).unwrap();
    }
}
