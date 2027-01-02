//! Each table of raw loads alone (MG-REQ-0753), and which tables a run loads (MG-REQ-0754,
//! MG-REQ-0757.1).

use std::collections::BTreeSet;
use std::fmt::Write as _;

use mergus_cycle::{
    Executed, GoesOn, Loaded, Loading, Run, RunError, Stop, WorkContext, forget_loads, run_loads,
};
use mergus_ports::{Clock as _, FileSystem as _, quote_identifier, sql};

use super::Machine;
use super::computed::sold;
use super::story::Told;

mod lacks;

/// The code of a table that its source does not have.
const GONE: &str = "MG-0408";

/// The ten tables of the till.
fn names() -> [String; 10] {
    std::array::from_fn(|at| format!("t{:02}", at + 1))
}

/// The connection `till`, which loads `tables`.
fn declared(tables: &[String]) -> String {
    let mut declared = "kind = \"database\"\nengine = \"duckdb\"\n\
                        location = \"<directory>/till.duckdb\"\n"
        .to_owned();
    for name in tables {
        writeln!(declared, "[tables.{name}]\nkey = \"id\"").unwrap();
    }
    declared
}

/// A project whose till has ten tables with one row each, all but `lost`.
fn till(lost: &str) -> Option<Machine> {
    let declared = declared(&names());
    let mut models = Vec::new();
    for name in names() {
        models.push((
            format!("code/sources/{name}.model.yaml"),
            format!("pauta: 1\nname: raw.{name}\nexternal: true\ncolumns: {{id: int64}}\n"),
        ));
    }
    let project = "name = \"shop\"\n[warehouse]\nlocation = \"<directory>/raw\"\n";
    let mut entries = vec![
        ("code/project.toml", project),
        ("code/sources/till.toml", &declared),
    ];
    entries.extend(
        models
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str())),
    );
    let machine = Machine::new(&entries);
    if !machine.has_ducklake() {
        return None;
    }
    for name in names().iter().filter(|name| *name != lost) {
        made(&machine, name);
    }
    Some(machine)
}

/// Makes the table `name` of the till, with one row.
fn made(machine: &Machine, name: &str) {
    let table = quote_identifier(name);
    let made = sql!("CREATE TABLE {table} AS SELECT 1::BIGINT AS id", table);
    sold(machine, &[made.as_str()]);
}

/// The loads of the run `run_id`, which `change` says more of.
fn load<'s>(
    machine: &'s Machine,
    run_id: &str,
    transient: &'s dyn Fn(&str) -> bool,
    change: impl FnOnce(&mut Loading<'s>),
) -> Loaded {
    asked(machine, run_id, transient, change).unwrap()
}

/// As [`load`], for a run that can be stopped before its loads end.
fn asked<'s>(
    machine: &'s Machine,
    run_id: &str,
    transient: &'s dyn Fn(&str) -> bool,
    change: impl FnOnce(&mut Loading<'s>),
) -> Result<Loaded, Stop> {
    let view = machine.view().unwrap();
    let work = machine.work();
    let run = Run::begin(&machine.files, &work, run_id, machine.cancel.clone()).unwrap();
    let context = WorkContext {
        ports: machine.ports(),
        database: &machine.database,
        python: None,
        scratch: run.scratch().to_path_buf(),
        work: work.clone(),
    };
    let mut loading = Loading::whole(transient, &|_| Some(GONE));
    change(&mut loading);
    let mut told = Told(String::new(), None);
    let of = (&view.read, &view.every);
    let loaded = run_loads(&context, &run, of, &loading, &mut told);
    let _ = run.finish(Ok(Executed::Cancelled));
    loaded
}

/// The tables of the rows of `loaded` with `status`.
fn with(loaded: &Loaded, status: &str) -> Vec<String> {
    let rows = loaded.rows.iter().filter(|row| row["status"] == status);
    let mut tables: Vec<String> = rows
        .map(|row| row["table_name"].as_str().unwrap().to_owned())
        .collect();
    tables.sort();
    tables
}

/// The error that ended `loaded`.
fn error(loaded: &Loaded) -> (Option<&'static str>, String) {
    match loaded.ended.as_ref().unwrap() {
        Err(error) => (
            error.code(),
            mergus_contracts::Told::text(error).to_string(),
        ),
        ended => panic!("{ended:?}"),
    }
}

