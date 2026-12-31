//! What one command leaves for the next: a load that makes raw complete, and a publication that a
//! stopped command did not end (MG-REQ-0754.4, MG-REQ-0906.4).

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem as _;

use super::super::files_of;
use super::super::loaded::sell;
use super::{Machine, ask, connections, one, shop, word};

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
