//! Raw first and whole, then the models (MG-REQ-0754 to MG-REQ-0757), on a project whose two
//! connections have three tables.

mod ended;

use std::time::Duration;

use mergus_ports::Clock as _;
use mergus_runtime::Outcome;

use super::loaded::{operations_change, operations_say, sell};
use super::running::SHOP;
use super::{Argument, Machine, ask, assert_story, flag, option, word};

/// The connection of the till, a database of two tables, and that of the bank.
fn connections(directory: &str) -> [(&'static str, String); 2] {
    let of = |tables: &str| {
        format!(
            "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"{directory}/till.duckdb\"\n\
             {tables}"
        )
    };
    [
        (
            "code/sources/till.toml",
            of("[tables.sales]\nkey = \"id\"\n[tables.stock]\nkey = \"id\"\n"),
        ),
        (
            "code/sources/bank.toml",
            of("[tables.rates]\nkey = \"id\"\n"),
        ),
    ]
}

// size: one project, written whole
/// A shop whose gold comes from the sales and the stock of a till and from the rates of a bank;
/// `None` without DuckLake.
fn shop() -> Option<Machine> {
    let mut machine = Machine::new(&SHOP);
    if !machine.has_lake() {
        return None;
    }
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n",
    );
    let directory = machine.directory.display().to_string().replace('\\', "/");
    for (path, text) in connections(&directory) {
        machine.write(path, &text);
    }
    for table in ["sales", "stock", "rates"] {
        machine.write(
            &format!("code/sources/{table}.model.yaml"),
            &format!("pauta: 1\nname: raw.{table}\nexternal: true\ncolumns: {{id: int64}}\n"),
        );
    }
    for (model, sql) in [
        ("orders", "SELECT id FROM sales\n"),
        (
            "left",
            "SELECT id FROM stock UNION ALL SELECT id FROM rates\n",
        ),
    ] {
        let inputs = match model {
            "orders" => "{sales: raw.sales}",
            _ => "{stock: raw.stock, rates: raw.rates}",
        };
        machine.write(
            &format!("code/models/{model}.model.yaml"),
            &format!(
                "pauta: 1\nname: intermediate.{model}\ninputs: {inputs}\n\
                 code: {{duckdb: {model}.sql}}\ncolumns: {{id: int64}}\n"
            ),
        );
        machine.write(&format!("code/models/{model}.sql"), sql);
    }
    machine.write(
        "code/models/gold/trade/sales.model.yaml",
        "pauta: 1\nname: gold.trade.sales\ninputs: {orders: intermediate.orders}\n\
         code: {duckdb: sales.sql}\ncolumns: {id: int64}\n",
    );
    machine.write(
        "code/models/gold/trade/totals.model.yaml",
        "pauta: 1\nname: gold.trade.totals\n\
         inputs: {sales: gold.trade.sales, left: intermediate.left}\n\
         code: {duckdb: totals.sql}\ncolumns: {\"n\": int64}\n",
    );
    machine.write(
        "code/models/gold/trade/totals.sql",
        "SELECT (SELECT count(*) FROM sales) + (SELECT count(*) FROM \"left\") AS n\n",
    );
    sell(
        &machine,
        &[
            "CREATE TABLE sales (id BIGINT)",
            "INSERT INTO sales VALUES (1), (2)",
            "CREATE TABLE stock (id BIGINT)",
            "INSERT INTO stock VALUES (5)",
            "CREATE TABLE rates (id BIGINT)",
            "INSERT INTO rates VALUES (9)",
        ],
    );
    Some(machine)
}

/// One model at a time, so that the steps end in the order of the plan.
#[cfg(test)]
fn one() -> Argument<'static> {
    option("--max-parallel", "1")
}

/// A day later.
fn next_day(machine: &Machine) {
    machine.clock.sleep(Duration::from_secs(24 * 3600));
}

