//! MG-REQ-1053.1: `[gold] encrypted = true` attaches the gold catalog encrypted, each manifest
//! table entry says so, and an existing unencrypted gold catalog is refused as raw is.

use std::path::Path;

use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, Environment, Extension, FileSystem, PortError};
use mergus_sim::SimFileSystem;

use super::ROOT;
use super::publish::{lake, published, publishing, run_on};

/// Sets `encrypted = true` under `[gold]` in the project of `files`, publishing to `gold`.
fn encrypt(files: &SimFileSystem, gold: &Path) {
    let toml = format!(
        "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"{}\"\nencrypted = true\n",
        gold.display().to_string().replace('\\', "/")
    );
    files
        .write(&Path::new(ROOT).join("project.toml"), toml.as_bytes())
        .unwrap();
}

/// Whether `database` can load `httpfs`, which an encrypted catalog needs; outside CI a
/// missing extension skips the test.
fn has_httpfs(database: &RealDatabase) -> bool {
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    match connection.load_extension(Extension::Httpfs) {
        Ok(()) => true,
        Err(error @ PortError::ExtensionUnavailable { .. }) => {
            let in_ci = mergus_ports::real::RealEnvironment.var("CI").is_some();
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            false
        }
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn mg_req_1053_gold_encrypted() {
    let Some((gold, database)) = lake("encrypted") else {
        return;
    };
    if !has_httpfs(&database) {
        return;
    }
    let files = publishing(&gold);
    encrypt(&files, &gold);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let manifest = published(&files, &gold).expect("a manifest is published");
    assert!(!manifest.tables.is_empty());
    assert!(manifest.tables.iter().all(|table| table.encrypted));

    // A gold catalog written unencrypted is refused once `encrypted = true`, with the code
    // of an unencrypted raw, and nothing more is published.
    let Some((plain, database)) = lake("unencrypted") else {
        return;
    };
    let files = publishing(&plain);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let first = published(&files, &plain).unwrap();
    assert!(first.tables.iter().all(|table| !table.encrypted));
    encrypt(&files, &plain);
    let outcome = run_on(&files, &database, 8, &["run", "--json"]);
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0503", "{outcome:?}");
    assert_eq!(
        published(&files, &plain).unwrap().manifest_id,
        first.manifest_id
    );
}
