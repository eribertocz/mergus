//! MG-REQ-1205.1: the directory of raw and the registry of loads of a `dev-*` environment.

use std::path::{Path, PathBuf};

use mergus_contracts::hash::sha256_hex;
use mergus_ports::FileSystem;
use mergus_project::{PROD, read_configuration};
use mergus_runtime::{ReadPorts, read_project};
use mergus_sim::{SimFileSystem, SimRandom};

use super::ops::freshness::in_environment;
use super::ops::status::{publish_tables, table};
use super::{CACHE_DIR, OPS_DATABASE, ROOT, Setup, project};
use crate::commands::Command;
use crate::environment::{prepare_own_raw, seen};
use crate::execution::reuse::reused;
use crate::models;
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
    let tables = names.map(|name| {
        let mut table = table(&format!("gold.sales.{name}"), "2026-11-22T20:00:00.000Z", 0);
        table["definition"] = name.repeat(2).into();
        table
    });
    publish_tables(&files, &tables);
    let reuse = |env: &str| {
        in_environment(&files, None, env, |ports| {
            let project = models::read(ports, "run").unwrap().unwrap().project;
            let every = read_configuration(ports.files, Path::new(ROOT)).unwrap();
            let reuse = reused(ports, &project, &every).unwrap().unwrap();
            reuse.into_iter().collect::<Vec<_>>()
        })
    };
    let entry = |name: &str| (name.to_owned(), name.repeat(2));
    assert_eq!(reuse("dev-ana"), [entry("shops")]);
    assert_eq!(reuse("staging"), names.map(entry));
    assert_eq!(reuse(PROD), []);
}

/// MG-REQ-0526.3: a plan reads the raw store its intermediates are in, so it fails as a run
/// does when that store cannot be opened (MG-REQ-0515.2).
#[test]
fn mg_req_0526_3_a_plan_reads_the_stored_intermediates() {
    let files = project(&[
        (
            "project.toml",
            "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/work/sales/raw\"\n",
        ),
        ("models/orders.sql", "SELECT 1 AS id"),
        ("models/mergus.toml", "[orders]\nmaterialize = true\n"),
    ]);
    let plan = Setup {
        files: &files,
        cwd: ROOT,
        args: &["plan"],
        vars: &[],
        random: &SimRandom::new(5),
        seed: 5,
        terminal: false,
        input: None,
    }
    .run_with_database(&*OPS_DATABASE);
    assert_eq!(plan.exit, 1, "{plan:?}");
    assert!(plan.stderr.contains("inside the project"), "{plan:?}");
}

/// MG-REQ-1541.2: the command opens the raw of its environment, so it checks the state version;
/// a command that only reads the files of the project does not.
#[test]
fn mg_req_1541_2_dev_checks_the_state_version() {
    assert!(Command::Dev.needs_state());
    assert!(!Command::Validate.needs_state());
}
