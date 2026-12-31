//! What raw lacks after the loads of a run, and what the run says of it (MG-REQ-0754.3,
//! MG-REQ-0755).

use std::collections::BTreeSet;
use std::time::Duration;

use mergus_cycle::{GoesOn, Loaded, Loading};
use mergus_ports::{Clock as _, FileSystem as _, Timestamp};

use super::{GONE, Machine, asked, error, load, made, names, till, with};
use crate::project::computed::sold;

/// The names that the models read `names` by.
fn named(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| format!("raw.{name}")).collect()
}

/// The loads of `run_id`, after `days` more days, with no error that passes by itself.
fn after(
    machine: &Machine,
    (run_id, days): (&str, u64),
    change: impl FnOnce(&mut Loading<'_>),
) -> (Timestamp, Loaded) {
    machine.clock.advance(Duration::from_secs(days * 86_400));
    let now = machine.clock.now();
    let loaded = load(machine, run_id, &|_| false, |loading| {
        loading.goes_on = GoesOn::Never;
        change(loading);
    });
    (now, loaded)
}

/// Asks for the table `t01` alone.
fn alone(loading: &mut Loading<'_>) {
    loading.wanted = Some(named(&["t01"]));
}

/// A table that an earlier run left failing is missing until it loads, or a person goes on without
/// it: then raw is complete, with its older rows, also when nothing else loads.
#[test]
fn mg_req_0755_1_a_run_goes_on_without_a_table() {
    let Some(machine) = till("") else {
        return;
    };
    let without = |loading: &mut Loading<'_>| loading.without = named(&["t07"]);
    let (first, loaded) = after(&machine, ("r1", 0), |_| ());
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
    sold(&machine, &["DROP TABLE t07"]);
    let (failed, loaded) = after(&machine, ("r2", 1), |_| ());
    assert!(error(&loaded).1.contains("fails since today"));
    let missing = &loaded.missing[0];
    assert_eq!(missing.failing_since, failed);
    let shown = missing.shown.unwrap();
    assert!(shown >= first && shown < failed);

    // Another that loads alone does not make a mix of two days.
    let (_, loaded) = after(&machine, ("r3", 2), alone);
    assert_eq!(with(&loaded, "succeeded"), ["t01"]);
    let (code, message) = error(&loaded);
    assert_eq!(code, Some(GONE));
    let left = "`raw.t07` did not load in an earlier run";
    assert!(message.contains(left), "{message}");
    assert!(message.contains("has failed for 2 days"), "{message}");
    assert_eq!(loaded.missing, std::slice::from_ref(missing));

    let (_, loaded) = after(&machine, ("r4", 0), |loading| {
        loading.wanted = Some(BTreeSet::new());
        without(loading);
    });
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
    let (_, loaded) = after(&machine, ("r5", 0), alone);
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);

    let (_, loaded) = after(&machine, ("r6", 1), without);
    let nine: Vec<String> = names().into_iter().filter(|name| name != "t07").collect();
    assert_eq!(with(&loaded, "succeeded"), nine);
    assert_eq!(with(&loaded, "failed"), [""; 0]);
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
}

/// A table that never loaded has no rows to go on with.
#[test]
fn mg_req_0755_4_no_run_goes_on_without_a_table_that_never_loaded() {
    let Some(machine) = till("t03") else {
        return;
    };
    let stop = asked(&machine, "r1", &|_| false, |loading| {
        loading.without = named(&["t03"]);
    });
    let told = format!("{:?}", stop.unwrap_err());
    assert!(
        told.contains("MG-0722") && told.contains("raw.t03"),
        "{told}"
    );
}

/// Raw is not complete while a connection cannot be read, so the reports go on with the data that
/// they had.
#[test]
fn mg_req_0756_3_a_broken_connection_leaves_raw_as_it_was() {
    let Some(machine) = till("") else {
        return;
    };
    let shown = |run: &str| {
        sold(&machine, &["DROP TABLE t07"]);
        let (_, loaded) = after(&machine, (run, 0), |_| ());
        made(&machine, "t07");
        loaded.missing[0].shown.unwrap()
    };
    after(&machine, ("r1", 0), |_| ());
    let first = shown("r2");
    let (_, loaded) = after(&machine, ("r3", 1), |loading| loading.broken = true);
    assert_eq!(with(&loaded, "succeeded"), names());
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
    assert_eq!(shown("r4"), first);
    let (now, _) = after(&machine, ("r5", 1), |_| ());
    assert!(shown("r6") >= now);
}

/// An optional table warns, with the day of the rows that the models use, once it loaded.
#[test]
fn mg_req_0755_2_an_optional_table_warns() {
    let Some(machine) = till("t05") else {
        return;
    };
    let path = "code/sources/till.toml";
    let declared = machine.files.read(&machine.root().join(path)).unwrap();
    let declared = String::from_utf8(declared).unwrap();
    let optional = declared.replace("[tables.t05]\n", "[tables.t05]\noptional = true\n");
    machine.write(path, &optional);
    let (_, loaded) = after(&machine, ("r1", 0), |_| ());
    assert_eq!(error(&loaded).0, Some(GONE));
    made(&machine, "t05");
    let (_, loaded) = after(&machine, ("r2", 0), |_| ());
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
    sold(&machine, &["DROP TABLE t05"]);
    let (_, loaded) = after(&machine, ("r3", 2), |_| ());
    assert!(loaded.ended.is_none(), "{:?}", loaded.ended);
    let [warning] = loaded.diagnostics.as_slice() else {
        panic!("{:?}", loaded.diagnostics);
    };
    assert!(warning.warning);
    let told = warning.message.to_string();
    let used = "The models use the rows of `raw.t05` of 2026-11-22";
    assert!(
        told.contains("does not exist") && told.contains(used),
        "{told}"
    );
}