/// What fails is told each day, and the reports keep the data of before until raw is whole.
#[test]
fn mg_req_0754_models_wait_for_a_complete_raw() {
    let Some(mut machine) = shop() else {
        return;
    };
    ask!(machine, run, RunRequest, one());
    sell(
        &machine,
        &[
            "ALTER TABLE stock RENAME TO lost",
            "INSERT INTO sales VALUES (3)",
        ],
    );
    for _ in 0..3 {
        next_day(&machine);
        ask!(machine, run, RunRequest, one());
    }
    ask!(machine, status, StatusRequest);
    // A change of a model reads the raw of before, not the sales of today.
    machine.write(
        "code/models/gold/trade/sales.sql",
        "SELECT id * 10 AS id FROM orders\n",
    );
    ask!(machine, run, RunRequest, one(), word("gold.trade.sales"));
    sell(&machine, &["ALTER TABLE lost RENAME TO stock"]);
    ask!(machine, run, RunRequest, one());
    ask!(machine, status, StatusRequest);
    // One alert for the days that it failed, which its load resolved.
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 1 OR count(resolved_at) <> 1 THEN error('no alert') END \
         FROM operations.main.alerts WHERE kind = 'run_failed' AND model = 'raw.stock'",
    );
    assert_story!(machine, "complete_raw");
}

/// A run that the schedule starts does not load the tables that a trigger loads by themselves: one
/// of those that fails is not waited for. A person's run loads them all.
#[test]
fn mg_req_0754_1_a_table_with_a_schedule_of_its_own_is_not_waited_for() {
    let Some(mut machine) = shop() else {
        return;
    };
    machine.write(
        "code/project.toml",
        "name = \"shop\"\n[warehouse]\nlocation = \"<gold>\"\n\
         [[triggers]]\nname = \"stock\"\ncron = \"0 * * * *\"\nload = [\"stock\"]\n",
    );
    ask!(machine, run, RunRequest, one());
    sell(
        &machine,
        &[
            "ALTER TABLE stock RENAME TO lost",
            "INSERT INTO sales VALUES (3)",
        ],
    );
    next_day(&machine);
    ask!(
        machine,
        run,
        RunRequest,
        one(),
        option("--retries-left", "3")
    );
    ask!(machine, run, RunRequest, one());
    assert_story!(machine, "own_schedule");
}

/// A table that no model reads, and one that never loaded.
#[test]
fn mg_req_0754_1_a_table_that_nobody_reads_only_warns() {
    let Some(mut machine) = shop() else {
        return;
    };
    let directory = machine.directory.display().to_string().replace('\\', "/");
    machine.write(
        "code/sources/bank.toml",
        &format!("{}[tables.nobody]\n", connections(&directory)[1].1),
    );
    ask!(machine, run, RunRequest, one());
    assert_story!(machine, "nobody_reads");
}

#[test]
fn mg_req_0755_only_a_person_goes_on_without_a_table() {
    let Some(mut machine) = shop() else {
        return;
    };
    let without = option("--without", "stock");
    // It never loaded: there are no rows to go on with, which is `MG-0722`.
    ask!(machine, run, RunRequest, one(), without);
    ask!(machine, run, RunRequest, one(), option("--without", "stoc"));
    ask!(machine, run, RunRequest, one());
    sell(
        &machine,
        &[
            "ALTER TABLE stock RENAME TO lost",
            "INSERT INTO sales VALUES (3)",
        ],
    );
    next_day(&machine);
    ask!(machine, run, RunRequest, one());
    let reason = option("--reason", "the till is being repaired");
    ask!(machine, run, RunRequest, one(), without, reason);
    ask!(machine, status, StatusRequest);
    let upstream = flag("--upstream");
    ask!(
        machine,
        lineage,
        LineageRequest,
        word("gold.trade.totals"),
        upstream
    );
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) = 1 THEN 1 ELSE error('no line says why') END \
         FROM operations.audit_log WHERE line LIKE \
         '%\"reason\":\"the till is being repaired\"%\"without\":[\"raw.stock\"]%'",
    );
    // It held for that run alone; a change of a model reads the raw that the person accepted.
    ask!(machine, run, RunRequest, one());
    machine.write(
        "code/models/gold/trade/sales.sql",
        "SELECT id * 10 AS id FROM orders\n",
    );
    ask!(machine, run, RunRequest, one(), word("gold.trade.sales"));
    assert_story!(machine, "without");
}

