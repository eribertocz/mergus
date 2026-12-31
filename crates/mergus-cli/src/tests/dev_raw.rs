//! MG-REQ-0526: a plan reads the store its intermediates are in.

use mergus_sim::SimRandom;

use super::{OPS_DATABASE, ROOT, Setup, project};

/// MG-REQ-0526.3: a plan reads the store its intermediates are in, so it fails as a run
/// does when that store cannot be opened (MG-REQ-0704).
#[test]
fn mg_req_0526_3_a_plan_reads_the_stored_intermediates() {
    let files = project(&[
        ("code/project.toml", super::PROJECT),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/orders.sql", "SELECT 1 AS id"),
        // A store that was written, and is not one.
        ("warehouse/catalog.sqlite", ""),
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
    assert!(plan.stderr.contains("MG-0506"), "{plan:?}");
}
