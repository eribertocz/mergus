//! What one command leaves for the next: a load that makes raw complete, and a publication that a
//! stopped command did not end (MG-REQ-0754.4, MG-REQ-0906.4).

use std::path::{Path, PathBuf};

use arrow::array::AsArray as _;
use arrow::datatypes::Int64Type;
use mergus_ports::{FileSystem as _, RETRIES, sql};
use mergus_runtime::{Done, Outcome};

use super::super::files_of;
use super::super::loaded::{operations, operations_say, sell};
use super::{Machine, ask, connections, one, option, shop, word};

/// What happened on `machine` while `does` ran.
#[cfg(test)]
fn said(machine: &mut Machine, does: impl FnOnce(&mut Machine)) -> String {
    let told = machine.story.borrow().len();
    does(machine);
    machine.story.borrow_mut().split_off(told)
}

/// The run of the sales alone, which loads nothing that already loaded.
#[cfg(test)]
fn sales(machine: &mut Machine) -> String {
    said(machine, |machine| {
        let done = ask!(machine, run, RunRequest, one(), word("gold.trade.sales"));
        assert_eq!(done.exit_code, 0, "{}", machine.story());
    })
}

/// A load of its own makes raw complete, and the models read it next. One of a project with a
/// connection that cannot be read does not.
#[test]
fn mg_req_0754_4_a_load_makes_raw_complete() {
    let Some(mut machine) = shop() else {
        return;
    };
    ask!(machine, run, RunRequest, one());
    let started = |told: &str| told.contains("step_started");
    let directory = machine.directory.display().to_string().replace('\\', "/");
    let [_, (bank, declared)] = connections(&directory);
    sell(&machine, &["INSERT INTO sales VALUES (3)"]);
    machine.write(bank, "kind = \"bank\"\n");
    ask!(machine, load, LoadRequest);
    machine.write(bank, &declared);
    assert!(!started(&sales(&mut machine)));
    ask!(machine, load, LoadRequest);
    assert!(started(&sales(&mut machine)));

    // One that lacks a table does not say that it loaded them.
    let done = ask!(machine, load, LoadRequest);
    assert!(done.outcome.is_some());
    sell(&machine, &["ALTER TABLE stock RENAME TO lost"]);
    let done = ask!(machine, load, LoadRequest);
    assert!(done.outcome.is_none(), "{:?}", done.outcome);
}

/// A command that stopped after the commit of its publication and before its pointer.
#[test]
fn mg_req_0906_4_the_next_command_that_writes_ends_a_publication() {
    let Some(mut machine) = shop() else {
        return;
    };
    ask!(machine, run, RunRequest, one());
    let files = files_of(&machine.files, Path::new("/"));
    let mut pointers = files
        .into_iter()
        .filter(|(path, _)| path.ends_with("envs/prod/latest"));
    let (pointer, before): (PathBuf, Vec<u8>) = pointers.next().unwrap();
    machine.write(
        "code/models/gold/trade/sales.sql",
        "SELECT id * 10 AS id FROM orders\n",
    );
    assert!(sales(&mut machine).contains("step_started"));
    let after = machine.files.read(&pointer).unwrap();
    assert_ne!(after, before);
    machine.files.write(&pointer, &before).unwrap();

    // One that only reads leaves it.
    ask!(machine, status, StatusRequest);
    assert_eq!(machine.files.read(&pointer).unwrap(), before);
    let told = sales(&mut machine);
    assert!(
        told.contains("stopped before its end is finished"),
        "{told}"
    );
    assert!(!told.contains("step_started"), "{told}");
    assert_eq!(machine.files.read(&pointer).unwrap(), after);
    let told = sales(&mut machine);
    assert!(
        !told.contains("stopped before its end is finished"),
        "{told}"
    );
}