/// `optional` serves until its key is removed, but not a table that never loaded.
#[test]
fn mg_req_0755_2_an_optional_table_stops_nothing() {
    let Some(mut machine) = shop() else {
        return;
    };
    let directory = machine.directory.display().to_string().replace('\\', "/");
    let [(till, declared), _] = connections(&directory);
    machine.write(till, &format!("{declared}optional = true\n"));
    sell(&machine, &["ALTER TABLE stock RENAME TO lost"]);
    ask!(machine, run, RunRequest, one());
    sell(&machine, &["ALTER TABLE lost RENAME TO stock"]);
    ask!(machine, run, RunRequest, one());
    sell(&machine, &["ALTER TABLE stock RENAME TO lost"]);
    next_day(&machine);
    ask!(machine, run, RunRequest, one());
    ask!(machine, status, StatusRequest);
    machine.write(till, &declared);
    ask!(machine, run, RunRequest, one());
    assert_story!(machine, "optional");
}

#[test]
fn mg_req_0756_raw_loads_although_models_fail() {
    let Some(mut machine) = shop() else {
        return;
    };
    // A model that no one can read: the loads are made, then it is said.
    machine.write("code/models/orders.model.yaml", "pauta: 1\n");
    ask!(machine, run, RunRequest, one());
    ask!(machine, load, LoadRequest, flag("--dry-run"));
    ask!(machine, load, LoadRequest);
    ask!(machine, load, LoadRequest, word("stock"), word("bank"));
    ask!(machine, load, LoadRequest, word("nothing"));
    // An error in the file of a connection stops that one alone; in the project's, all.
    machine.write("code/sources/bank.toml", "kind = \"bank\"\n");
    ask!(machine, load, LoadRequest);
    machine.write("code/project.toml", "name = 3\n");
    ask!(machine, load, LoadRequest);
    ask!(machine, run, RunRequest, one());
    assert_story!(machine, "models_fail");
}

/// `validate` says that a table begins again, once a load of it took long and until it has a key.
#[test]
fn mg_req_0469_3_a_long_table_without_a_key_is_told() {
    let Some(mut machine) = shop() else {
        return;
    };
    let directory = machine.directory.display().to_string().replace('\\', "/");
    let [_, (bank, declared)] = connections(&directory);
    machine.write(bank, &declared.replace("key = \"id\"\n", ""));
    ask!(machine, run, RunRequest, one());
    let told = |machine: &mut Machine| {
        let found = ask!(machine, validate, ValidateRequest).diagnostics;
        let long = found.into_iter().filter(|found| found.code == "MG-0430");
        let places = long.map(|found| found.location.unwrap());
        places
            .map(|place| (place.file, place.line))
            .collect::<Vec<_>>()
    };
    assert_eq!(told(&mut machine), []);
    operations_change(
        &machine,
        "UPDATE operations.loads SET started_at = \
             strftime(finished_at::TIMESTAMP - INTERVAL 11 MINUTE, '%Y-%m-%dT%H:%M:%S.%gZ')",
    );
    assert_eq!(told(&mut machine), [(bank.to_owned(), Some(4))]);
    machine.write(bank, &declared);
    assert_eq!(told(&mut machine), []);
}

#[test]
fn mg_req_0757_nothing_computed_when_nothing_changed() {
    let Some(mut machine) = shop() else {
        return;
    };
    // Only what never loaded.
    ask!(machine, run, RunRequest, one(), word("gold.trade.sales"));
    ask!(machine, run, RunRequest, one());
    let versions = |machine: &mut Machine| {
        let told = machine.story.borrow().len();
        let done = ask!(machine, versions, VersionsRequest);
        // Their times are those of the store, not of the machine.
        machine.story.borrow_mut().truncate(told);
        match done.outcome {
            Some(Outcome::Result(result)) => result.versions.unwrap(),
            outcome => panic!("{outcome:?}"),
        }
    };
    let before = versions(&mut machine);
    next_day(&machine);
    ask!(machine, plan, PlanRequest);
    ask!(machine, why, WhyRequest, word("gold.trade.sales"));
    ask!(machine, run, RunRequest, one(), word("gold.trade.sales"));
    assert_eq!(versions(&mut machine), before);
    // A load that brings the same rows changes nothing that the models read.
    ask!(machine, run, RunRequest, one());
    let after = versions(&mut machine);
    let added = &after[..after.len() - before.len()];
    assert!(
        added
            .iter()
            .all(|version| version.reason.as_deref() == Some("record of loads")),
        "{added:?}"
    );
    sell(&machine, &["INSERT INTO rates VALUES (10)"]);
    ask!(machine, run, RunRequest, one(), word("+gold.trade.sales"));
    ask!(machine, run, RunRequest, one(), word("+gold.trade.totals"));
    assert_story!(machine, "nothing_changed");
}
