//! The state of a project (MG-REQ-1541, MG-REQ-1546.2): its check and its marking.

use std::path::Path;

use mergus_sim::SimFileSystem;
use mergus_upkeep::{State, UpkeepError};

use crate::support::{PROJECT, PUBLISHED, ROOT, project, text, write};

/// A pending record without a state version.
const RECORD: &str =
    r#"{"manifest_id":"1111111111111111111111111111111a","run_id":"r08","tables":["gold.a"]}"#;

/// That record in the published documents of the project.
const PENDING: &str = "mergus/published/catalog/envs/prod/pending/r08.json";

/// The marker of the version of the binary.
const MARKED: &str = "{\"state_version\":2}";

/// The file of the state version of the published documents.
const MARKER: &str = "mergus/published/catalog/state_version";

/// The state of the project in `files`, whose user has the cache folder `/cache`.
fn state(files: &SimFileSystem) -> State<'_> {
    State::of(files, Path::new(ROOT), Some(Path::new("/cache")))
}

/// The project with state that no marker versions.
fn old() -> SimFileSystem {
    project(&[
        ("code/project.toml", PROJECT),
        ("mergus/published/catalog/manifests/m.json", "{}"),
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

/// State of another version is refused with what to move away, and stays as it is
/// (MG-REQ-1546.2).
#[test]
fn mg_req_1541_state_version_checked() {
    let files = old();
    let state = state(&files);
    let error = state.check().unwrap_err();
    assert_eq!(error.code(), "MG-1504");
    let catalog = [PUBLISHED, "/catalog"].concat();
    assert_eq!(
        told(&error),
        format!(
            "`{catalog}` holds state of the state version 0, older than the state version 2 of \
             this binary: this version does not read it; move `{catalog}` away to begin again. No \
             table of the store is touched"
        )
    );
    for (version, code) in [(1, "MG-1504"), (3, "MG-1501")] {
        let marker = format!("{{\"state_version\":{version}}}");
        write(&files, MARKER, &marker);
        let error = state.check().unwrap_err();
        assert_eq!(error.code(), code);
        assert_eq!(told(&error), told(&refused(&catalog, version)));
        assert_eq!(text(&files, MARKER).unwrap(), marker);
    }
    assert!(told(&refused("a", 3)).contains("use a newer binary, or move `a` away"));
    assert_eq!(text(&files, PENDING).unwrap(), RECORD);
    write(&files, MARKER, MARKED);
    assert_eq!(state.check(), Ok(()));
}

/// Each store has published documents of its own: a `dev-*` environment has them in the cache
/// of the user (MG-REQ-1205.1), and one that declares its data elsewhere has them there.
#[test]
fn mg_req_1541_the_state_of_every_store_is_checked() {
    let environments = "[environments.dev-ana]\n[environments.far]\n\
                        warehouse = { location = \"/far\", data = \"/far data\" }\n";
    let files = project(&[("code/project.toml", &[PROJECT, environments].concat())]);
    let state = state(&files);
    for environment in ["prod", "dev-ana", "far"] {
        state.mark(environment).unwrap();
    }
    assert_eq!(state.check(), Ok(()));
    assert_eq!(text(&files, MARKER).as_deref(), Some(MARKED));
    let far = "/far data/published/catalog/state_version";
    assert_eq!(text(&files, far).as_deref(), Some(MARKED));
    write(&files, far, "{\"state_version\":3}");
    let refused = state.check().unwrap_err();
    assert!(told(&refused).starts_with("`/far data/published/catalog` holds"));
}

#[test]
fn mg_req_1541_a_root_without_state_is_marked() {
    let files = project(&[("code/project.toml", PROJECT)]);
    assert_eq!(state(&files).check(), Ok(()));
    assert_eq!(text(&files, MARKER), None, "a check marks nothing");
    state(&files).mark("prod").unwrap();
    assert_eq!(text(&files, MARKER).unwrap(), MARKED);

    // State of another version is not marked.
    let files = old();
    let error = state(&files).mark("prod").unwrap_err();
    assert_eq!(error.code(), "MG-1308", "{error}");
    assert_eq!(text(&files, MARKER), None);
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
