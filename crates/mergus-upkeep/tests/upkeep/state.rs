//! The state of a project (MG-REQ-1541, MG-REQ-1552, MG-REQ-1553): its check, its marking, its
//! migration and its restoration.

use mergus_contracts::Text;
use std::path::{Path, PathBuf};

use mergus_catalog::STATE_VERSION;
use mergus_ops::OpsSettings;
use mergus_ports::{Database, sql};
use mergus_sim::SimFileSystem;
use mergus_upkeep::{Migrated, State, UpkeepError, UpkeepPorts};
use serde_json::json;

use crate::support::{Ops, PROJECT, ROOT, project, shown, text, write};

/// A pending record as 0.8 wrote it, without a state version.
const RECORD: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

/// The pending record in the gold of the project.
const PENDING: &str = "/work/gold/catalog/envs/prod/pending/r08.json";

/// The marker of the version of the binary.
const MARKED: &str = "{\"state_version\":1}";

/// The state of the project in `files`, with the ops database `ops`.
fn state<'a>(files: &'a SimFileSystem, ops: Option<&'a Ops>) -> State<'a> {
    let ports = UpkeepPorts {
        files,
        database: None,
        ops_database: ops.map(|ops| ops as &dyn Database),
    };
    let root = Path::new(ROOT);
    let settings = OpsSettings::of_project(root, None);
    State::of(ports, root, settings)
}

/// The project with the state 0.8 left.
fn old() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        (".mergus/work/kept", ""),
        ("/work/gold/catalog/manifests/m.json", "{}"),
        (PENDING, RECORD),
    ])
}

fn state_version(version: &str) -> Text {
    Text::new("upkeep-state-version").with("version", version)
}

fn ops_version(version: &str) -> Text {
    Text::new("upkeep-ops-version").with("version", version)
}

#[test]
fn mg_req_1541_state_of_another_version_is_refused() {
    let files = old();
    let error = state(&files, None).check().unwrap_err();
    let expected = UpkeepError::Older {
        path: "/work/shop/.mergus".to_owned(),
        found: state_version("0"),
        binary: state_version("1"),
    };
    assert_eq!(error.code(), "MG-1504");
    assert_eq!(shown(&error), shown(&expected));

    write(&files, ".mergus/state_version", "{\"state_version\":2}");
    let error = state(&files, None).check().unwrap_err();
    let expected = UpkeepError::Newer {
        path: "/work/shop/.mergus".to_owned(),
        found: state_version("2"),
        binary: state_version("1"),
    };
    assert_eq!(error.code(), "MG-1501");
    assert_eq!(shown(&error), shown(&expected));
    assert_eq!(state(&files, None).migrate(false).unwrap_err(), error);

    // The gold is a state root too.
    write(&files, ".mergus/state_version", MARKED);
    let error = state(&files, None).check().unwrap_err();
    assert_eq!(error.code(), "MG-1504", "{error}");
    write(&files, "/work/gold/catalog/state_version", MARKED);
    assert_eq!(state(&files, None).check(), Ok(()));
}

#[test]
fn mg_req_1541_a_root_without_state_is_marked() {
    let raw = "[raw]\nprofile = \"local\"\nlocation = \"/work/raw\"\n";
    let files = project(&[("project.toml", &format!("{PROJECT}{raw}"))]);
    assert_eq!(state(&files, None).check(), Ok(()));
    assert_eq!(
        text(&files, ".mergus/state_version"),
        None,
        "a check marks nothing"
    );
    state(&files, None).mark("prod").unwrap();
    assert_eq!(text(&files, ".mergus/state_version").unwrap(), MARKED);
    assert_eq!(
        text(&files, "/work/gold/catalog/state_version").unwrap(),
        MARKED
    );

    // State of 0.8 is left to its migration.
    let files = old();
    let error = state(&files, None).mark("prod").unwrap_err();
    assert_eq!(error.code(), "MG-1308", "{error}");
    assert_eq!(text(&files, ".mergus/state_version"), None);
}

/// The files a migration of the state of [`old`] changes.
fn changed() -> Vec<String> {
    let files = [
        PENDING,
        "/work/gold/catalog/state_version",
        "/work/shop/.mergus/state_version",
    ];
    files.map(str::to_owned).to_vec()
}

