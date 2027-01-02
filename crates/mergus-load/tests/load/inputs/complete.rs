//! What raw holds once the loads ended (MG-REQ-0757.3), and what it lacks (MG-REQ-0754.3).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use arrow::array::AsArray;
use mergus_contracts::text;
use mergus_load::{Attach, InputStores, LOADS, OlderInput, RawLoads, optional_tables};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock, FileSystem};
use mergus_source::DEFAULT_OVERLAP;

use crate::inputs::fixture::{self, attach_after, row};
use crate::inputs::world::{ALL, ERP, World, at};
use crate::inputs::{COUNTRIES, PROJECT};

/// The names `tables`.
#[cfg(test)]
fn names(tables: &[&str]) -> BTreeSet<String> {
    tables.iter().map(|table| (*table).to_owned()).collect()
}

/// Runs every load of `loads`, whatever fails, and ends them with a complete raw of what the
/// models read, `raw.sales`, without the tables `without`.
#[cfg(test)]
fn ended(loads: &RawLoads<'_>, without: &[&str]) {
    for mut load in loads.extractions() {
        load.run(&CancelToken::new()).ok();
    }
    loads
        .end(Some((&names(&["raw.sales"]), &names(without))))
        .unwrap();
}

/// The project with the source `erp`, as `erp`.
#[cfg(test)]
fn project(erp: &str) -> World {
    World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", erp),
    ])
}

/// The failure of a source that does not answer.
#[cfg(test)]
fn no_answer() -> StepFailure {
    StepFailure {
        rule: None,
        name: "erp".to_owned(),
        code: Some("MG-0504"),
        message: text!("load-cancelled"),
    }
}

/// The name of each load of `loads` that fails.
#[cfg(test)]
fn failing(loads: &RawLoads<'_>) -> Vec<String> {
    let mut loads = loads.extractions();
    let failed = loads
        .iter_mut()
        .filter_map(|load| load.run(&CancelToken::new()).err());
    failed.map(|failed| failed.name).collect()
}

/// A run that goes on with an earlier one loads again only what did not load well since.
#[test]
fn mg_req_0753_5_what_loaded_since_is_not_loaded_again() {
    let world = project(ERP);
    let project = world.read();
    let began = world.clock.now();
    ended(&world.loads(&project), &[]);
    let after = |since| {
        let attach: Box<Attach<'_>> = Box::new(|_, _| Err(no_answer()));
        let loads = world.loads_of(&project, Some(since), world.stores(), attach);
        failing(&loads)
    };
    assert!(after(began).is_empty());
    world.clock.advance(Duration::from_secs(3600));
    let later = world.clock.now();
    assert_eq!(after(later).len(), 1);
    // It fails since then, although it loaded well after `began`.
    assert_eq!(after(began).len(), 1);
}

/// Nothing of a stopped source is read, and each of its tables says so with its own name; one that
/// is read in place has no load to record. What an unfinished load kept stays while the file of
/// some connection cannot be read, since nobody knows what it declares.
#[test]
fn mg_req_0756_3_the_tables_of_a_stopped_source_fail() {
    let in_place = ERP.replace("kind =", "raw = false\nkind =");
    for (erp, recorded) in [(ERP, 1), (in_place.as_str(), 0)] {
        let world = project(erp);
        let project = world.read();
        let left = at("loads/dev/left");
        let stopped = |source: &str| {
            world.files.create_dir_all(&left).unwrap();
            let stores = InputStores {
                stopped: BTreeMap::from([(source.to_owned(), no_answer())]),
                ..world.stores()
            };
            let attach: Box<Attach<'_>> = Box::new(|_, _| Err(no_answer()));
            world.loads_of(&project, None, stores, attach)
        };
        let loads = stopped("erp");
        assert!(!world.files.exists(&left).unwrap());
        assert_eq!(failing(&loads), ["raw.sales"]);
        assert_eq!(world.commits(), recorded, "{erp}");
        stopped("another");
        assert!(world.files.exists(&left).unwrap());
    }
}

/// Only a table that says `optional = true` is one that the models can go on without.
#[test]
fn mg_req_0755_2_a_table_says_that_it_is_optional() {
    let table = |name: &str, optional: &str| {
        format!("[tables.{name}]\nkey = \"id\"\ndeletes = \"none\"\n{optional}\n")
    };
    let erp = [
        ERP.to_owned(),
        table("Rates", "optional = true"),
        table("stock", "optional = false"),
    ];
    let project = project(&erp.concat()).read();
    let optional = optional_tables(&project.configuration);
    assert_eq!(optional, names(&["raw.rates"]));
}

