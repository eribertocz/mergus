//! Two models with the same SQL have one result in work: it is computed for both at once, and a
//! run never deletes it while it is the last one of either (MG-REQ-0705.1, MG-REQ-0707.2).

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{model, passes};
use crate::new_rows_run::actions;
use crate::support::{has_extensions, mergus, new_project, write};

const SAME: &str = "SELECT 1 AS id";

/// The options of both models: each has its own test.
const CHECKS: &str =
    "[a]\nchecks = { not_null = [\"id\"] }\n\n[b]\nchecks = { not_null = [\"id\"] }\n";

#[test]
fn mg_req_0707_two_models_with_the_same_sql_keep_their_result() {
    if !has_extensions() {
        return;
    }
    let root = new_project("same-sql");
    let (a, b) = (model(&root, "a.sql"), model(&root, "b.sql"));
    write(&a, SAME);
    write(&b, SAME);
    write(&model(&root, "mergus.toml"), CHECKS);
    let events = passes(&root, &["run", "--json"]);
    let mut tested: Vec<&str> = events
        .iter()
        .filter(|it| it["type"] == "quality_result" && it["status"] == "passed")
        .map(|it| it["model"].as_str().unwrap())
        .collect();
    tested.sort_unstable();
    assert_eq!(tested, ["a", "b"]);

    let action = |name: &str| {
        let found = actions(&passes(&root, &["run", "--json", name]));
        let step = found.into_iter().find(|(model, _)| model == name);
        step.unwrap().1
    };
    // Each model changes in turn, and goes back: the other one keeps its result.
    for (changed, other, name, kept) in [(&a, &b, "a", "b"), (&b, &a, "b", "a")] {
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
    RealFileSystem.remove_file(&a).unwrap();
    write(
        &model(&root, "mergus.toml"),
        &CHECKS[CHECKS.find("[b]").unwrap()..],
    );
    write(&model(&root, "c.sql"), "SELECT 4 AS id");
    assert_eq!(action("c"), "compute");
    assert_eq!(action("b"), "skip");
}

/// The tests of a model are part of its result (MG-REQ-0743), so two models with the same SQL and
/// other tests never share one: the tests of each run on its own (MG-REQ-0803.3).
#[test]
fn mg_req_0803_3_models_with_other_tests_share_no_result() {
    if !has_extensions() {
        return;
    }
    let root = new_project("same-sql-other-tests");
    write(&model(&root, "a.sql"), "SELECT NULL::INT AS id");
    write(&model(&root, "b.sql"), "SELECT NULL::INT AS id");
    write(&model(&root, "c.sql"), "SELECT id FROM b");
    passes(&root, &["run", "--json", "a"]);
    write(
        &model(&root, "mergus.toml"),
        "[a]\nwarnings = { not_null = [\"id\"] }\n\n[b]\nchecks = { not_null = [\"id\"] }\n",
    );
    passes(&root, &["run", "--json", "a"]);
    let (events, code, _) = mergus(&root, &["run", "--json", "b"]);
    assert_eq!(code, Some(2), "{events:#?}");
    assert_eq!(actions(&events), [("b".to_owned(), "compute".to_owned())]);
    // A run of its reader tests it again, as no result of `b` is there.
    let (events, code, _) = mergus(&root, &["run", "--json", "c"]);
    assert_eq!(code, Some(2), "{events:#?}");
}
