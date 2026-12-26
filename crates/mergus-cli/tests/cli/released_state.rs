//! MG-REQ-1548, MG-REQ-1552.3: the state each released version wrote, kept as a fixture, is
//! read by the current binary after `mergus migrate`, which run twice leaves the same state,
//! and is run to a publication.
//!
//! A fixture is `tests/fixtures/state/<version>.tar.gz`: the project `demo/` of
//! `mergus init --demo`, run by that version once to a publication, then once more and killed
//! during its publication, so that it holds manifests, a pending record, `.mergus/` files and
//! an ops database, with the two DuckLake catalogs. From 0.9 on, the folders `demo-raw/` and
//! `demo-ops/` lie beside the project, and one row is added to `data/shop.duckdb` before the
//! second run, which would publish no table without it. DuckLake keeps the absolute data path
//! of the gold that created it, so the run to a publication happens only in the folder that
//! wrote the fixture, `/tmp/mergus-state-fixtures/<version>/`, on Linux;
//! everywhere else the fixture is read after its migration.

#![cfg(test)]

use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;
use serde_json::Value;

use crate::state::{at, mergus, migrate, scratch, snapshot};

/// The released versions whose state the repository keeps, oldest first (MG-REQ-1552.3).
const FIXTURES: [&str; 2] = ["0.8.0", "0.9.1"];

/// The state version each fixture was written with, by version: 0.8 wrote none (MG-REQ-1552.1).
fn state_version(version: &str) -> u64 {
    match version {
        "0.8.0" => 0,
        _ => 1,
    }
}

/// Unpacks the fixture of `version` into `into`, and returns its project folder.
pub fn unpack(version: &str, into: &Path) -> PathBuf {
    let archive = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("state")
        .join(format!("{version}.tar.gz"));
    let bytes = RealFileSystem.read(&archive).unwrap();
    tar::Archive::new(GzDecoder::new(bytes.as_slice()))
        .unpack(into)
        .unwrap();
    into.join("demo")
}

/// The pending records of production of `project`.
fn pending(project: &Path) -> Vec<PathBuf> {
    let paths = RealFileSystem
        .list_dir(&at(project, "gold/catalog/envs/prod/pending"))
        .unwrap();
    let records = paths.into_iter();
    records
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect()
}

#[test]
fn mg_req_1548_released_state_fixtures_are_read() {
    for version in FIXTURES {
        let project = unpack(version, &scratch(&format!("state-{version}")));
        let old = state_version(version) == 0;
        // State of an older state version needs `mergus migrate` first.
        let ran = mergus(&project, &["status"]);
        assert_eq!(
            ran.stderr.contains("MG-1504"),
            old,
            "{version}: {}",
            ran.stderr
        );

        let done = migrate(&project, &[]);
        assert_eq!(done["from"], state_version(version), "{version}: {done}");
        assert_eq!(done["to"], 1);
        assert_eq!(done["backup"] != Value::Null, old, "{version}: {done}");
        // The pending record is migrated when it is old, and there in any case.
        let changed = done["changed"].as_array().unwrap();
        let changed = changed.iter().filter_map(Value::as_str);
        let changed: Vec<&str> = changed.filter(|path| path.contains("pending")).collect();
        assert_eq!(changed.len(), usize::from(old), "{version}: {done}");
        let pending = pending(&project);
        assert_eq!(pending.len(), 1, "{version}: {pending:?}");
        let record = String::from_utf8(RealFileSystem.read(&pending[0]).unwrap()).unwrap();
        assert!(
            record.contains(r#""state_version":1"#),
            "{version}: {record}"
        );

        // MG-REQ-1552.3: run twice, `migrate` leaves the same state.
        let state = snapshot(&project, &[]);
        let again = migrate(&project, &[]);
        assert_eq!(again["changed"], serde_json::json!([]), "{version}");
        assert_eq!(snapshot(&project, &[]), state, "{version}");

        // The current code reads the migrated state.
        let ran = mergus(&project, &["status"]);
        assert_eq!(ran.code, Some(0), "{version}: {}{}", ran.stdout, ran.stderr);
        assert!(ran.stdout.contains("gold.sales.orders"), "{}", ran.stdout);
    }
}

/// The run to a publication, in the folder that wrote each fixture: on Linux only.
#[cfg(target_os = "linux")]
mod publication {
    use std::path::Path;

    use mergus_ports::real::{RealDatabase, RealEnvironment, RealFileSystem, RealProcess};
    use mergus_ports::{
        Database, DatabaseLocation, Environment, Extension, FileSystem, PortError, Process,
        ProcessCommand,
    };

    use super::{FIXTURES, pending, unpack};
    use crate::state::{at, mergus, migrate};

    /// The folder in which each fixture was written, as `<folder>/<version>/`.
    const WRITTEN_IN: &str = "/tmp/mergus-state-fixtures";

    #[test]
    fn mg_req_1548_released_state_runs_to_a_publication() {
        if !ready() {
            return;
        }
        for version in FIXTURES {
            let folder = Path::new(WRITTEN_IN).join(version);
            if RealFileSystem.exists(&folder).unwrap() {
                RealFileSystem.remove_dir_all(&folder).unwrap();
            }
            RealFileSystem.create_dir_all(&folder).unwrap();
            let project = unpack(version, &folder);
            let manifests = at(&project, "gold/catalog/manifests");
            let before = RealFileSystem.list_dir(&manifests).unwrap().len();
            migrate(&project, &[]);
            let ran = mergus(&project, &["run"]);
            assert_eq!(ran.code, Some(0), "{version}: {}{}", ran.stdout, ran.stderr);
            assert!(
                ran.stdout.contains("published the manifest"),
                "{}",
                ran.stdout
            );
            assert_eq!(
                RealFileSystem.list_dir(&manifests).unwrap().len(),
                before + 1
            );
            // The publication restored the pending record the killed run left.
            let pending = pending(&project);
            assert!(pending.is_empty(), "{version}: {pending:?}");
            RealFileSystem.remove_dir_all(&folder).unwrap();
        }
    }

    /// Whether the DuckDB extensions a run loads are cached or can be downloaded, and Menura is
    /// on `PATH`. `false` skips the publication, unless `CI` is set: then it fails.
    fn ready() -> bool {
        let ci = RealEnvironment.var("CI").is_some();
        let Some(cache_dir) = RealEnvironment.cache_dir() else {
            assert!(!ci, "no user cache directory in CI");
            return false;
        };
        let database = RealDatabase::new(&cache_dir);
        let mut session = database.connect(&DatabaseLocation::InMemory).unwrap();
        for extension in [Extension::DuckLake, Extension::Httpfs] {
            match session.load_extension(extension) {
                Ok(()) => {}
                Err(PortError::ExtensionUnavailable { .. }) if !ci => return false,
                Err(error) => panic!("the DuckDB extension `{}`: {error}", extension.name()),
            }
        }
        let menura = ProcessCommand {
            program: "menura".to_owned(),
            args: Vec::new(),
            current_dir: None,
            env: Vec::new(),
            clear_env: false,
        };
        let found = !matches!(RealProcess.run(&menura), Err(PortError::NotFound(_)));
        assert!(found || !ci, "Menura is not on PATH in CI");
        found
    }
}