#[test]
fn mg_req_1553_a_migration_is_backed_up_and_restored() {
    let (files, ops) = (old(), Ops::new());
    let state = state(&files, Some(&ops));
    let planned = Migrated {
        from: 0,
        to: STATE_VERSION,
        backup: None,
        changed: changed(),
    };
    assert_eq!(shown(&state.migrate(true).unwrap()), shown(&planned));
    assert_eq!(text(&files, PENDING).unwrap(), RECORD);
    assert_eq!(text(&files, ".mergus/state_version"), None);

    let backup = Some(PathBuf::from("/work/shop/.mergus/backup/state-0"));
    let done = state.migrate(false).unwrap();
    let expected = Migrated {
        backup: backup.clone(),
        ..planned
    };
    assert_eq!(shown(&done), shown(&expected));
    let record = text(&files, PENDING).unwrap();
    assert!(record.contains("\"state_version\":1"), "{record}");
    assert_eq!(text(&files, ".mergus/state_version").unwrap(), MARKED);
    assert_eq!(state.check(), Ok(()));
    let nothing = |to| Migrated {
        from: STATE_VERSION,
        to,
        backup: None,
        changed: Vec::new(),
    };
    assert_eq!(state.migrate(false).unwrap(), nothing(STATE_VERSION));

    let planned = Migrated {
        changed: changed(),
        ..nothing(0)
    };
    assert_eq!(shown(&state.restore(true).unwrap()), shown(&planned));
    assert_eq!(text(&files, ".mergus/state_version").unwrap(), MARKED);
    let restored = state.restore(false).unwrap();
    assert_eq!(shown(&restored), shown(&Migrated { backup, ..planned }));
    assert_eq!(text(&files, PENDING).unwrap(), RECORD);
    assert_eq!(text(&files, ".mergus/state_version"), None);
    assert_eq!(text(&files, "/work/gold/catalog/state_version"), None);
    assert_eq!(text(&files, ".mergus/backup/state-0/index.json"), None);
    assert_eq!(state.restore(false).unwrap(), nothing(STATE_VERSION));
}

#[test]
fn mg_req_1553_the_newest_whole_backup_is_restored_with_the_ops_database() {
    let files = project(&[("project.toml", PROJECT)]);
    let database = OpsSettings::of_project(Path::new(ROOT), None).database();
    let at = |name: &str| format!("{}{name}", database.display());
    write(&files, &at(""), "new");
    write(&files, &at(".wal"), "new log");
    let index = |ops: bool| {
        json!({
            "from": 3,
            "files": [{ "path": "/work/shop/kept", "copy": "files/0" }, { "path": "/work/shop/added", "copy": null }],
            "ops": ops.then_some("ops.duckdb"),
        })
        .to_string()
    };
    write(&files, "added", "new");
    write(&files, ".mergus/backup/state-3/index.json", &index(true));
    write(&files, ".mergus/backup/state-3/files/0", "old");
    write(&files, ".mergus/backup/state-3/ops.duckdb", "old ops");
    write(&files, ".mergus/backup/state-2/index.json", &index(false));
    // Neither is a whole backup.
    write(&files, ".mergus/backup/state-9/files/0", "torn");
    write(&files, ".mergus/backup/others/index.json", &index(true));

    let restored = state(&files, None).restore(false).unwrap();
    let mut changed = vec![
        at(""),
        "/work/shop/added".to_owned(),
        "/work/shop/kept".to_owned(),
    ];
    changed.sort();
    let expected = Migrated {
        from: STATE_VERSION,
        to: 3,
        backup: Some(PathBuf::from("/work/shop/.mergus/backup/state-3")),
        changed,
    };
    assert_eq!(restored, expected);
    assert_eq!(text(&files, "kept").unwrap(), "old");
    assert_eq!(text(&files, "added"), None);
    assert_eq!(text(&files, &at("")).unwrap(), "old ops");
    assert_eq!(
        text(&files, &at(".wal")),
        None,
        "the log of the database it replaces"
    );
}

#[test]
fn mg_req_1553_a_backup_with_a_malformed_index_is_refused() {
    let files = project(&[("project.toml", PROJECT)]);
    write(&files, ".mergus/backup/state-2/index.json", "{}");
    let error = state(&files, None).restore(false).unwrap_err();
    assert_eq!(error.code(), "MG-1303");
    assert!(
        error.to_string().contains("the backup index is malformed"),
        "{error}"
    );
}

#[test]
fn mg_req_1547_the_ops_database_is_migrated_too() {
    let (files, ops) = (project(&[("project.toml", PROJECT)]), Ops::new());
    let state = state(&files, Some(&ops));
    state.mark("prod").unwrap();
    ops.alter(&[
        sql!("ALTER TABLE alerts DROP COLUMN environment"),
        sql!("ALTER TABLE incidents DROP COLUMN environment"),
        sql!("UPDATE contract SET version = '1.0.0'"),
    ]);
    // The simulated file stands for the real one that DuckDB opens.
    let database = OpsSettings::of_project(Path::new(ROOT), None).database();
    let database = database.display().to_string();
    write(&files, &database, "old");
    let done = state.migrate(false).unwrap();
    assert_eq!(done.changed, std::slice::from_ref(&database));
    assert!(done.backup.is_some());
    assert_eq!(state.migrate(false).unwrap().changed, [""; 0]);

    ops.alter(&[sql!("UPDATE contract SET version = '9.0.0'")]);
    let error = state.migrate(true).unwrap_err();
    let expected = UpkeepError::Newer {
        path: database,
        found: ops_version("9.0.0"),
        binary: ops_version("1.1.0"),
    };
    assert_eq!(error, expected);
}

#[test]
fn mg_req_1541_a_version_that_is_not_newer_is_not_said_to_be_newer() {
    for (found, code) in [(0, "MG-1504"), (1, "MG-1504"), (2, "MG-1501")] {
        let refused = mergus_catalog::CatalogError::StateVersion {
            key: "envs/prod/latest".to_owned(),
            found,
            binary: 1,
        };
        assert_eq!(UpkeepError::from(&refused).code(), code, "{found}");
    }
}
