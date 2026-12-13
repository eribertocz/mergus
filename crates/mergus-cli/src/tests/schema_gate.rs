//! MG-REQ-0720.2 and MG-REQ-0232: `mergus run` checks the schema gate in stage 6, step 1, on
//! the `catalog_schema` the candidates would produce, before anything is committed.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use mergus_sim::SimFileSystem;

use super::publish::{lake, published, publishing, run_on};
use super::{Outcome, ROOT};

/// Sets the Ossie model of the project in `files` to `name`.
pub(super) fn ossie(files: &SimFileSystem, name: &str) {
    let root = Path::new(ROOT);
    files
        .write(&root.join("ossie/latest"), format!("{name}\n").as_bytes())
        .unwrap();
    files
        .write(&root.join("ossie").join(name), b"model: sales\n")
        .unwrap();
}

/// The `code` and the message of each diagnostic of `outcome`.
pub(super) fn diagnostics(outcome: &Outcome) -> Vec<(String, String)> {
    outcome
        .of("diagnostic")
        .iter()
        .map(|d| {
            let text = |key: &str| d[key].as_str().unwrap_or_default().to_owned();
            (text("code"), text("message"))
        })
        .collect()
}

/// MG-REQ-0720.2: the schema gate runs in stage 6 on the `catalog_schema` the candidates would
/// produce; when it blocks, the run commits nothing and exits 5 with `MG-0209`.
#[test]
fn mg_req_0720_2_blocked_schema_gate_commits_nothing() {
    let Some((gold, database)) = lake("schema-gate") else {
        return;
    };
    let files = publishing(&gold);
    ossie(&files, "breaks.yaml");
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 5, "{outcome:?}");
    let found = diagnostics(&outcome);
    assert!(!found.is_empty(), "{outcome:?}");
    assert!(found.iter().all(|(code, _)| code == "MG-0209"), "{found:?}");
    assert!(published(&files, &gold).is_none());
    // Nothing was committed to gold: it holds no data file.
    assert_eq!(data_files(&gold), 0, "{outcome:?}");
}

/// The number of Parquet files under `dir` of the real file system.
fn data_files(dir: &Path) -> usize {
    RealFileSystem.list_dir(dir).map_or(0, |entries| {
        entries
            .iter()
            .map(|entry| {
                let path = if entry.is_absolute() {
                    entry.clone()
                } else {
                    dir.join(entry)
                };
                usize::from(path.extension().is_some_and(|ext| ext == "parquet"))
                    + data_files(&path)
            })
            .sum()
    })
}

/// MG-REQ-0232 through `mergus run`: with nothing published every `W0*` warning is new and
/// blocks (.2); once published, a warning of the published schema does not block, while an
/// error and a new warning each block with one `MG-0209` diagnostic naming Menura's code and
/// location (.1).
#[test]
fn mg_req_0232_schema_gate_blocks_new_errors_and_warnings() {
    let Some((gold, database)) = lake("schema-warnings") else {
        return;
    };
    let files = publishing(&gold);
    ossie(&files, "warns.yaml");
    let first = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(first.exit, 5, "{first:?}");
    let found = diagnostics(&first);
    assert_eq!(found.len(), 1, "{first:?}");
    assert_eq!(found[0].0, "MG-0209");
    assert!(found[0].1.contains("`W0A-01`"), "{found:?}");
    assert!(published(&files, &gold).is_none());

    ossie(&files, "sales.yaml");
    let clean = run_on(&files, &database, 8, &["run", "--json"]);
    assert_eq!(clean.exit, 0, "{clean:?}");
    let manifest = published(&files, &gold).unwrap();

    // The schema changes: `orders` gains a column.
    let orders = Path::new(ROOT).join("models/gold/sales/orders.sql");
    files
        .write(&orders, b"SELECT id, id * 2 AS twice FROM stg_orders")
        .unwrap();
    ossie(&files, "breaks.yaml");
    let blocked = run_on(&files, &database, 9, &["run", "--json"]);
    assert_only_error_and_new_warning(&blocked);
    let still = published(&files, &gold).unwrap();
    assert_eq!(still.manifest_id, manifest.manifest_id);

    // The same warning on the published schema is not new: the run publishes.
    ossie(&files, "warns.yaml");
    let warned = run_on(&files, &database, 10, &["run", "--json"]);
    assert_eq!(warned.exit, 0, "{warned:?}");
    assert_ne!(
        published(&files, &gold).unwrap().manifest_id,
        manifest.manifest_id
    );
}

/// `outcome` exits 5 with one `MG-0209` diagnostic for the error `E0B-01` and one for the new
/// warning `W0A-02`, and none for `W0A-01`, which the published schema has too.
fn assert_only_error_and_new_warning(outcome: &Outcome) {
    assert_eq!(outcome.exit, 5, "{outcome:?}");
    let found = diagnostics(outcome);
    let codes: Vec<&str> = found.iter().map(|(code, _)| code.as_str()).collect();
    assert_eq!(codes, ["MG-0209", "MG-0209"], "{outcome:?}");
    let error = "`E0B-01` at `catalog_schema/relations/1`";
    assert!(found[0].1.contains(error), "{found:?}");
    assert!(found[1].1.contains("`W0A-02`"), "{found:?}");
    assert!(
        found.iter().all(|(_, m)| !m.contains("W0A-01")),
        "{found:?}"
    );
}
