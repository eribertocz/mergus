//! MG-REQ-0711: the fingerprint of a model holds the value of each run parameter it reads, so
//! one that reads the time of the run is never taken from an earlier run.

use std::path::Path;
use std::time::Duration;

use mergus_ports::Clock;
use mergus_ports::real::RealClock;

use super::{gold_project, passes};
use crate::new_rows_run::{actions, can_publish};
use crate::parameters_run::{of_day, today};
use crate::support::{has_extensions, new_project, write};

/// Waits until the clock shows another second than `$run_time` had in the last run.
#[cfg(test)]
fn next_second() {
    // The parameter counts whole seconds.
    RealClock::new().sleep(Duration::from_millis(1_100));
}

/// The models the command `args` computes in `root`, in plan order, and those it skips.
#[cfg(test)]
fn planned(root: &Path, args: &[&str]) -> (Vec<String>, Vec<String>) {
    let events = passes(root, args);
    let (computed, skipped): (Vec<_>, Vec<_>) = actions(&events)
        .into_iter()
        .partition(|(_, action)| action == "compute");
    let names = |steps: Vec<(String, String)>| steps.into_iter().map(|(name, _)| name).collect();
    (names(computed), names(skipped))
}

#[test]
fn mg_req_0711_a_model_that_reads_the_time_of_the_run_is_computed_in_every_run() {
    if !can_publish() {
        return;
    }
    let models = [
        ("timed.sql", "SELECT 1 AS id, $run_time AS moment"),
        ("gold/sales/a.sql", "SELECT id, moment FROM timed"),
        (
            "gold/sales/direct.sql",
            "SELECT 1 AS id, $run_time AS moment",
        ),
        ("gold/sales/dated.sql", "SELECT 1 AS id, $run_date AS day"),
        ("gold/sales/plain.sql", "SELECT 1 AS id"),
    ];
    let root = gold_project("timed-runs", &models);
    let run = ["run", "--json"];
    let day = today();
    let (computed, skipped) = planned(&root, &run);
    assert_eq!((computed.len(), skipped.len()), (5, 0));
    for _ in 0..2 {
        next_second();
        let (computed, skipped) = planned(&root, &run);
        // Every model that is not computed again is skipped: `dated` too on the same day.
        assert_eq!(computed.len() + skipped.len(), 5);
        assert!(skipped.contains(&"plain".to_owned()), "{skipped:?}");
        let mut computed = of_day(&day, computed);
        computed.sort();
        assert_eq!(computed, ["a", "direct", "timed"]);
    }
}

#[test]
fn mg_req_0711_the_run_parameters_enter_the_fingerprint_without_gold() {
    if !has_extensions() {
        return;
    }
    let root = new_project("timed-plain-runs");
    let models = root.join("code/models");
    write(&models.join("timed.sql"), "SELECT $run_time AS moment");
    write(&models.join("plain.sql"), "SELECT 1 AS id");
    let run = ["run", "--json"];
    planned(&root, &run);
    next_second();
    let (computed, skipped) = planned(&root, &run);
    assert_eq!(
        (computed, skipped),
        (vec!["timed".to_owned()], vec!["plain".to_owned()])
    );
}
