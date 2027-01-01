//! The loads of a run, before any model is planned (MG-REQ-0753, MG-REQ-0754).

#![cfg(test)]

use std::cell::{Cell, RefCell};
use std::time::Duration;

use mergus_contracts::Text;
use mergus_cycle::{Extracted, Retries, Run, RunError};
use mergus_load::Extraction;
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock, Timestamp};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem, SimRandom};

use crate::run_cycle::fixture::{end, project, work};

/// The code of an error that can pass by itself.
const PASSES: &str = "MG-0402";

/// The code of one that does not.
const STAYS: &str = "MG-0415";

fn files() -> SimFileSystem {
    project(&[("code/project.toml", "name = \"sales\"\n")])
}

fn clock() -> SimClock {
    SimClock::new(7, Timestamp::from_unix_nanos(0), ClockFaults::default())
}

/// The failure of `table` with `code`.
fn failure(table: &str, code: &'static str) -> StepFailure {
    StepFailure {
        rule: None,
        name: table.to_owned(),
        code: Some(code),
        message: Text::verbatim("no network"),
    }
}

/// Runs `extractions` in `run`, whose waits are measured on `clock` and begin with `rest`.
fn extract(
    run: &Run<'_>,
    clock: &SimClock,
    extractions: Vec<Extraction<'_>>,
    rest: &dyn Fn(),
) -> Result<Extracted, RunError> {
    let retries = Retries {
        clock,
        random: &SimRandom::new(7),
        transient: &|code| code == PASSES,
        rest,
    };
    run.extract(extractions, retries)
}

/// A table that fails leaves the others to load, and what can pass is tried again after 1, 2 and
/// 4 minutes, each with its fifth more or less, while the others go on.
#[test]
fn mg_req_0753_a_failed_table_is_tried_again_alone() {
    let (files, clock) = (files(), clock());
    let run = Run::begin(&files, work(), "run1", CancelToken::new()).unwrap();
    let told = RefCell::new(Vec::new());
    // Each table with the code of its failures and how many it has.
    let tables = [
        ("raw.a", PASSES, 2),
        ("raw.b", STAYS, 9),
        ("raw.c", STAYS, 0),
        ("raw.d", PASSES, 9),
    ];
    let minutes = || clock.monotonic().elapsed().as_secs_f64() / 60.0;
    let extractions = tables.map(|(table, code, failures)| {
        let left = Cell::new(failures);
        let (told, minutes) = (&told, &minutes);
        Extraction::new("erp", table, move |_: &CancelToken| {
            told.borrow_mut().push((table, minutes()));
            if left.get() == 0 {
                return Ok(());
            }
            left.set(left.get() - 1);
            Err(failure(table, code))
        })
    });
    let ended = extract(&run, &clock, extractions.into(), &|| ()).unwrap();
    end(run);
    assert!(!ended.cancelled);
    let failed: Vec<&str> = ended.failed.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(failed, ["raw.b", "raw.d"]);

    let told = told.into_inner();
    let first: Vec<&str> = told[..4].iter().map(|(table, _)| *table).collect();
    assert_eq!(first, ["raw.a", "raw.b", "raw.c", "raw.d"]);
    let times = |wanted: &str| -> Vec<f64> {
        let of = told.iter().filter(|(table, _)| *table == wanted);
        of.map(|(_, at)| *at).collect()
    };
    assert_eq!(times("raw.b").len(), 1);
    assert_eq!(times("raw.c").len(), 1);
    for (table, tried) in [("raw.a", 3), ("raw.d", 4)] {
        let times = times(table);
        assert_eq!(times.len(), tried, "{table}: {times:?}");
        for (pair, wait) in times.windows(2).zip([1.0, 2.0, 4.0]) {
            let waited = pair[1] - pair[0];
            // The run looks at its token again every fifth of a second.
            let expected = wait * 0.8..=wait * 1.2 + 0.05;
            assert!(expected.contains(&waited), "{table}: {times:?}");
        }
    }
}

/// A run cancelled before its loads, in one of them or while one waits ends cancelled there.
#[test]
fn mg_req_0754_cancelled_loads_end_the_run() {
    let (files, clock) = (files(), clock());
    let cancel = CancelToken::new();
    let run = Run::begin(&files, work(), "run1", cancel.clone()).unwrap();
    let stops = |code: &'static str| {
        let cancel = cancel.clone();
        Extraction::new("erp", "raw.sales", move |_: &CancelToken| {
            cancel.cancel();
            Err(failure("raw.sales", code))
        })
    };
    let ended = extract(&run, &clock, vec![stops(PASSES)], &|| ()).unwrap();
    assert!(ended.cancelled && ended.failed.is_empty(), "{ended:?}");
    let never = Extraction::new("erp", "raw.sales", |_: &CancelToken| panic!("loaded"));
    assert!(
        extract(&run, &clock, vec![never], &|| ())
            .unwrap()
            .cancelled
    );
    end(run);
}

/// What the loads hold is released as soon as the run has nothing to do but wait, and only then.
#[test]
fn mg_req_0753_2_the_loads_rest_before_a_wait() {
    let (files, clock) = (files(), clock());
    let run = Run::begin(&files, work(), "run1", CancelToken::new()).unwrap();
    let told = RefCell::new(Vec::new());
    let extractions = [("raw.a", 1), ("raw.b", 0)].map(|(table, failures)| {
        let (left, told) = (Cell::new(failures), &told);
        Extraction::new("erp", table, move |_: &CancelToken| {
            told.borrow_mut().push(table);
            if left.get() == 0 {
                return Ok(());
            }
            left.set(left.get() - 1);
            Err(failure(table, PASSES))
        })
    });
    let begun = clock.monotonic();
    let rest = || {
        let mut told = told.borrow_mut();
        if told.last() != Some(&"rest") {
            assert!(clock.monotonic().elapsed() - begun.elapsed() < Duration::from_millis(1));
            told.push("rest");
        }
    };
    extract(&run, &clock, extractions.into(), &rest).unwrap();
    end(run);
    assert_eq!(told.into_inner(), ["raw.a", "raw.b", "rest", "raw.a"]);
}
