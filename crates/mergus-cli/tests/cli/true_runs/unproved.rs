//! MG-REQ-0803.3: a result whose blocking tests did not run yet, since its run failed before
//! them, is no result of a run that does not test it.

use std::path::PathBuf;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::WrittenModel;
use serde_json::Value;

use super::tested::{results, started};
use super::{ID, NEEDED, code_of, diagnosed, gold_project, passes};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{mergus, work_of, write};

/// The gold model `a` as `sql`, whose `id` is never empty.
#[cfg(test)]
fn a(sql: &str) -> WrittenModel {
    WrittenModel::sql("gold.sales.a", &[], &NEEDED, sql)
}

/// The model `name`, which reads `a`, as `sql`.
#[cfg(test)]
fn reads_a(name: &str, sql: &str) -> WrittenModel {
    WrittenModel::sql(name, &["gold.sales.a"], &ID, sql)
}

/// The project `name` whose run computed the gold model `a`, with the rows of `sql`, then failed
/// before stage 6 tested them.
#[cfg(test)]
fn failed_before_the_tests(name: &str, sql: &str) -> PathBuf {
    let models = [
        a(sql),
        reads_a("intermediate.reader", "SELECT id FROM a"),
        reads_a("intermediate.stop", "SELECT CAST('x' AS INT) AS id FROM a"),
    ];
    let root = gold_project(name, &models);
    let (events, code, stderr) = mergus(&root, &["run", "--json"]);
    assert_ne!(code, Some(0), "{events:#?} {stderr}");
    assert!(started(&events).contains(&"gold.sales.a"), "{events:#?}");
    assert_eq!(results(&events), [], "no test ran");
    write(&code_of(&root, "stop"), "SELECT id FROM a");
    // One that no run computed, whichever of the two readers of `a` went first.
    write(&code_of(&root, "reader"), "SELECT id + 0 AS id FROM a");
    root
}

/// The status of the one test of `a` in `events`.
#[cfg(test)]
fn tested(events: &[Value], status: &str) {
    assert_eq!(
        results(events),
        [("gold.sales.a".to_owned(), status.to_owned())]
    );
}

#[test]
fn mg_req_0803_3_a_result_no_test_proved_is_not_read_by_a_run_that_leaves_it_out() {
    if !can_publish() {
        return;
    }
    let root = failed_before_the_tests("unproved-left-out", "SELECT NULL::INT AS id");
    let warned = passes(&root, &["plan", "--json", "intermediate.reader"]);
    assert_eq!(diagnosed(&warned, "warning")[0].0, "MG-0720", "{warned:#?}");
    let (events, code, _) = mergus(&root, &["run", "--json", "intermediate.reader"]);
    assert_eq!(code, Some(1), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0720");
    assert_eq!(started(&events), Vec::<&str>::new());
}

/// The run that tests the result takes it, and once it passed every other one does.
#[test]
fn mg_req_0803_3_a_proved_result_is_never_computed_again() {
    if !can_publish() {
        return;
    }
    let root = failed_before_the_tests("unproved-then-proved", "SELECT 1 AS id");
    // `mergus plan` says what that run does.
    let planned = actions(&passes(&root, &["plan", "--json"]));
    let events = passes(&root, &["run", "--json"]);
    assert_eq!(actions(&events), planned);
    tested(&events, "passed");
    assert!(!started(&events).contains(&"gold.sales.a"), "{events:#?}");
    write(&code_of(&root, "reader"), "SELECT id + 1 AS id FROM a");
    let events = passes(&root, &["run", "--json", "intermediate.reader"]);
    assert_eq!(started(&events), ["intermediate.reader"]);
    assert_eq!(results(&events), []);
}

/// A run that reuses the table of `prod` proves nothing of the result in work.
#[test]
fn mg_req_0803_3_a_reused_table_does_not_prove_the_result_in_work() {
    if !can_publish() {
        return;
    }
    let reader = reads_a("intermediate.reader", "SELECT id FROM a");
    let root = gold_project("unproved-reused", &[a("SELECT 1 AS id"), reader]);
    let toml = root.join("code/project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[environments.dev-ana]\n");
    write(&toml, &text);
    passes(&root, &["run", "--json"]);
    // `prod` has the table, and its result is computed again by a run that fails before stage 6.
    let work = work_of(&root).join("candidates");
    RealFileSystem.remove_dir_all(&work).unwrap();
    write(
        &code_of(&root, "reader"),
        "SELECT CAST('x' AS INT) AS id FROM a",
    );
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_ne!(code, Some(0), "{events:#?}");
    assert!(started(&events).contains(&"gold.sales.a"), "{events:#?}");
    write(&code_of(&root, "reader"), "SELECT id + 0 AS id FROM a");
    let events = passes(
        &root,
        &["run", "--json", "gold.sales.a", "--env", "dev-ana"],
    );
    assert_eq!(started(&events), Vec::<&str>::new());
    let (events, code, _) = mergus(&root, &["run", "--json", "intermediate.reader"]);
    assert_eq!(code, Some(1), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0720");
}
