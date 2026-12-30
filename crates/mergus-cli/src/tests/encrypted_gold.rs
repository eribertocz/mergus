//! MG-REQ-0543: `[warehouse] encrypted = true` makes the store encrypted, each table of a manifest
//! says so, and a store that exists and is not encrypted is refused.

use std::path::Path;

use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, DatabaseLocation, Environment, Extension, FileSystem, PortError};
use mergus_sim::SimFileSystem;

use super::ROOT;
use super::publish::{lake, published, publishing, run_on};

/// Sets `encrypted = true` under `[warehouse]` in the project of `files`, publishing to `gold`.
fn encrypt(files: &SimFileSystem, gold: &Path) {
    let toml = format!(
        "name = \"sales\"\n[warehouse]\nlocation = \"{}\"\nencrypted = true\n",
        gold.display().to_string().replace('\\', "/")
    );
    files
        .write(&Path::new(ROOT).join("code/project.toml"), toml.as_bytes())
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
fn mg_req_0543_an_encrypted_store_is_published() {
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
    let manifest = published(&files).expect("a manifest is published");
    assert!(!manifest.tables.is_empty());
    assert!(manifest.tables.iter().all(|table| table.encrypted));

    // A store written unencrypted is refused once `encrypted = true`, and nothing more is
    // published (MG-REQ-0543.3).
    let Some((plain, database)) = lake("unencrypted") else {
        return;
    };
    let files = publishing(&plain);
    let outcome = run_on(&files, &database, 7, &["run", "--json"]);
    assert_eq!(outcome.exit, 0, "{outcome:?}");
    let first = published(&files).unwrap();
    assert!(first.tables.iter().all(|table| !table.encrypted));
    encrypt(&files, &plain);
    let outcome = run_on(&files, &database, 8, &["run", "--json"]);
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    assert_eq!(diagnostics[0]["code"], "MG-0512", "{outcome:?}");
    assert_eq!(published(&files).unwrap().manifest_id, first.manifest_id);
}
