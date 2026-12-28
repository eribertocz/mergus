//! The state of a project (MG-REQ-1541, MG-REQ-1546.2): its check and its marking.

use std::path::Path;

use mergus_ops::OpsSettings;
use mergus_ports::{Database, sql};
use mergus_sim::SimFileSystem;
use mergus_upkeep::{State, UpkeepError, UpkeepPorts};

use crate::support::{Ops, PROJECT, ROOT, project, text, write};

/// A pending record without a state version.
const RECORD: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

/// The pending record in the gold of the project.
const PENDING: &str = "/work/gold/catalog/envs/prod/pending/r08.json";

/// The marker of the version of the binary.
const MARKED: &str = "{\"state_version\":2}";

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

/// The project with state that no marker versions.
fn old() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        (".mergus/work/kept", ""),
        ("/work/gold/catalog/manifests/m.json", "{}"),
        (PENDING, RECORD),
    ])
}

/// The error of the state of another version at `path`.
fn refused(path: &str, found: u32) -> UpkeepError {
    UpkeepError::Version {
        path: path.to_owned(),
        found,
        binary: 2,
    }
}

/// `error` with `/` in its paths on every system.
fn told(error: &UpkeepError) -> String {
    error.to_string().replace('\\', "/")
}

/// Every state root is checked: `.mergus/`, the ops database and the catalog of the gold. State
/// of another version is refused with what to move away, and stays as it is (MG-REQ-1546.2).
#[test]
fn mg_req_1541_state_version_checked() {
    let (files, ops) = (old(), Ops::new());
    let state = state(&files, Some(&ops));
    let error = state.check().unwrap_err();
    assert_eq!(error.code(), "MG-1504");
    assert_eq!(
        told(&error),
        "`/work/shop/.mergus` holds state of the state version 0, older than the state version 2 \
         of this binary: this version does not read it; move `/work/shop/.mergus` away to begin \
         again. No table of the store is touched"
    );
    for (version, code) in [(1, "MG-1504"), (3, "MG-1501")] {
        let marker = format!("{{\"state_version\":{version}}}");
        write(&files, ".mergus/state_version", &marker);
        let error = state.check().unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(told(&error), told(&refused("/work/shop/.mergus", version)));
        assert_eq!(text(&files, ".mergus/state_version").unwrap(), marker);
    }
    assert!(told(&refused("a", 3)).contains("use a newer binary, or move `a` away"));

    // The gold is a state root too.
    write(&files, ".mergus/state_version", MARKED);
    let error = state.check().unwrap_err();
    assert_eq!(told(&error), told(&refused("/work/gold/catalog", 0)));
    assert_eq!(text(&files, PENDING).unwrap(), RECORD);
    write(&files, "/work/gold/catalog/state_version", MARKED);
    assert_eq!(state.check(), Ok(()));

    // So is the ops database, whose version is a row of it. The simulated file stands for the
    // real one that DuckDB opens.
    let database = OpsSettings::of_project(Path::new(ROOT), None).database();
    let database = database.display().to_string();
    write(&files, &database, "");
    ops.alter(&[]);
    assert_eq!(state.check(), Ok(()));
    ops.alter(&[sql!(
        "DELETE FROM contract WHERE contract = 'state_version'"
    )]);
    assert_eq!(state.check().unwrap_err(), refused(&database, 0));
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

    // State of another version is not marked.
    let files = old();
    let error = state(&files, None).mark("prod").unwrap_err();
    assert_eq!(error.code(), "MG-1308", "{error}");
    assert_eq!(text(&files, ".mergus/state_version"), None);
}

#[test]
fn mg_req_1541_a_version_that_is_not_newer_is_not_said_to_be_newer() {
    for (found, code) in [
        (0, "MG-1504"),
        (1, "MG-1504"),
        (2, "MG-1504"),
        (3, "MG-1501"),
    ] {
        let refused = mergus_catalog::CatalogError::StateVersion {
            key: "envs/prod/latest".to_owned(),
            found,
            binary: 2,
        };
        assert_eq!(UpkeepError::from(&refused).code(), code, "{found}");
    }
}
