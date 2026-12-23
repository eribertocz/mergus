//! MG-REQ-0526: a plan reads the raw store its intermediates are in.

use mergus_sim::SimRandom;

use super::{OPS_DATABASE, ROOT, Setup, project};

/// MG-REQ-0526.3: a plan reads the raw store its intermediates are in, so it fails as a run
/// does when that store cannot be opened (MG-REQ-0515.2).
#[test]
fn mg_req_0526_3_a_plan_reads_the_stored_intermediates() {
    let files = project(&[
        (
            "project.toml",
            "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/work/sales/raw\"\n",
        ),
        ("models/orders.sql", "SELECT 1 AS id"),
        ("models/mergus.toml", "[orders]\nmaterialize = true\n"),
    ]);
    let plan = Setup {
        files: &files,
        cwd: ROOT,
        args: &["plan"],
        vars: &[],
        random: &SimRandom::new(5),
        seed: 5,
        terminal: false,
        input: None,
    }
    .run_with_database(&*OPS_DATABASE);
    assert_eq!(plan.exit, 1, "{plan:?}");
    assert!(plan.stderr.contains("inside the project"), "{plan:?}");
}
