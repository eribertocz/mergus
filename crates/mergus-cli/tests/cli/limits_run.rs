//! MG-REQ-0718: `mergus run --max-bytes-scanned`, the real binary on a real DuckLake raw,
//! stops before the first segment once the files the plan reads cross the limit. The test
//! skips when the DuckDB extensions the run loads are not cached and cannot be downloaded
//! and `CI` is unset; in CI it fails instead.

use std::fmt::Write as _;

use crate::support;
use mergus_sim::WrittenModel;

use support::{declare, has_extensions, new_project, run, write};

/// Codes enough that DuckLake writes a Parquet file rather than inlining them.
const MANY: i64 = 50_000;

#[test]
fn mg_req_0718_cli_run_stops_at_bytes_scanned() {
    if !has_extensions() {
        return;
    }
    let root = new_project("bytes-scanned");
    let mut codes = String::from("id\n");
    for id in 0..MANY {
        writeln!(codes, "{id}").unwrap();
    }
    write(&root.join("code/seeds").join("codes.csv"), &codes);
    let (seed, id) = ("raw.seed__codes", ["id: int64"]);
    let codes = "SELECT id FROM seed__codes";
    let codes = WrittenModel::sql("intermediate.codes", &[seed], &id, codes);
    declare(&root, &[WrittenModel::external(seed, &id), codes]);

    let (events, code, stderr) = run(&root, &["--max-bytes-scanned", "1"]);
    assert_eq!(code, Some(1), "{events:?}\n{stderr}");
    let of = |kind: &str| -> Vec<_> {
        events
            .iter()
            .filter(|event| event["type"] == kind)
            .collect()
    };
    let diagnostics = of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{events:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0705", "{events:?}");
    let message = diagnostics[0]["message"].as_str().unwrap();
    assert!(message.contains("bytes_scanned"), "{message}");
    // The stop came before the first segment, and nothing was published.
    assert!(of("step_started").is_empty(), "{events:?}");
    assert!(of("published").is_empty(), "{events:?}");

    // The same project under a limit it does not reach runs and publishes.
    let (events, code, stderr) = run(&root, &["--max-bytes-scanned", "1000000000"]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
}
