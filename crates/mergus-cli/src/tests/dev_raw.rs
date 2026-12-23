//! MG-REQ-1205.1: the directory of raw and the registry of loads of a `dev-*` environment.

use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;
use mergus_ports::FileSystem;
use mergus_project::{PROD, read_configuration};
use mergus_runtime::{ReadPorts, read_project};
use mergus_sim::SimFileSystem;

use super::ops::freshness::in_environment;
use super::{CACHE_DIR, ROOT, project};
use crate::environment::{prepare_own_raw, seen};
use crate::publication::pii_key;

/// A project with the environments `dev-ana` and `staging`.
fn environments() -> SimFileSystem {
    project(&[(
        "project.toml",
        "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/srv/raw\"\n\
         [environments.dev-ana]\n[environments.staging]\n",
    )])
}

/// The directory of `dev-ana` for the project at [`ROOT`].
fn own() -> PathBuf {
    let hash = sha256_hex(ROOT.as_bytes());
    let dev = Path::new(CACHE_DIR).join("mergus").join("dev");
    dev.join(&hash[..16]).join("dev-ana")
}

/// Makes the directory of `env` ready for a run on `files`.
fn prepare(files: &SimFileSystem, env: &str) {
    in_environment(files, None, env, |ports| {
        prepare_own_raw(ports, Path::new(ROOT)).unwrap();
    });
}

#[test]
fn mg_req_1205_1_the_raw_of_dev_is_in_the_user_cache() {
    let files = environments();
    let raw = |env: &str| {
        in_environment(&files, None, env, |ports| {
            let every = read_configuration(ports.files, Path::new(ROOT)).unwrap();
            let seen = seen(ports, Path::new(ROOT), &every).unwrap();
            seen.project.value["raw"]["location"]
                .as_str()
                .map(PathBuf::from)
        })
    };
    assert_eq!(raw("dev-ana"), Some(own().join("raw")));
    for env in ["staging", PROD] {
        assert_eq!(raw(env), Some(PathBuf::from("/srv/raw")), "{env}");
        prepare(&files, env);
        assert!(!files.exists(Path::new(CACHE_DIR)).unwrap(), "{env}");
    }
}

/// Raw and the registry of loads live and go together: without one of the two catalogs, a run
/// starts from none.
#[test]
fn mg_req_1205_1_raw_and_its_registry_go_together() {
    let files = environments();
    prepare(&files, "dev-ana");
    let zones = ["raw", "ops"].map(|zone| own().join(zone));
    let catalogs = zones.clone().map(|zone| zone.join("catalog.ducklake"));
    let kept = zones.clone().map(|zone| zone.join("data"));
    let held = |paths: &[PathBuf]| {
        let there = paths.iter().filter(|path| files.exists(path).unwrap());
        there.count()
    };
    assert_eq!(held(&zones), 2);
    let fill = || {
        for path in catalogs.iter().chain(&kept) {
            files.write(path, b"held").unwrap();
        }
    };
    // Both are there: a run keeps them.
    fill();
    prepare(&files, "dev-ana");
    assert_eq!((held(&catalogs), held(&kept)), (2, 2));
    for missing in &catalogs {
        fill();
        files.remove_file(missing).unwrap();
        prepare(&files, "dev-ana");
        assert_eq!((held(&zones), held(&catalogs), held(&kept)), (2, 0, 0));
    }
}

/// MG-REQ-1033.4: the pseudonyms of the failing rows a run of `dev-ana` samples have the key of
/// its raw, resolved only when a source has decisions.
#[test]
fn mg_req_1033_4_a_dev_publication_samples_with_the_dev_key() {
    let found = |pii: &str| {
        let source = format!(
            "kind = \"database\"\nconnection = {{ secret = \"erp\" }}\n[tables.orders]\n{pii}"
        );
        let files = environments();
        let path = Path::new(ROOT).join("sources").join("erp.toml");
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, source.as_bytes()).unwrap();
        in_environment(&files, None, "dev-ana", |ports| {
            let read_ports = ReadPorts {
                files: ports.files,
                parser: ports.sql_parser,
                python: None,
                database: ports.database,
            };
            let read = read_project(&read_ports, Path::new(ROOT)).unwrap();
            pii_key(ports, &read).is_some()
        })
    };
    assert!(found("[pii]\n\"orders.email\" = \"pseudonymize\"\n"));
    assert!(!found(""));
}
