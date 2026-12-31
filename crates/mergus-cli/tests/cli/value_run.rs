//! MG-REQ-0134.1: `mergus run`, the real binary on real DuckDB files, ends with `MG-0708` when
//! the SQL of a model fails on a value. The test skips when the DuckDB extensions the run
//! loads are not cached and cannot be downloaded and `CI` is unset; in CI it fails instead.

use crate::support;
use mergus_sim::WrittenModel;

use support::{declare, has_extensions, new_project, run};

#[test]
fn mg_req_0134_a_value_the_sql_cannot_convert_is_mg_0708() {
    if !has_extensions() {
        return;
    }
    let root = new_project("value-run");
    let sql = "SELECT value::BIGINT AS id FROM (VALUES ('1'), ('x')) AS v (value)";
    declare(
        &root,
        &[WrittenModel::sql(
            "intermediate.amounts",
            &[],
            &["id: int64"],
            sql,
        )],
    );
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let diagnostic = events
        .iter()
        .find(|event| event["type"] == "diagnostic" && event["code"] == "MG-0708")
        .unwrap_or_else(|| panic!("no MG-0708: {events:?}\n{stderr}"));
    let message = diagnostic["message"].as_str().unwrap();
    assert!(message.contains("amounts"), "{message}");
    assert!(message.contains("Conversion Error: "), "{message}");
}
