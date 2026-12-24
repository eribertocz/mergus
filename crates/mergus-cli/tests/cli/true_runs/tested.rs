//! MG-REQ-0803.3 and MG-REQ-0803.4: the tests of a model that is not published run on its
//! result before its readers, with and without a gold.

use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, SqlText, sql};
use serde_json::Value;

use super::{counted, diagnosed, gold_project, manifest, model, passes};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{has_extensions, mergus, new_project, write};

const CHECKS: &str = "[clean]\nchecks = { not_null = [\"id\"] }\n";
const WARNINGS: &str = "[clean]\nwarnings = { not_null = [\"id\"] }\n";

/// Two rows, one whose `id` is null.
const FAILING: &str = "SELECT * FROM (VALUES (1), (NULL)) AS rows(id)";

/// The projects of the test `name`, with and without a gold, whose table `a` reads the
/// intermediate `clean`, with `options`.
#[cfg(test)]
fn projects(name: &str, options: &str) -> Vec<(PathBuf, bool)> {
    let files = [
        ("clean.sql", FAILING),
        ("mergus.toml", options),
        ("gold/sales/a.sql", "SELECT id FROM clean"),
    ];
    let plain = new_project(&format!("{name}-plain"));
    for (path, text) in files {
        write(&model(&plain, path), text);
    }
    vec![(gold_project(name, &files), true), (plain, false)]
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

/// The `ops.quality` rows of `root` of the model `clean`: the status and the failing rows.
#[cfg(test)]
fn journaled(root: &Path) -> usize {
    let query = sql!(
        "SELECT count(*) AS found FROM ops.ops.quality WHERE model = 'clean' \
         AND kind = 'test' AND failing_rows = 1"
    );
    counted(root, &query)
}

#[test]
fn mg_req_0803_3_a_blocking_test_of_an_intermediate_stops_the_run_before_its_readers() {
    if !can_publish() || !has_extensions() {
        return;
    }
    for (root, gold) in projects("blocking-intermediate", CHECKS) {
        // The result is not reused: the second run computes and tests it again.
        for run in 1..=2 {
            let (events, code, stderr) = mergus(&root, &["run", "--json"]);
            assert_eq!(code, Some(2), "{gold} {events:#?} {stderr}");
            let errors = diagnosed(&events, "error");
            assert_eq!(errors.len(), 1, "{events:#?}");
            let (code, message) = errors[0];
            assert_eq!(code, "MG-0804");
            assert!(message.contains("`clean`"), "{message}");
            assert!(message.contains("1 of 2 rows"), "{message}");
            assert_eq!(started(&events), ["clean"], "{gold}");
            assert_eq!(
                results(&events),
                [("clean".to_owned(), "failed".to_owned())]
            );
            assert_eq!(journaled(&root), run, "{gold}");
        }
        let catalog = CatalogStore::local(&RealFileSystem, &root.join("gold"));
        assert!(catalog.latest("prod").unwrap().is_none(), "{gold}");
        write(&model(&root, "clean.sql"), "SELECT 1 AS id");
        let events = passes(&root, &["run", "--json"]);
        assert_eq!(started(&events), ["clean", "a"]);
    }
}

#[test]
fn mg_req_0803_3_a_warning_of_an_intermediate_is_told_and_the_run_goes_on() {
    if !can_publish() || !has_extensions() {
        return;
    }
    for (root, gold) in projects("warned-intermediate", WARNINGS) {
        let events = passes(&root, &["run", "--json"]);
        assert_eq!(started(&events), ["clean", "a"], "{gold}");
        assert_eq!(
            results(&events)[0],
            ("clean".to_owned(), "warned".to_owned())
        );
        assert_eq!(journaled(&root), 1, "{gold}");
        if gold {
            assert_eq!(manifest(&root).tables[0].row_count, Some(2));
        }
        let skipped = [("clean", "skip"), ("a", "skip")];
        let skipped = skipped.map(|(name, action)| (name.to_owned(), action.to_owned()));
        assert_eq!(actions(&passes(&root, &["run", "--json"])), skipped);
    }
}

/// `orders` names `customers`, which reads it when `reads`.
#[cfg(test)]
fn related(name: &str, reads: bool, id: u32) -> PathBuf {
    let id = SqlText::external(id.to_string());
    let customers = if reads {
        sql!("SELECT DISTINCT {id} AS id FROM orders", id)
    } else {
        sql!("SELECT {id} AS id", id)
    };
    let root = new_project(name);
    let files = [
        ("orders.sql", "SELECT 7 AS customer"),
        ("customers.sql", customers.as_str()),
        ("report.sql", "SELECT customer FROM orders"),
        (
            "mergus.toml",
            "[orders]\nchecks = { relationship = { customer = \"customers.id\" } }\n",
        ),
    ];
    for (path, text) in files {
        write(&model(&root, path), text);
    }
    root
}

#[test]
fn mg_req_0803_4_a_test_that_names_another_model_runs_once_both_are_computed() {
    if !has_extensions() {
        return;
    }
    for reads in [false, true] {
        let root = related(&format!("related-{reads}"), reads, 7);
        let events = passes(&root, &["run", "--json"]);
        assert_eq!(
            results(&events),
            [("orders".to_owned(), "passed".to_owned())]
        );
        let position = |name: &str| started(&events).iter().position(|it| *it == name);
        assert_eq!(position("orders") < position("customers"), reads);
        assert!(position("orders") < position("report"));

        let root = related(&format!("unrelated-{reads}"), reads, 8);
        for first in [true, false] {
            let (events, code, stderr) = mergus(&root, &["run", "--json"]);
            assert_eq!(code, Some(2), "{events:#?} {stderr}");
            assert_eq!(diagnosed(&events, "error")[0].0, "MG-0804");
            assert!(started(&events).contains(&"orders"), "{events:#?}");
            // The other readers wait for the tests that do not wait for a reader. The second run
            // finds the result of `customers`, so that nothing waits for it.
            let read = started(&events).contains(&"report");
            assert_eq!(read, reads && first, "{events:#?}");
        }
    }
}

#[test]
fn mg_req_0803_4_a_named_model_left_out_is_computed_or_read() {
    if !can_publish() {
        return;
    }
    let root = related("named-left-out", false, 7);
    let events = passes(&root, &["run", "--json", "orders"]);
    assert_eq!(started(&events), ["customers", "orders"]);

    let files = [
        ("orders.sql", "SELECT 7 AS customer"),
        ("gold/sales/a.sql", "SELECT 7 AS id"),
        ("gold/sales/b.sql", "SELECT 7 AS customer"),
        (
            "mergus.toml",
            "[orders]\nchecks = { relationship = { customer = \"a.id\" } }\n",
        ),
        (
            "gold/sales/mergus.toml",
            "[b]\nchecks = { relationship = { customer = \"a.id\" } }\n",
        ),
    ];
    let root = gold_project("named-published", &files);
    // The table `a` is published, not selected, and has no result yet.
    let (events, code, _) = mergus(&root, &["run", "--json", "orders"]);
    assert_eq!(code, Some(1), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0720");
    passes(&root, &["run", "--json"]);
    write(&model(&root, "orders.sql"), "SELECT 3 + 4 AS customer");
    write(
        &model(&root, "gold/sales/b.sql"),
        "SELECT 3 + 4 AS customer",
    );
    let events = passes(&root, &["run", "--json", "orders", "b"]);
    let mut found = results(&events);
    found.sort();
    let passed = |name: &str| (name.to_owned(), "passed".to_owned());
    assert_eq!(found, [passed("b"), passed("orders")]);
}

/// A result no run tests again needs nothing its tests name; one that is computed, or that gold
/// does not hold yet, does.
#[test]
fn mg_req_0803_4_only_the_tests_that_run_need_the_model_they_name() {
    if !can_publish() {
        return;
    }
    let related = |model: &str| {
        let check = "checks = { relationship = { id = \"a.id\" } }";
        ["[", model, "]\n", check, "\n"].concat()
    };
    let (inner, outer) = (related("orders"), related("b"));
    let files = [
        ("orders.sql", "SELECT 7 AS id"),
        ("mergus.toml", inner.as_str()),
        ("gold/sales/a.sql", "SELECT 7 AS id"),
        ("gold/sales/b.sql", "SELECT 7 AS id"),
        ("gold/sales/c.sql", "SELECT 7 AS id"),
        ("gold/sales/mergus.toml", outer.as_str()),
    ];
    let root = gold_project("named-by-tests", &files);
    let needed = |command: &str, severity: &str| {
        let (events, _, _) = mergus(&root, &[command, "--json", "orders", "b"]);
        let found = diagnosed(&events, severity).into_iter();
        let codes: Vec<String> = found.map(|(code, _)| code.to_owned()).collect();
        (codes, results(&events))
    };
    let nothing = (Vec::new(), Vec::new());
    let stale = (vec!["MG-0720".to_owned()], Vec::new());
    passes(&root, &["run", "--json"]);
    assert_eq!(needed("run", "error"), nothing);
    // The result of `a` is old from here on, and nothing needs it.
    write(&model(&root, "gold/sales/a.sql"), "SELECT 6 + 1 AS id");
    assert_eq!(needed("plan", "warning"), nothing);
    assert_eq!(needed("run", "error"), nothing);
    // The new result of `b` is in work, but not in gold, when the test of another model fails.
    write(&model(&root, "gold/sales/a.sql"), "SELECT 7 AS id");
    write(&model(&root, "gold/sales/b.sql"), "SELECT 3 + 4 AS id");
    assert_eq!(needed("plan", "warning"), nothing);
    write(&model(&root, "gold/sales/c.sql"), "SELECT NULL::INT AS id");
    let checked = [outer.as_str(), "[c]\nchecks = { not_null = [\"id\"] }\n"].concat();
    write(&model(&root, "gold/sales/mergus.toml"), &checked);
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(2), "{events:#?}");
    write(&model(&root, "gold/sales/a.sql"), "SELECT 6 + 1 AS id");
    assert_eq!(needed("run", "error"), stale);
    // One to compute needs it in a plan too.
    write(&model(&root, "gold/sales/b.sql"), "SELECT 2 + 5 AS id");
    assert_eq!(needed("plan", "warning"), stale);
}

/// The tests see the time the run started, wherever they run.
#[test]
fn mg_req_0804_2_the_run_time_of_a_test_is_that_of_the_run() {
    let expression = "$run_time > TIMESTAMP '2026-01-01' AND $run_time < TIMESTAMP '2200-01-01'";
    let checks = ["checks = { expect = [\"", expression, "\"] }\n"].concat();
    let clean = ["[clean]\n", &checks].concat();
    let plain = has_extensions().then(|| new_project("test-time-plain"));
    let gold = can_publish().then(|| {
        let table = ["[a]\n", &checks].concat();
        let files = [
            ("gold/sales/a.sql", "SELECT id FROM clean"),
            ("gold/sales/mergus.toml", table.as_str()),
        ];
        gold_project("test-time", &files)
    });
    for (root, tested) in [(plain, 1), (gold, 2)] {
        let Some(root) = root else { continue };
        write(&model(&root, "clean.sql"), "SELECT 1 AS id");
        write(&model(&root, "mergus.toml"), &clean);
        let events = passes(&root, &["run", "--json"]);
        let found = results(&events);
        assert_eq!(found.len(), tested, "{events:#?}");
        assert!(found.iter().all(|(_, status)| status == "passed"));
    }
}

/// A run that withholds its publication, since it computes one gold model and reuses another,
/// tests the computed one in stage 5, against the table of `prod` that the test names.
#[test]
fn mg_req_0803_4_a_withheld_run_tests_against_the_model_a_test_names() {
    if !can_publish() {
        return;
    }
    let files = [
        ("gold/sales/a.sql", "SELECT 7 AS id"),
        ("gold/sales/b.sql", "SELECT 7 AS id"),
        (
            "gold/sales/mergus.toml",
            "[b]\nchecks = { relationship = { id = \"a.id\" } }\n",
        ),
    ];
    let root = gold_project("named-withheld", &files);
    let toml = root.join("project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[environments.dev-ana]\ngold = { profile = \"local\", location = \"dev\" }\n");
    write(&toml, &text);
    passes(&root, &["run", "--json"]);
    let work = root.join(".mergus").join("work").join("candidates");
    RealFileSystem.remove_dir_all(&work).unwrap();
    for (sql, code, status) in [
        ("SELECT 3 + 4 AS id", 0, "passed"),
        ("SELECT 4 + 4 AS id", 2, "failed"),
    ] {
        write(&model(&root, "gold/sales/b.sql"), sql);
        let (events, ended, stderr) = mergus(&root, &["run", "--json", "--env", "dev-ana"]);
        assert_eq!(ended, Some(code), "{events:#?} {stderr}");
        assert_eq!(results(&events), [("b".to_owned(), status.to_owned())]);
        let warnings = diagnosed(&events, "warning").into_iter();
        let withheld = warnings.filter(|(code, _)| *code == "MG-1205").count();
        assert_eq!(withheld, usize::from(code == 0), "{events:#?}");
    }
}

/// The unpublished model a gold test names is read from the result this run computed, then, once
/// that one left the work zone, from the raw store.
#[test]
fn mg_req_0803_4_a_gold_test_reads_the_unpublished_model_it_names() {
    if !can_publish() || !has_extensions() {
        return;
    }
    let files = [
        ("customers.sql", "SELECT 7 AS id"),
        ("mergus.toml", "[customers]\nmaterialize = true\n"),
        ("gold/sales/a.sql", "SELECT 7 AS id"),
        (
            "gold/sales/mergus.toml",
            "[a]\nchecks = { relationship = { id = \"customers.id\" } }\n",
        ),
    ];
    let root = gold_project("named-unpublished", &files);
    let passed = [("a".to_owned(), "passed".to_owned())];
    let events = passes(&root, &["run", "--json"]);
    assert_eq!(results(&events), passed);
    assert!(started(&events).contains(&"customers"), "{events:#?}");

    let work = root.join(".mergus").join("work").join("candidates");
    RealFileSystem.remove_dir_all(&work).unwrap();
    write(&model(&root, "gold/sales/a.sql"), "SELECT 3 + 4 AS id");
    let events = passes(&root, &["run", "--json"]);
    assert_eq!(results(&events), passed);
    assert_eq!(started(&events), ["a"]);
}

/// The result of a gold model stays in work, where a run without a gold, which tests it in
/// stage 5, would take it: one whose tests failed in stage 6 is no result.
#[test]
fn mg_req_0803_3_a_result_that_failed_in_stage_6_is_never_available() {
    if !can_publish() {
        return;
    }
    let checks = CHECKS.replace("clean", "a");
    let files = [
        ("gold/sales/a.sql", FAILING),
        ("gold/sales/mergus.toml", checks.as_str()),
    ];
    // Alone, and with another run of the project alive, which holds its lock.
    for beside in [false, true] {
        let root = gold_project("failed-before", &files);
        // The state of the project is there before the lock of the other run.
        write(&model(&root, "gold/sales/a.sql"), "SELECT 1 AS id");
        passes(&root, &["run", "--json"]);
        write(&model(&root, "gold/sales/a.sql"), FAILING);
        let runs = root.join(".mergus").join("work").join("runs");
        RealFileSystem.create_dir_all(&runs).unwrap();
        let lock = || RealFileSystem.lock(&runs.join("live.lock")).unwrap();
        let _held = beside.then(lock);
        let toml = root.join("project.toml");
        let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
        let plain = &text[..text.find("[gold]").unwrap()];
        for text in [text.as_str(), plain, plain] {
            write(&toml, text);
            let (events, code, stderr) = mergus(&root, &["run", "--json"]);
            assert_eq!(code, Some(2), "{beside} {events:#?} {stderr}");
            assert_eq!(started(&events), ["a"], "{beside} {text}");
            assert_eq!(results(&events), [("a".to_owned(), "failed".to_owned())]);
        }
    }
}
