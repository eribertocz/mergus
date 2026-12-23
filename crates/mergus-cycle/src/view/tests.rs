//! MG-REQ-1205.1 and MG-REQ-1203.6: the raw of a `dev-*` environment, its registry of loads and
//! what it reuses.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mergus_catalog::{CatalogStore, Publication, seal};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_contracts::hash::sha256_hex;
use mergus_plan::PlanRequest;
use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem, Timestamp};
use mergus_project::{PROD, read_configuration};
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimRandom};
use serde_json::{Value, json};

use super::{prepare_own_raw, seen};
use crate::{CyclePorts, ProjectView, ReadPorts, read_project, reused};

/// The root of the simulated project.
const ROOT: &str = "/work/sales";

/// The user cache directory.
const CACHE_DIR: &str = "/home/ana/.cache";

/// The gold of the simulated project.
const GOLD: &str = "/srv/gold";

/// Returns a simulated file system holding `entries`, given relative to [`ROOT`].
fn project(entries: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, contents) in entries {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, contents.as_bytes()).unwrap();
    }
    files
}

/// Does `work` with the ports of a run of the environment `env` on `files`.
fn in_environment<T>(
    files: &SimFileSystem,
    env: &str,
    work: impl FnOnce(&CyclePorts<'_>) -> T,
) -> T {
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None)
        .with_current_dir(ROOT)
        .with_cache_dir(CACHE_DIR);
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(0), ClockFaults::default());
    work(&CyclePorts {
        files,
        environment: &environment,
        keychain: &SimKeychain::new(),
        clock: &clock,
        adapter_clock: Arc::new(SimClock::new(
            7,
            Timestamp::from_unix_nanos(0),
            ClockFaults::default(),
        )),
        random: &SimRandom::new(7),
        sql_parser: &RealSqlParser::new(),
        database: None,
        witness: None,
        env,
    })
}

/// The entry of the table `name`, whose definition is `definition`.
fn table(name: &str, definition: &str) -> Value {
    json!({
        "name": name, "physical": format!("{name}__1"), "level": "A", "engine": "ducklake",
        "location": GOLD, "encrypted": false, "live": false,
        "freshness": {"data_as_of": "2026-11-22T20:00:00.000Z", "fresh": "1h"},
        "pin": {"kind": "live"},
        "quality": {"status": "passed", "passed": 1, "warned": 0, "failed": 0},
        "health": {"status": "healthy"}, "definition": definition,
    })
}

/// Publishes in `prod` a manifest of `tables`.
fn publish_tables(files: &SimFileSystem, tables: &[Value]) {
    let manifest: MergusManifest = serde_json::from_value(json!({
        "contract": "mergus_manifest", "contract_version": 1,
        "manifest_id": "00f067aa0ba902b7a3ce929d0e0e4736", "environment": "prod",
        "schema_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "state_document_id": {"origin": "ducklake:prod", "snapshot": "1"},
        "published_at": "2026-11-22T20:00:00.000Z", "readable_until": "2026-11-29T20:00:00.000Z",
        "catalogs": [],
        "tables": tables,
        "model_hash": "sha256:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        "run_id": "0af7651916cd43dd8448eb211c80319c", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap();
    let sealed = seal(manifest, None).unwrap();
    let clock = SimClock::new(1, Timestamp::from_unix_nanos(0), ClockFaults::default());
    let publication = Publication {
        schema: Some(b"{}"),
        state: b"{}",
        manifest: &sealed,
        moved_at: Timestamp::from_unix_nanos(0),
        clock: &clock,
    };
    // A catalog written by this binary carries its state version (MG-REQ-1541.1).
    let catalog = CatalogStore::local(files, Path::new(GOLD));
    catalog.mark_state().unwrap();
    catalog.publish(&publication).unwrap();
}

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
    in_environment(files, env, |ports| {
        prepare_own_raw(ports, Path::new(ROOT)).unwrap();
    });
}

#[test]
fn mg_req_1205_1_the_raw_of_dev_is_in_the_user_cache() {
    let files = environments();
    let raw = |env: &str| {
        in_environment(&files, env, |ports| {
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

/// MG-REQ-1203.6: `dev-ana` computes the model that reads its own raw and what reads that
/// model, and reuses the others; `staging` reuses every one, and `prod` none.
#[test]
fn mg_req_1203_6_dev_reuses_all_but_what_reads_its_raw() {
    let files = project(&[
        (
            "project.toml",
            "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n\
             [environments.dev-ana]\n[environments.staging]\n",
        ),
        (
            "sources/erp.toml",
            "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
             [pii]\n\"orders.email\" = \"pseudonymize\"\n",
        ),
        (
            "models/gold/sales/orders.sql",
            "SELECT email FROM raw.erp__orders",
        ),
        (
            "models/gold/sales/emails.sql",
            "SELECT count(email) AS n FROM orders",
        ),
        ("models/gold/sales/shops.sql", "SELECT 1 AS id"),
    ]);
    let names = ["emails", "orders", "shops"];
    let tables = names.map(|name| table(&format!("gold.sales.{name}"), &name.repeat(2)));
    publish_tables(&files, &tables);
    let reuse = |env: &str| {
        in_environment(&files, env, |ports| {
            let read_ports = ReadPorts {
                files: ports.files,
                parser: ports.sql_parser,
                python: None,
                database: ports.database,
            };
            let read = read_project(&read_ports, Path::new(ROOT)).unwrap();
            let view = ProjectView::of(ports, read).unwrap();
            let mut request = PlanRequest::new("0.8.0", env, BTreeSet::new());
            if let Some(reuse) = reused(ports, &view).unwrap() {
                reuse.give(&mut request);
            }
            request.reuse.into_iter().collect::<Vec<_>>()
        })
    };
    let entry = |name: &str| (name.to_owned(), name.repeat(2));
    assert_eq!(reuse("dev-ana"), [entry("shops")]);
    assert_eq!(reuse("staging"), names.map(entry));
    assert_eq!(reuse(PROD), []);
}
