//! MG-REQ-0680: `mergus preview` on simulated files and a DuckDB in memory.

use std::path::Path;

use mergus_ports::FileSystem;
use serde_json::Value;

use super::run::run_on_duckdb;
use super::{Outcome, PROJECT, ROOT, project};

/// The text of the first value of the result of `outcome`.
fn first(outcome: &Outcome) -> Value {
    let preview = &outcome.of("run_finished")[0]["result"]["preview"];
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    preview["untrusted_rows"][0][0]["text"].clone()
}

#[test]
fn mg_req_0680_3_a_changed_macro_is_a_change_of_every_step() {
    let files = project(&[
        ("project.toml", PROJECT),
        ("macros/grown.sql", "CREATE MACRO grown(a) AS a + 1;"),
        ("models/one.sql", "SELECT 1 AS id"),
    ]);
    // The fingerprint of the result kept for the step.
    let kept = || {
        assert_eq!(
            first(&run_on_duckdb(&files, &["preview", "one", "--json"])),
            "1"
        );
        let path = Path::new(ROOT).join(".mergus/work/previews/one.json");
        files.read(&path).unwrap()
    };
    let before = kept();
    assert_eq!(kept(), before);
    let path = Path::new(ROOT).join("macros/grown.sql");
    let changed = b"CREATE MACRO grown(a) AS a + 10;";
    files.write(&path, changed).unwrap();
    let after = kept();
    assert_ne!(after, before);
    files.remove_file(&path).unwrap();
    assert_ne!(kept(), after);
}

#[test]
fn mg_req_0680_1_the_result_of_the_model_has_the_types_of_a_run() {
    let list = "WITH ids AS (SELECT [1, 2] AS found) SELECT found FROM ids";
    let files = project(&[("project.toml", PROJECT), ("models/one.sql", list)]);
    let step = run_on_duckdb(&files, &["preview", "one", "--step", "ids", "--json"]);
    assert_eq!(first(&step), "[1, 2]");
    // A run refuses a list as a column of a model, and so does the preview of the last step.
    for args in [["run", "--json"].as_slice(), &["preview", "one", "--json"]] {
        let outcome = run_on_duckdb(&files, args);
        assert_eq!(outcome.exit, 1, "{outcome:?}");
        let found = outcome.of("diagnostic");
        assert_eq!(found[0]["code"], "MG-0101", "{outcome:?}");
    }
}
