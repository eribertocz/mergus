//! MG-REQ-0712: gold holds the result of the plan, whichever run computed it.

use super::{ID, NEEDED, code_of, diagnosed, gold_project, manifest, passes};
use mergus_sim::WrittenModel;

use crate::new_rows_run::can_publish;
use crate::support::{declare, mergus, write};

/// The rows of the table `gold.sales.<name>` the current manifest names.
#[cfg(test)]
fn rows(root: &std::path::Path, name: &str) -> Option<i64> {
    let name = format!("gold.sales.{name}");
    let tables = manifest(root).tables;
    tables.iter().find(|it| it.name == name)?.row_count
}

const ROWS: &str = "SELECT unnest([1, 2, 3]) AS id";

/// `feed`, of one row, and the table `a`, which reads it.
#[cfg(test)]
fn feed_and_a() -> [WrittenModel; 2] {
    let feed = "intermediate.feed";
    [
        WrittenModel::sql(feed, &[], &ID, "SELECT 1 AS id"),
        WrittenModel::sql("gold.sales.a", &[feed], &ID, "SELECT id FROM feed"),
    ]
}

#[test]
fn mg_req_0712_a_result_of_a_run_that_failed_is_published_by_the_next() {
    if !can_publish() {
        return;
    }
    let root = gold_project("failed-then-good", &feed_and_a());
    let b = WrittenModel::sql("gold.sales.b", &[], &NEEDED, "SELECT 1 AS id");
    declare(&root, &[b]);
    passes(&root, &["run", "--json"]);
    // The definition of `a` stays: only its result changes.
    write(&code_of(&root, "feed"), ROWS);
    write(&code_of(&root, "b"), "SELECT NULL::INT AS id");
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(2), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0660");
    assert_eq!(rows(&root, "a"), Some(1));
    write(&code_of(&root, "b"), "SELECT 2 AS id");
    passes(&root, &["run", "--json"]);
    assert_eq!(rows(&root, "a"), Some(3));
}

#[test]
fn mg_req_0712_a_run_after_a_rollback_publishes_the_result_of_its_plan() {
    if !can_publish() {
        return;
    }
    let root = gold_project("rolled-back", &feed_and_a());
    passes(&root, &["run", "--json"]);
    write(&code_of(&root, "feed"), ROWS);
    passes(&root, &["run", "--json"]);
    assert_eq!(rows(&root, "a"), Some(3));
    passes(&root, &["rollback", "prod", "--yes", "--json"]);
    assert_eq!(rows(&root, "a"), Some(1));
    passes(&root, &["run", "--json"]);
    assert_eq!(rows(&root, "a"), Some(3));
    // Nothing changed: the table is not written again.
    let before = manifest(&root);
    passes(&root, &["run", "--json"]);
    assert_eq!(manifest(&root).tables, before.tables);
}
