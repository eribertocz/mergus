//! MG-REQ-1316.5: the `report` of `mergus_run_status` is typed by `$defs/run_report`, a copy of
//! the root of `mergus_run_report` without `$schema`, `$id` and `$defs`, whose own `$defs` are
//! merged into the root's.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

#[cfg(test)]
/// The schema of `contract` version 1.
fn schema(contract: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas")
        .join(contract)
        .join("v1/schema.json");
    serde_json::from_slice(&RealFileSystem.read(&path).unwrap()).unwrap()
}

#[test]
fn mg_req_1316_run_status_report_is_a_copy_of_the_run_report() {
    let status = schema("mergus_run_status");
    let mut report = schema("mergus_run_report");
    let defs = report.as_object_mut().unwrap().remove("$defs").unwrap();
    let root = report.as_object_mut().unwrap();
    root.remove("$schema");
    root.remove("$id");
    assert_eq!(status["$defs"]["run_report"], report);
    for (name, definition) in defs.as_object().unwrap() {
        assert_eq!(&status["$defs"][name], definition, "{name}");
    }
}