#[test]
fn mg_req_0753_only_the_failed_table_is_loaded_again() {
    let Some(machine) = till("t07") else {
        return;
    };
    let never = |_: &str| false;
    // With an error that stays, the other nine load, and the table and its error are named.
    let first = load(&machine, "r1", &never, |_| ());
    let nine: Vec<String> = names().into_iter().filter(|name| name != "t07").collect();
    assert_eq!(with(&first, "succeeded"), nine);
    let (code, message) = error(&first);
    assert_eq!(code, Some(GONE));
    assert!(message.contains("raw.t07"), "{message}");
    assert!(
        message.contains("`raw.t07` fails since today, so no model was computed"),
        "{message}"
    );
    assert_eq!(first.missing.len(), 1);
    assert_eq!(first.missing[0].table, "raw.t07");
    assert_eq!(first.missing[0].shown, None);

    // One that goes on with it loads that table alone, once its source answers again.
    let tried = std::cell::Cell::new(0);
    let answers = |code: &str| {
        assert_eq!(code, GONE);
        tried.set(tried.get() + 1);
        if tried.get() == 2 {
            made(&machine, "t07");
        }
        true
    };
    let before = machine.clock.now();
    let second = load(&machine, "r2", &answers, |loading| {
        loading.goes_on = GoesOn::Always;
    });
    assert!(second.ended.is_none(), "{:?}", second.ended);
    assert_eq!(with(&second, "succeeded"), ["t07"]);
    assert_eq!(tried.get(), 2);
    // After 1 and 2 minutes, a fifth more or less.
    let waited = machine.clock.now().unix_nanos() - before.unix_nanos();
    let minute = 60_000_000_000;
    assert!(
        (minute * 24 / 10..=minute * 37 / 10).contains(&waited),
        "{waited}"
    );

    // The next run, which goes on with none, loads all of them.
    let third = load(&machine, "r3", &never, |_| ());
    assert_eq!(with(&third, "succeeded"), names());
    assert_eq!(third.missing, []);
}

/// A run after one that was interrupted loads only what that one had not.
#[test]
fn mg_req_0753_5_an_interrupted_run_is_gone_on_with() {
    let Some(mut machine) = till("t06") else {
        return;
    };
    let cancel = machine.cancel.clone();
    let interrupts = |_: &str| {
        cancel.cancel();
        true
    };
    let first = load(&machine, "r1", &interrupts, |_| ());
    assert!(matches!(first.ended, Some(Ok(Executed::Cancelled))));
    let done = with(&first, "succeeded");
    assert_eq!(done, names()[..5]);
    machine.cancel = mergus_ports::CancelToken::new();
    made(&machine, "t06");
    let second = load(&machine, "r2", &|_| false, |_| ());
    assert!(second.ended.is_none(), "{:?}", second.ended);
    assert_eq!(with(&second, "succeeded"), names()[5..]);
}

/// A run that goes on with every load of one that was interrupted loads nothing, and computes the
/// rows that they left.
#[test]
fn mg_req_0753_5_a_run_that_goes_on_with_every_load_computes_their_rows() {
    let Some(mut machine) = till("") else {
        return;
    };
    let model = "pauta: 1\nname: intermediate.ids\ninputs: {t: raw.t01}\n\
                 code: {duckdb: ids.sql}\ncolumns: {id: int64}\n";
    machine.write("code/models/ids.model.yaml", model);
    machine.write("code/models/ids.sql", "SELECT id FROM t");
    machine.run(&[]);
    machine.clock.advance(std::time::Duration::from_secs(60));
    sold(&machine, &["INSERT INTO t01 VALUES (2)", "DROP TABLE t10"]);
    let cancel = machine.cancel.clone();
    let interrupts = |_: &str| {
        cancel.cancel();
        true
    };
    let first = load(&machine, "r1", &interrupts, |_| ());
    assert!(matches!(first.ended, Some(Ok(Executed::Cancelled))));
    assert_eq!(with(&first, "succeeded"), names()[..9]);
    machine.cancel = mergus_ports::CancelToken::new();
    machine.clock.advance(std::time::Duration::from_secs(60));
    // Nobody declares the one that failed any more.
    machine.write("code/sources/till.toml", &declared(&names()[..9]));
    let gone = machine.root().join("code/sources/t10.model.yaml");
    machine.files.remove_file(&gone).unwrap();
    machine.run(&[]);
    let story = machine.story.borrow();
    let last = story.rsplit("loaded ").next().unwrap();
    assert!(last.starts_with("[]"), "{last}");
    assert!(last.contains("\"intermediate.ids\": 2"), "{last}");
}