/// A complete raw is recorded with the tables whose rows are of an earlier load, and only when
/// something of it changed.
#[test]
fn mg_req_0757_3_a_complete_raw_says_what_is_of_an_earlier_load() {
    let world = project(ERP);
    let project = world.read();
    let last = || world.loads(&project).last_complete().unwrap();
    assert_eq!(last(), None);
    let state = || {
        let states = world.loads(&project).states(&names(&["raw.sales"]));
        states.unwrap().remove("raw.sales")
    };
    let first = world.clock.now();
    ended(&world.loads(&project), &[]);
    let whole = last().unwrap();
    assert!(whole.older.is_empty());
    let sales = state().unwrap();
    assert_eq!((sales.failing_since, &sales.code), (None, &None));
    let loaded_at = sales.loaded_at.unwrap();
    assert!(loaded_at >= first && whole.at >= loaded_at);

    // The source does not answer: raw goes on with the rows of before, which it says.
    world.clock.advance(Duration::from_secs(3600));
    let refused = || {
        let attach: Box<Attach<'_>> = Box::new(|_, _| Err(no_answer()));
        world.loads_with(&project, attach)
    };
    let failed = world.clock.now();
    ended(&refused(), &["raw.sales"]);
    let without = last().unwrap();
    let table = "raw.sales".to_owned();
    assert_eq!(without.older, [OlderInput { table, loaded_at }]);
    assert!(without.at > whole.at);
    let sales = state().unwrap();
    assert!(sales.failing_since.is_some_and(|since| since >= failed));
    assert_eq!(sales.loaded_at, Some(loaded_at));
    assert_eq!(sales.code.as_deref(), Some("MG-0504"));
}

/// The project with the source `erp` and the seed `countries`, which a model reads.
#[cfg(test)]
fn with_seed() -> World {
    let declared = "pauta: 1\nname: raw.seed__countries\nexternal: true\n\
                    columns: {code: string, population: int64}\n";
    let model = "pauta: 1\nname: intermediate.codes\ninputs: {codes: raw.seed__countries}\n\
                 code: {duckdb: codes.sql}\ncolumns: {code: string}\n";
    let world = World::new(&[
        ("code/project.toml", PROJECT),
        ("code/sources/erp.toml", ERP),
        ("code/sources/seed__countries.model.yaml", declared),
        ("code/models/codes.model.yaml", model),
        ("code/models/codes.sql", "SELECT code FROM codes"),
    ]);
    world.write("code/seeds/countries.csv", COUNTRIES.as_bytes());
    world
}

/// A run that was stopped after its loads and before it recorded the raw that they left: the one
/// that goes on with them records it, whether it loads the rest or nothing. Then nothing is new.
#[test]
fn mg_req_0757_3_a_run_that_goes_on_records_what_another_loaded() {
    let world = with_seed();
    let project = world.read();
    let read = names(&["raw.sales", "raw.seed__countries"]);
    let last = || world.loads(&project).last_complete().unwrap();
    for (already, whole) in [(0, true), (1, true), (2, true), (2, false)] {
        world.clock.advance(Duration::from_secs(60));
        let before = last();
        let began = world.clock.now();
        world.clock.advance(Duration::from_secs(1));
        let interrupted = world.loads(&project);
        for load in interrupted.extractions().iter_mut().take(already) {
            load.run(&CancelToken::new()).unwrap();
        }
        drop(interrupted);
        assert_eq!(last(), before);

        world.clock.advance(Duration::from_secs(1));
        let goes_on = || {
            let rows = [row(1, 10, Some(1)), row(2, 20, Some(2))];
            let attach: Box<Attach<'_>> = Box::new(move |_, care| {
                let chunk = care.budget().chunk_rows.get();
                Ok(fixture::attach(&rows, Some(chunk), DEFAULT_OVERLAP, &ALL))
            });
            world.loads_of(&project, Some(began), world.stores(), attach)
        };
        let loads = goes_on();
        for mut load in loads.extractions() {
            load.run(&CancelToken::new()).unwrap();
        }
        // One that does not say that raw is complete records nothing.
        let version = loads.end(whole.then_some((&read, &names(&[])))).unwrap();
        drop(loads);
        if !whole {
            assert_eq!(last(), before);
            continue;
        }
        let recorded = last().unwrap();
        assert_eq!(Some(&recorded.version), version.as_ref(), "{already}");
        assert!(before.is_none_or(|before| recorded.at > before.at));
        // At the same time and later, nothing is new.
        let commits = world.commits();
        for _ in 0..2 {
            goes_on().end(Some((&read, &names(&[])))).unwrap();
            assert_eq!(last().as_ref(), Some(&recorded));
            world.clock.advance(Duration::from_secs(60));
        }
        assert_eq!(world.commits(), commits);
    }
}

