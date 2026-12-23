//! The raw token of a table (MG-REQ-0711.1), read from raw and ops on the real DuckDB; the
//! test returns at once when an extension is not cached and cannot be downloaded, except in
//! CI.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_adapter_ducklake::zone_storage;
use mergus_load::{
    CatalogSecrets, RawError, TriggerCheck, Watermarks, load_raw, open_ops, open_raw,
};
use mergus_ports::Environment;
use mergus_ports::FileSystem;
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_project::Configuration;
use mergus_sim::SimKeychain;
use serde_json::json;

use crate::raw::on_disk::{clock, extension_unavailable, orders, scratch};
use crate::raw::retention::configuration;

/// The configuration of a project whose raw and ops lie under `dir`, with the source `app`.
#[cfg(test)]
fn stored(dir: &Path) -> Configuration {
    let orders = json!({"orders": {"key": "id"}});
    let app = json!({"kind": "database", "engine": "duckdb", "location": "app.duckdb",
        "tables": orders});
    let place = |zone: &str| {
        let location = dir.join(zone);
        RealFileSystem
            .create_dir_all(&location.join("data"))
            .unwrap();
        json!({"profile": "local", "location": location.display().to_string()})
    };
    let mut project = configuration(&[("app", app)]);
    project.project.value = json!({"raw": place("raw"), "ops": place("ops")});
    project
}

/// Loads `rows` of `app.orders` as the load `id`, up to the watermark `after <id>`, of the project `project` at `root`.
#[cfg(test)]
pub(super) fn load(
    database: &RealDatabase,
    (project, root): (&Configuration, &Path),
    id: &str,
    rows: &[(i64, &str)],
) -> Result<(), RawError> {
    let zones = zone_storage(project);
    let files = &RealFileSystem;
    let mut raw = open_raw(database, files, &zones[0], root, None, clock())?;
    let mut ops = open_ops(database, files, &zones[1], root, None, clock())?;
    let previous = raw.latest().unwrap();
    let marks = Watermarks {
        before: None,
        after: Some(format!("after {id}")),
        deletes_checked_at: None,
    };
    let mut load = orders(rows);
    id.clone_into(&mut load.load_id);
    let clock = RealClock::new();
    load_raw(&mut raw, &mut ops, &clock, &load, previous.as_ref(), &marks)?;
    Ok(())
}

/// A new project after its load `l1`, with its database and its root; `None` outside CI when an
/// extension is not cached and cannot be downloaded.
#[cfg(test)]
pub(super) fn first_load() -> Option<(RealDatabase, Configuration, PathBuf)> {
    let in_ci = RealEnvironment.var("CI").is_some();
    let Some(cache) = RealEnvironment.cache_dir() else {
        assert!(!in_ci, "no user cache directory in CI");
        return None;
    };
    let (database, dir) = (RealDatabase::new(&cache), scratch());
    let (project, root) = (stored(&dir), dir.join("project"));
    RealFileSystem.create_dir_all(&root).unwrap();
    match load(&database, (&project, &root), "l1", &[(1, "PE")]) {
        Ok(()) => Some((database, project, root)),
        Err(error) if extension_unavailable(&error) => {
            assert!(!in_ci, "an extension is unavailable in CI: {error}");
            None
        }
        Err(error) => panic!("{error}"),
    }
}

/// What `read` finds in ops, through `database`, of the project `configuration` at `root`.
#[cfg(test)]
pub(super) fn with_check<T>(
    database: &RealDatabase,
    configuration: &Configuration,
    root: &Path,
    read: impl FnOnce(&TriggerCheck<'_>) -> T,
) -> T {
    let keychain = SimKeychain::new();
    let secrets = CatalogSecrets {
        environment: &RealEnvironment,
        keychain: &keychain,
        clock: clock(),
        witness: None,
    };
    read(&TriggerCheck {
        database,
        files: &RealFileSystem,
        secrets: &secrets,
        root,
        configuration,
    })
}

#[test]
fn mg_req_0711_1_a_token_is_the_last_load_that_changed_a_row() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    let place = (&project, root.as_path());
    let token = || {
        let inputs = BTreeSet::from(["raw.app__orders".to_owned()]);
        let tokens = with_check(&database, &project, &root, |check| {
            check.raw_tokens(&[], &inputs).unwrap()
        });
        tokens["raw.app__orders"].clone()
    };
    assert_eq!(token().as_deref(), Some("l1"));
    load(&database, place, "l2", &[(1, "CL")]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
    // A load without a changed row keeps the token.
    load(&database, place, "l3", &[]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
}
