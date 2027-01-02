//! Two models with the same SQL have one result in work: it is computed for both at once, and a
//! run never deletes it while it is the last one of either (MG-REQ-0705.1, MG-REQ-0707.2).

use mergus_sim::WrittenModel;

use super::{ID, NEEDED, code_of, delete, passes};
use crate::new_rows_run::actions;
use crate::support::{declare, has_extensions, mergus, new_project, write};

const SAME: &str = "SELECT 1 AS id";

const A: &str = "intermediate.a";
const B: &str = "intermediate.b";
const C: &str = "intermediate.c";

#[test]
fn mg_req_0707_two_models_with_the_same_sql_keep_their_result() {
    if !has_extensions() {
        return;
    }
    let root = new_project("same-sql");
    let (a, b) = (code_of(&root, "a"), code_of(&root, "b"));
    // Each has its own test.
    declare(
        &root,
        &[A, B].map(|name| WrittenModel::sql(name, &[], &NEEDED, SAME)),
    );
    let events = passes(&root, &["run", "--json"]);
    let mut tested: Vec<&str> = events
        .iter()
        .filter(|it| it["type"] == "quality_result" && it["status"] == "passed")
        .map(|it| it["model"].as_str().unwrap())
        .collect();
    tested.sort_unstable();
    assert_eq!(tested, [A, B]);

    let action = |name: &str| {
        let found = actions(&passes(&root, &["run", "--json", name]));
        let step = found.into_iter().find(|(model, _)| model == name);
        step.unwrap().1
    };
    // Each model changes in turn, and goes back: the other one keeps its result.
    for (changed, other, name, kept) in [(&a, &b, A, B), (&b, &a, B, A)] {
        write(changed, "SELECT 2 AS id");
        assert_eq!(action(name), "compute");
        assert_eq!(action(kept), "skip", "{kept} after {name} changed");
        write(changed, SAME);
        assert_eq!(action(name), "skip", "{name} is what it was");
        write(other, "SELECT 3 AS id");
        assert_eq!(action(kept), "compute");
        assert_eq!(action(name), "skip", "{name} after {kept} changed");
        write(other, SAME);
        assert_eq!(action(kept), "skip", "{kept} is what it was");
    }
    // `a` is deleted, and a run is of another model only.
    delete(&root, "a");
    declare(&root, &[WrittenModel::sql(C, &[], &ID, "SELECT 4 AS id")]);
    assert_eq!(action(C), "compute");
    assert_eq!(action(B), "skip");
}

/// The tests of a model are part of its result (MG-REQ-0743), so two models with the same SQL and
/// other tests never share one: the tests of each run on its own (MG-REQ-0803.3).
#[test]
fn mg_req_0803_3_models_with_other_tests_share_no_result() {
    if !has_extensions() {
        return;
    }
    let root = new_project("same-sql-other-tests");
    let empty = "SELECT NULL::INT AS id";
    declare(
        &root,
        &[
            WrittenModel::sql(A, &[], &ID, empty),
            WrittenModel::sql(B, &[], &NEEDED, empty),
            WrittenModel::sql(C, &[B], &ID, "SELECT id FROM b"),
        ],
    );
    passes(&root, &["run", "--json", A]);
    let (events, code, _) = mergus(&root, &["run", "--json", B]);
    assert_eq!(code, Some(2), "{events:#?}");
    assert_eq!(actions(&events), [(B.to_owned(), "compute".to_owned())]);
    // A run of its reader tests it again, as no result of `b` is there.
    let (events, code, _) = mergus(&root, &["run", "--json", C]);
    assert_eq!(code, Some(2), "{events:#?}");
}
