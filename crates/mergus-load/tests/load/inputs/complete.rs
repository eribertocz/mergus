//! What raw holds once the loads ended (MG-REQ-0757.3), and what it lacks (MG-REQ-0754.3).

use std::collections::BTreeSet;
use std::time::Duration;

use mergus_contracts::text;
use mergus_load::{Attach, OlderInput, RawLoads};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock};

use crate::inputs::world::{ERP, World};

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

/// A complete raw is recorded with the tables whose rows are of an earlier load, and only when
/// something of it changed.
#[test]
fn mg_req_0757_3_a_complete_raw_says_what_is_of_an_earlier_load() {
    let project = "name = \"sales\"\n";
    let world = World::new(&[
        ("code/project.toml", project),
        ("code/sources/erp.toml", ERP),
    ]);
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
        let attach: Box<Attach<'_>> = Box::new(|_, _| {
            Err(StepFailure {
                name: "raw.sales".to_owned(),
                rule: None,
                code: Some("MG-0504"),
                message: text!("load-cancelled"),
            })
        });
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
