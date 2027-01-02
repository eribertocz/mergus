//! MG-REQ-0803.3: the tests of a model that is not published run on its result before its
//! readers, with and without a gold.

use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, sql};
use mergus_sim::WrittenModel;
use serde_json::Value;

use super::{ID, NEEDED, code_of, counted, diagnosed, gold_project, passes};
use crate::new_rows_run::can_publish;
use crate::support::{declare, has_extensions, mergus, new_project, published_in, work_of, write};

/// Two rows, one whose `id` is null.
const FAILING: &str = "SELECT * FROM (VALUES (1), (NULL)) AS rows(id)";

/// The projects of the test `name`, with and without a gold, whose table `a` reads the
/// intermediate `clean`, whose `id` must be there.
#[cfg(test)]
fn projects(name: &str) -> [(PathBuf, bool); 2] {
    let clean = "intermediate.clean";
    let models = [
        WrittenModel::sql(clean, &[], &NEEDED, FAILING),
        WrittenModel::sql("gold.sales.a", &[clean], &ID, "SELECT id FROM clean"),
    ];
    let plain = new_project(&format!("{name}-plain"));
    declare(&plain, &models);
    [(gold_project(name, &models), true), (plain, false)]
}

/// The model and the status of each test of `events`.
#[cfg(test)]
pub(super) fn results(events: &[Value]) -> Vec<(String, String)> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    events
        .iter()
        // A monitor without a history is skipped.
        .filter(|it| it["type"] == "quality_result" && it["status"] != "skipped")
        .map(|it| (text(&it["model"]), text(&it["status"])))
        .collect()
}

/// The names of the models whose step started in `events`.
#[cfg(test)]
pub(super) fn started(events: &[Value]) -> Vec<&str> {
    let steps = events.iter().filter(|it| it["type"] == "step_started");
    steps.map(|it| it["model"].as_str().unwrap()).collect()
}

/// The rows of `quality` of `root` of the model `clean` whose test had one failing row.
#[cfg(test)]
fn journaled(root: &Path) -> usize {
    let query = sql!(
        "SELECT count(*) AS found FROM operations.main.quality \
         WHERE model = 'intermediate.clean' AND kind = 'test' AND failing_rows = 1"
    );
    counted(root, &query)
}

#[test]
fn mg_req_0803_3_a_blocking_test_of_an_intermediate_stops_the_run_before_its_readers() {
    if !can_publish() || !has_extensions() {
        return;
    }
    let clean = "intermediate.clean";
    for (root, gold) in projects("blocking-intermediate") {
        // The result is not reused: the second run computes and tests it again.
        for run in 1..=2 {
            let (events, ended, stderr) = mergus(&root, &["run", "--json"]);
            assert_eq!(ended, Some(2), "{gold} {events:#?} {stderr}");
            let errors = diagnosed(&events, "error");
            assert_eq!(errors.len(), 1, "{events:#?}");
            let (found, message) = errors[0];
            assert_eq!(found, "MG-0660");
            assert!(message.contains("`intermediate.clean`"), "{message}");
            assert!(message.contains("1 of 2 rows"), "{message}");
            assert_eq!(started(&events), [clean], "{gold}");
            assert_eq!(results(&events), [(clean.to_owned(), "failed".to_owned())]);
            assert_eq!(journaled(&root), run, "{gold}");
        }
        let catalog = CatalogStore::local(&RealFileSystem, &published_in(&root));
        assert!(catalog.latest("prod").unwrap().is_none(), "{gold}");
        write(&code_of(&root, "clean"), "SELECT 1 AS id");
        let events = passes(&root, &["run", "--json"]);
        assert_eq!(started(&events), [clean, "gold.sales.a"]);
    }
}

/// The result of a gold model stays in work, where the next run would take it: one whose tests
/// failed in stage 6 is no result.
#[test]
fn mg_req_0803_3_a_result_that_failed_in_stage_6_is_never_available() {
    if !can_publish() {
        return;
    }
    let a = "gold.sales.a";
    // Alone, and with another run of the project alive, which holds its lock.
    for beside in [false, true] {
        // The state of the project is there before the lock of the other run.
        let model = WrittenModel::sql(a, &[], &NEEDED, "SELECT 1 AS id");
        let root = gold_project("failed-before", &[model]);
        passes(&root, &["run", "--json"]);
        write(&code_of(&root, "a"), FAILING);
        let runs = work_of(&root).join("runs");
        RealFileSystem.create_dir_all(&runs).unwrap();
        let lock = || RealFileSystem.lock(&runs.join("live.lock")).unwrap();
        let _held = beside.then(lock);
        for run in 1..=3 {
            let (events, ended, stderr) = mergus(&root, &["run", "--json"]);
            assert_eq!(ended, Some(2), "{beside} {events:#?} {stderr}");
            assert_eq!(started(&events), [a], "{beside} {run}");
            assert_eq!(results(&events), [(a.to_owned(), "failed".to_owned())]);
        }
    }
}
