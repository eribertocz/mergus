//! What raw lacks after the loads of a run, and what the run says of it (MG-REQ-0754.3,
//! MG-REQ-0755).

use std::collections::BTreeSet;
use std::time::Duration;

use mergus_cycle::{GoesOn, Loaded, Loading, RawNow, days_since, raw_now};
use mergus_ports::{Clock as _, FileSystem as _, Timestamp};

use super::{GONE, Machine, asked, error, load, made, names, till, with};
use crate::project::computed::sold;

/// The text of the file `path` of the project.
fn text_of(machine: &Machine, path: &str) -> String {
    let text = machine.files.read(&machine.root().join(path)).unwrap();
    String::from_utf8(text).unwrap()
}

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
    let (_, message) = error(&loaded);
    assert!(message.contains("fails since today"), "{message}");
    // It is told once, with why it failed.
    assert!(message.contains("does not exist"), "{message}");
    assert_eq!(loaded.diagnostics, []);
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
    let declared = text_of(&machine, path);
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

/// Says that `t05` and `t08` are optional and that `t08` and `t09` have a schedule of their own.
fn with_exceptions(machine: &Machine) {
    let path = "code/sources/till.toml";
    let mut declared = text_of(machine, path);
    for table in ["t05", "t08"] {
        let named = format!("[tables.{table}]\n");
        declared = declared.replace(&named, &format!("{named}optional = true\n"));
    }
    machine.write(path, &declared);
    let shop = text_of(machine, "code/project.toml");
    let trigger = "[[triggers]]\nname = \"own\"\nload = [\"t08\", \"t09\"]\ncron = \"0 6 * * *\"\n";
    machine.write("code/project.toml", &format!("{shop}{trigger}"));
}

/// Declares a model that reads `t05`, `t07`, `t08` and `t09`.
fn with_reader(machine: &Machine) {
    let model = "pauta: 1\nname: intermediate.all\n\
                 inputs: {t05: raw.t05, t07: raw.t07, t08: raw.t08, t09: raw.t09}\n\
                 code: {duckdb: all.sql}\ncolumns: {id: int64}\n";
    machine.write("code/models/all.model.yaml", model);
    let sql = "SELECT id FROM t05 JOIN t07 USING (id) JOIN t08 USING (id) JOIN t09 USING (id)\n";
    machine.write("code/models/all.sql", sql);
}

/// Raw as `status` tells it: the tables that a model reads and that fail, but for one that serves
/// its older rows, by `optional` or by a schedule of its own, and one that a person accepted.
#[test]
fn mg_req_0754_3_what_raw_lacks_now() {
    let Some(machine) = till("t05") else {
        return;
    };
    with_exceptions(&machine);
    let now = || raw_now(&machine.ports(), &machine.view().unwrap().read).unwrap();
    assert_eq!(now(), RawNow::default());
    with_reader(&machine);
    let lacks = |table: &str, since: Timestamp| {
        let found = now();
        assert_eq!(found.missing.len(), 1, "{:?}", found.missing);
        assert_eq!(found.missing[0].table, format!("raw.{table}"));
        assert_eq!(found.missing[0].failing_since, since);
        assert_eq!(found.missing[0].code.as_deref(), Some(GONE));
        found.completed_at
    };

    // One that never loaded has no older rows.
    let (since, _) = after(&machine, ("r1", 0), |_| ());
    assert_eq!(lacks("t05", since), None);
    made(&machine, "t05");
    let (complete, _) = after(&machine, ("r2", 0), |_| ());
    assert_eq!(now().missing, []);
    assert_eq!(now().completed_at, Some(complete));
    sold(
        &machine,
        &[
            "DROP TABLE t05",
            "DROP TABLE t07",
            "DROP TABLE t08",
            "DROP TABLE t09",
        ],
    );
    let (since, _) = after(&machine, ("r3", 1), |_| ());
    assert_eq!(lacks("t07", since), Some(complete));
    after(&machine, ("r4", 1), |loading| {
        loading.without = named(&["t07"]);
        loading.read = Some(named(&["t07"]));
    });
    assert_eq!(now().missing, []);
    assert!(now().completed_at > Some(complete));
}

#[test]
fn mg_req_0754_3_the_days_that_a_table_fails_are_whole() {
    let hour = 3_600_000_000_000;
    let days = |since: i128, now: i128| {
        let [since, now] = [since, now].map(|hours| Timestamp::from_unix_nanos(hours * hour));
        days_since(since, now)
    };
    assert_eq!(
        [days(5, 5), days(5, 28), days(5, 29), days(5, 78)],
        [0, 0, 1, 3]
    );
    assert_eq!(days(78, 5), 0);
}

/// Each published table that comes from the older rows, through others too, says so, and no other.
#[test]
fn mg_req_0755_3_a_published_table_names_its_older_rows() {
    let Some(mut machine) = till("") else {
        return;
    };
    for (path, name, input) in [
        ("step", "intermediate.step", "raw.t07"),
        ("gold/shop/late", "gold.shop.late", "intermediate.step"),
        ("gold/shop/fresh", "gold.shop.fresh", "raw.t01"),
    ] {
        let file = path.rsplit('/').next().unwrap();
        let declared = format!(
            "pauta: 1\nname: {name}\ninputs: {{it: {input}}}\ncode: {{duckdb: {file}.sql}}\n\
             columns: {{id: int64}}\n"
        );
        machine.write(&format!("code/models/{path}.model.yaml"), &declared);
        machine.write(&format!("code/models/{path}.sql"), "SELECT id FROM it\n");
    }
    machine.run(&[]);
    assert!(!machine.story().contains("older"), "{}", machine.story());
    sold(&machine, &["DROP TABLE t07"]);
    machine.clock.advance(Duration::from_secs(86_400));
    machine.without = named(&["t07"]);
    machine.run(&[]);
    let story = machine.story();
    let (_, older) = story.split_once("$ older ").unwrap();
    let told: Vec<&str> = older.lines().take(2).collect();
    assert_eq!(told, ["gold.shop.late", "raw.t07 2026-11-22T23:15:14.000Z"]);
    assert!(!older.contains("$ older"), "{older}");
}
