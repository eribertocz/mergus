//! MG-REQ-0803.3: a result whose blocking tests did not run yet, since its run failed before
//! them, is no result of a run that does not test it.

use std::path::{Path, PathBuf};

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use super::tested::{results, started};
use super::{diagnosed, gold_project, model, passes};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{mergus, write};

const CHECKS: &str = "[a]\nchecks = { not_null = [\"id\"] }\n";

/// The project `name` whose run computed the gold model `a`, with the rows of `sql`, then failed
/// before stage 6 tested them.
#[cfg(test)]
fn failed_before_the_tests(name: &str, sql: &str) -> PathBuf {
    let files = [
        ("gold/sales/a.sql", sql),
        ("gold/sales/mergus.toml", CHECKS),
        ("reader.sql", "SELECT id FROM a"),
        ("stop.sql", "SELECT CAST('x' AS INT) AS id FROM a"),
    ];
    let root = gold_project(name, &files);
    let (events, code, stderr) = mergus(&root, &["run", "--json"]);
    assert_ne!(code, Some(0), "{events:#?} {stderr}");
    assert!(started(&events).contains(&"a"), "{events:#?}");
    assert_eq!(results(&events), [], "no test ran");
    write(&model(&root, "stop.sql"), "SELECT id FROM a");
    // One that no run computed, whichever of the two readers of `a` went first.
    write(&model(&root, "reader.sql"), "SELECT id + 0 AS id FROM a");
    root
}

/// Leaves `root` without a gold, so that no stage 6 runs.
#[cfg(test)]
fn without_gold(root: &Path) {
    let toml = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    write(&toml, &text[..text.find("[gold]").unwrap()]);
}

/// The status of the one test of `a` in `events`.
#[cfg(test)]
fn tested(events: &[Value], status: &str) {
    assert_eq!(results(events), [("a".to_owned(), status.to_owned())]);
}

#[test]
fn mg_req_0803_3_a_result_no_test_proved_is_not_read_by_a_run_that_leaves_it_out() {
    if !can_publish() {
        return;
    }
    let root = failed_before_the_tests("unproved-left-out", "SELECT NULL::INT AS id");
    let warned = passes(&root, &["plan", "--json", "reader"]);
    assert_eq!(diagnosed(&warned, "warning")[0].0, "MG-0720", "{warned:#?}");
    let (events, code, _) = mergus(&root, &["run", "--json", "reader"]);
    assert_eq!(code, Some(1), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0720");
    assert_eq!(started(&events), Vec::<&str>::new());
}

#[test]
fn mg_req_0803_3_a_run_without_a_gold_tests_a_result_no_test_proved() {
    if !can_publish() {
        return;
    }
    let root = failed_before_the_tests("unproved-plain", "SELECT NULL::INT AS id");
    without_gold(&root);
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(2), "{events:#?}");
    tested(&events, "failed");
}

/// The run that tests the result takes it, and once it passed every other one does.
#[test]
fn mg_req_0803_3_a_proved_result_is_never_computed_again() {
    if !can_publish() {
        return;
    }
    for plain in [false, true] {
        let root = failed_before_the_tests("unproved-then-proved", "SELECT 1 AS id");
        if plain {
            without_gold(&root);
        }
        // `mergus plan` says what that run does.
        let planned = actions(&passes(&root, &["plan", "--json"]));
        let events = passes(&root, &["run", "--json"]);
        assert_eq!(actions(&events), planned);
        tested(&events, "passed");
        assert_eq!(started(&events).contains(&"a"), plain, "{events:#?}");
        write(&model(&root, "reader.sql"), "SELECT id + 1 AS id FROM a");
        let events = passes(&root, &["run", "--json", "reader"]);
        assert_eq!(started(&events), ["reader"]);
        assert_eq!(results(&events), []);
    }
}

/// A run that reuses the table of `prod` proves nothing of the result in work.
#[test]
fn mg_req_0803_3_a_reused_table_does_not_prove_the_result_in_work() {
    if !can_publish() {
        return;
    }
    let files = [
        ("gold/sales/a.sql", "SELECT 1 AS id"),
        ("gold/sales/mergus.toml", CHECKS),
        ("reader.sql", "SELECT id FROM a"),
    ];
    let root = gold_project("unproved-reused", &files);
    let toml = root.join("project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str(
        "\n[environments.dev-ana]\ngold = { profile = \"local\", location = \"gold\" }\n",
    );
    write(&toml, &text);
    passes(&root, &["run", "--json"]);
    // `prod` has the table, and its result is computed again by a run that fails before stage 6.
    let work = root.join(".mergus").join("work").join("candidates");
    RealFileSystem.remove_dir_all(&work).unwrap();
    write(
        &model(&root, "reader.sql"),
        "SELECT CAST('x' AS INT) AS id FROM a",
    );
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_ne!(code, Some(0), "{events:#?}");
    assert!(started(&events).contains(&"a"), "{events:#?}");
    write(&model(&root, "reader.sql"), "SELECT id + 0 AS id FROM a");
    let events = passes(&root, &["run", "--json", "a", "--env", "dev-ana"]);
    assert_eq!(started(&events), Vec::<&str>::new());
    let (events, code, _) = mergus(&root, &["run", "--json", "reader"]);
    assert_eq!(code, Some(1), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0720");
}
