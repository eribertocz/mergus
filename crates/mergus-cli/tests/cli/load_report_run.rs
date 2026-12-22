//! MG-REQ-0452: `mergus run`, the real binary on real files, loads the file sources of the
//! project into raw before its models read them, and reports the lines of their loads. A
//! DuckDB source cannot hold two columns equal but for letter case, so MG-REQ-0408 is tested
//! on the inputs of a run, in `mergus-runtime`, from a simulated source. The test skips when
//! the DuckDB extensions the run loads are not cached and cannot be downloaded and `CI` is
//! unset; in CI it fails instead.

use std::path::PathBuf;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use crate::state::mergus;
use crate::support;

use support::{has_extensions, new_project, run, write};

/// The rows the step of `model` wrote, from its `step_finished` event.
#[cfg(test)]
fn rows(events: &[Value], model: &str) -> Value {
    let finished = events
        .iter()
        .find(|event| event["type"] == "step_finished" && event["model"] == model)
        .unwrap_or_else(|| panic!("no step of `{model}`: {events:?}"));
    assert_eq!(finished["status"], "succeeded", "{finished}");
    finished["rows"].clone()
}

#[test]
fn mg_req_0452_run_loads_file_sources() {
    if !has_extensions() {
        return;
    }
    let (events, code, stderr) = run(&file_source("file-source-run"), &[]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(rows(&events, "orders"), 3);
    // The renamed column is told to a person, not with `--json` (MG-REQ-1128.4).
    let told = "orders/b.csv: Amount is stored as Amount_1, because amount exists";
    assert!(!stderr.contains(told), "{stderr}");
    let ran = mergus(&file_source("file-source-told"), &["run"]);
    assert_eq!(ran.code, Some(0), "{}", ran.stderr);
    assert!(
        format!("{}{}", ran.stdout, ran.stderr).contains(told),
        "{}{}",
        ran.stdout,
        ran.stderr
    );
}

/// A new project for the test `name` whose model reads a source of two CSV files, one with a
/// column that differs from another only in case.
#[cfg(test)]
fn file_source(name: &str) -> PathBuf {
    let root = new_project(name);
    let source = "kind = \"files\"\nlocation = \"data/exports\"\n\
                  \n[tables.orders]\npath = \"orders/*.csv\"\nformat = \"csv\"\nkey = \"order_id\"\n";
    write(&root.join("sources").join("exports.toml"), source);
    let orders = root.join("data").join("exports").join("orders");
    RealFileSystem.create_dir_all(&orders).unwrap();
    write(&orders.join("a.csv"), "order_id,amount\n1,10\n2,20\n");
    write(&orders.join("b.csv"), "order_id,Amount,amount\n3,30,31\n");
    write(
        &root.join("models").join("orders.sql"),
        "SELECT order_id, amount, \"Amount_1\", _source_file FROM raw.exports__orders",
    );
    root
}