/// Nothing is recorded again while raw is as it was: only another table of an earlier load, a load
/// that ended, although it changed nothing, or one that changed a row, make another complete raw.
#[test]
fn mg_req_0757_3_a_complete_raw_is_recorded_when_something_changed() {
    let world = project(ERP);
    let project = world.read();
    let last = || world.loads(&project).last_complete().unwrap().unwrap();
    ended(&world.loads(&project), &[]);
    let first = last();
    let end = |without: &[&str]| {
        world.clock.advance(Duration::from_secs(60));
        let (read, without) = (names(&["raw.sales"]), names(without));
        world.loads(&project).end(Some((&read, &without))).unwrap();
        last()
    };
    let commits = world.commits();
    assert_eq!(end(&[]), first);
    assert_eq!(world.commits(), commits);
    let without = end(&["raw.sales"]);
    assert_eq!(without.older.len(), 1);
    assert_eq!(end(&["raw.sales"]), without);
    let again = end(&[]);
    assert!(again.older.is_empty() && again.at > without.at);

    // The same rows.
    world.clock.advance(Duration::from_secs(60));
    ended(&world.loads(&project), &[]);
    let same = last();
    assert!(same.at > again.at);
    // Another row.
    world.clock.advance(Duration::from_secs(60));
    let rows = [
        row(1, 10, Some(1)),
        row(2, 20, Some(2)),
        row(3, 30, Some(3)),
    ];
    let attach: Box<Attach<'_>> = Box::new(move |_, care| {
        let chunk = care.budget().chunk_rows.get();
        let columns = ["sale_id", "amount", "updated_at", "removed"];
        Ok(attach_after(
            &rows,
            &[2],
            Some(chunk),
            DEFAULT_OVERLAP,
            &columns,
            Vec::new(),
        ))
    });
    ended(&world.loads_with(&project, attach), &[]);
    let more = last();
    assert!(more.at > same.at && more.version != same.version);
    assert_eq!(world.store.latest("raw.sales").num_rows(), 3);
}

/// A source that does not answer is asked once for all its tables, each of which fails by its name
/// and is recorded with the watermark it had.
#[test]
fn mg_req_0753_2_a_source_that_does_not_answer_fails_each_of_its_tables() {
    let stock = "\n[tables.stock]\nkey = \"id\"\ndeletes = \"none\"\n";
    let both = project(&format!("{ERP}{stock}"));
    let read = both.read();
    let asked = Rc::new(Cell::new(0));
    let count = Rc::clone(&asked);
    let attach: Box<Attach<'_>> = Box::new(move |_, _| {
        count.set(count.get() + 1);
        Err(no_answer())
    });
    let loads = both.loads_with(&read, attach);
    assert_eq!(failing(&loads), ["raw.sales", "raw.stock"]);
    assert_eq!(asked.get(), 1);
    assert_eq!(failing(&loads), ["raw.sales", "raw.stock"]);
    assert_eq!(asked.get(), 2);

    let world = project(ERP);
    let read = world.read();
    let refused = || world.loads_with(&read, Box::new(|_, _| Err(no_answer())));
    failing(&refused());
    ended(&world.loads(&read), &[]);
    failing(&refused());
    let registry = world.store.latest(LOADS);
    let of = |name: &str| -> Vec<Option<&str>> {
        let column = registry.column_by_name(name).unwrap();
        column.as_string::<i32>().iter().collect()
    };
    assert_eq!(of("result"), ["failed", "ok", "failed"].map(Some));
    let mode = of("mode");
    assert_eq!((mode[0], mode[2]), (Some("full"), Some("incremental")));
    let (before, after) = (of("watermark_before"), of("watermark_after"));
    assert!(after[1].is_some());
    assert_eq!(before[2], after[1]);
}

/// A source is not held after a load of it that failed, nor while the run rests: the file of a
/// DuckDB can be written then. Else it is attached once.
#[test]
fn mg_req_0753_2_a_source_is_released_before_it_is_tried_again() {
    let stock = "\n[tables.stock]\nkey = \"id\"\ndeletes = \"none\"\n";
    for (erp, missing, asked_twice) in [
        (ERP.to_owned(), vec![], 1),
        (format!("{ERP}{stock}"), vec!["raw.stock"], 2),
    ] {
        let world = project(&erp);
        let read = world.read();
        let asked = Rc::new(Cell::new(0));
        let count = Rc::clone(&asked);
        let attach: Box<Attach<'_>> = Box::new(move |_, care| {
            count.set(count.get() + 1);
            Ok(fixture::attach(
                &[row(1, 10, Some(1)), row(2, 20, Some(2))],
                Some(care.budget().chunk_rows.get()),
                DEFAULT_OVERLAP,
                &ALL,
            ))
        });
        let loads = world.loads_with(&read, attach);
        assert_eq!(failing(&loads), missing);
        assert_eq!(failing(&loads), missing);
        assert_eq!(asked.get(), asked_twice);
        loads.rest();
        assert_eq!(failing(&loads), missing);
        assert_eq!(asked.get(), asked_twice + 1);
        loads.end(None).unwrap();
        loads.rest();
    }
}
