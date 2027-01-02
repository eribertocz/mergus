//! MG-REQ-1541, MG-REQ-0734: runs that start together in a new project never take what another
//! one is writing for state of an older version.

use std::thread;

use mergus_sim::WrittenModel;

use super::{ID, gold_project, passes};
use crate::new_rows_run::can_publish;
use crate::support::mergus;

/// The code of a run that finds another one under way.
const UNDER_WAY: &str = "MG-0713";

#[test]
fn mg_req_1541_first_runs_started_together_end_well_or_find_another_one() {
    if !can_publish() {
        return;
    }
    let root = {
        let a = WrittenModel::sql("gold.sales.a", &[], &ID, "SELECT 1 AS id");
        gold_project("first-runs", &[a])
    };
    let ended: Vec<_> = thread::scope(|scope| {
        let runs: Vec<_> = (0..20)
            .map(|_| scope.spawn(|| mergus(&root, &["run", "--json"])))
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let mut passed = 0;
    for (events, code, stderr) in ended {
        if code == Some(0) {
            passed += 1;
            continue;
        }
        let errors: Vec<_> = events
            .iter()
            .filter(|it| it["type"] == "diagnostic" && it["severity"] == "error")
            .collect();
        let refused = !errors.is_empty() && errors.iter().all(|it| it["code"] == UNDER_WAY);
        assert!(refused, "{code:?} {events:#?}\n{stderr}");
    }
    assert!(passed > 0);
    passes(&root, &["run", "--json"]);
}