/// A run whose models cannot be read loads raw whole, or the connections that it names, and says
/// what else failed.
#[test]
fn mg_req_0756_1_what_a_run_loads_although_its_models_fail() {
    let Some(mut machine) = shop() else {
        return;
    };
    ask!(machine, run, RunRequest, one());
    let path = Path::new(super::super::ROOT).join("code/models/orders.model.yaml");
    let model = String::from_utf8(machine.files.read(&path).unwrap()).unwrap();
    let model = move |machine: &mut Machine, reads: bool| {
        let text = if reads { &model } else { "pauta: 1\n" };
        machine.write("code/models/orders.model.yaml", text);
    };
    sell(&machine, &["INSERT INTO sales VALUES (3)"]);
    model(&mut machine, false);
    ask!(machine, run, RunRequest, one(), word("source:bank"));
    operations_say(
        &machine,
        "SELECT CASE WHEN count(*) <> 4 OR count(*) FILTER (table_name = 'rates') <> 2 \
         THEN error('it loads the bank alone') END FROM operations.main.loads",
    );
    ask!(machine, run, RunRequest, one());
    model(&mut machine, true);
    assert!(sales(&mut machine).contains("step_started"));

    sell(&machine, &["ALTER TABLE stock RENAME TO lost"]);
    model(&mut machine, false);
    let done = ask!(machine, run, RunRequest, one());
    let codes: Vec<&str> = done.diagnostics.iter().map(|it| it.code).collect();
    assert_eq!(
        codes,
        ["MG-0659", "MG-0658", "MG-0658", "MG-0658", "MG-0408"]
    );
    // Raw still lacks it, with the code that it failed with, when another one loads.
    let done = ask!(machine, load, LoadRequest, word("bank"));
    let codes: Vec<&str> = done.diagnostics.iter().map(|it| it.code).collect();
    assert_eq!(codes, ["MG-0408"]);
}

/// How many times the sales loaded.
#[cfg(test)]
fn loads(machine: &Machine) -> i64 {
    let mut session = operations(
        machine,
        &sql!("ATTACH ? AS operations (TYPE sqlite, READ_ONLY)"),
    );
    let count = sql!("SELECT count(*) FROM operations.main.loads WHERE table_name = 'sales'");
    let rows = session.query_arrow(&count, &[]).unwrap();
    rows[0].column(0).as_primitive::<Int64Type>().value(0)
}

/// A new try of a scheduled run goes on with the loads of the one before, which ends once its
/// models are published.
#[test]
fn mg_req_0753_5_a_new_try_goes_on_with_the_loads() {
    let Some(mut machine) = shop() else {
        return;
    };
    let tried = |machine: &mut Machine, left: &str| {
        let left = option("--retries-left", left);
        ask!(machine, run, RunRequest, one(), left);
        loads(machine)
    };
    sell(&machine, &["ALTER TABLE stock RENAME TO lost"]);
    let first = RETRIES.to_string();
    let second = (RETRIES - 1).to_string();
    assert_eq!(tried(&mut machine, &first), 1);
    assert_eq!(tried(&mut machine, &first), 2);
    assert_eq!(tried(&mut machine, &second), 2);
    sell(&machine, &["ALTER TABLE lost RENAME TO stock"]);
    assert_eq!(tried(&mut machine, &second), 2);
    // Its models were published: the next one begins again.
    assert_eq!(tried(&mut machine, &second), 3);
    machine.write(
        "code/models/orders.sql",
        "SELECT id + CAST(error('no orders') AS BIGINT) AS id FROM sales\n",
    );
    assert_eq!(tried(&mut machine, &first), 4);
    assert_eq!(tried(&mut machine, &second), 4);
}

/// `preview --at` shows the rows that the version had.
#[test]
fn mg_req_0680_5_a_preview_shows_a_version() {
    let Some(mut machine) = shop() else {
        return;
    };
    ask!(machine, run, RunRequest, one());
    let table = word("gold.trade.sales");
    let versions = match ask!(machine, versions, VersionsRequest, table).outcome {
        Some(Outcome::Result(result)) => result.versions.unwrap(),
        outcome => panic!("{outcome:?}"),
    };
    let before = versions[0].number.to_string();
    sell(&machine, &["INSERT INTO sales VALUES (3)"]);
    ask!(machine, run, RunRequest, one());
    let at = option("--at", &before);
    let rows = |done: Done| match done.outcome {
        Some(Outcome::Result(result)) => result.preview.unwrap().row_count,
        outcome => panic!("{outcome:?}"),
    };
    let then = rows(ask!(machine, preview, PreviewRequest, table, at));
    let now = rows(ask!(machine, preview, PreviewRequest, table));
    assert_eq!((then, now), (2, 3));
}