/// Loads that are asked never to go on load it all, and leave nothing to go on with.
#[test]
fn mg_req_0753_5_a_load_by_name_goes_on_with_nothing() {
    let Some(machine) = till("") else {
        return;
    };
    let never = |_: &str| false;
    let two = |loading: &mut Loading<'_>| {
        loading.wanted = Some(["raw.t01", "raw.t02"].map(str::to_owned).into());
        loading.goes_on = GoesOn::Never;
    };
    assert_eq!(
        with(&load(&machine, "r1", &never, two), "succeeded"),
        ["t01", "t02"]
    );
    assert_eq!(
        with(&load(&machine, "r2", &never, two), "succeeded"),
        ["t01", "t02"]
    );
    let all = load(&machine, "r3", &never, |loading| {
        loading.goes_on = GoesOn::Always;
    });
    assert_eq!(with(&all, "succeeded"), names());
    // What it leaves is worth going on with for half a day.
    let on = |loading: &mut Loading<'_>| loading.goes_on = GoesOn::Always;
    assert_eq!(
        with(&load(&machine, "r4", &never, on), "succeeded").len(),
        0
    );
    let loads = |run: &str, after: u64| {
        let after = std::time::Duration::from_secs(after);
        machine.clock.advance(after);
        with(&load(&machine, run, &never, on), "succeeded")
    };
    assert_eq!(loads("r5", 12 * 3600 - 1), [""; 0]);
    assert_eq!(loads("r6", 1), names());
    // Once its models are published, nobody goes on with it.
    assert_eq!(loads("r7", 0), [""; 0]);
    forget_loads(&machine.ports(), &machine.work()).unwrap();
    assert_eq!(loads("r8", 0), names());
    forget_loads(&machine.ports(), &machine.work()).unwrap();
    forget_loads(&machine.ports(), &machine.work()).unwrap();
}

/// A table that is needed loads only when it never did, and none leaves the last complete raw.
#[test]
fn mg_req_0757_1_a_table_that_never_loaded_is_loaded() {
    let Some(machine) = till("t03") else {
        return;
    };
    let never = |_: &str| false;
    let named = |names: &[&str]| -> BTreeSet<String> {
        names.iter().map(|name| format!("raw.{name}")).collect()
    };
    let needed = |loading: &mut Loading<'_>| {
        loading.wanted = Some(BTreeSet::new());
        loading.read = Some(named(&["t01", "t02"]));
        loading.needed = named(&["t01", "t02"]);
        loading.goes_on = GoesOn::Never;
    };
    assert_eq!(
        with(&load(&machine, "r1", &never, needed), "succeeded"),
        ["t01", "t02"]
    );
    let again = load(&machine, "r2", &never, needed);
    assert_eq!((again.rows.len(), again.ended.is_none()), (0, true));

    // A table that nobody reads warns, and raw is complete without it (MG-REQ-0754.1).
    let extra = load(&machine, "r3", &never, |loading| {
        needed(loading);
        loading.wanted = Some(named(&["t03", "t04"]));
    });
    assert!(extra.ended.is_none(), "{:?}", extra.ended);
    assert_eq!(with(&extra, "succeeded"), ["t04"]);
    assert_eq!(extra.diagnostics.len(), 1);
    assert!(extra.diagnostics[0].warning);

    // Another that is read and never loaded has no rows to go on with (MG-REQ-0755.4).
    let ended = load(&machine, "r4", &never, |loading| {
        needed(loading);
        loading.read = Some(named(&["t01", "t03"]));
        loading.needed = named(&["t03"]);
    });
    assert!(matches!(ended.ended, Some(Err(RunError::Extraction(_)))));
}
