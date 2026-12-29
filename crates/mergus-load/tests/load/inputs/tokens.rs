//! The raw token of a table (MG-REQ-0711.1), read from the store on the real DuckDB; the
//! test returns at once when an extension is not cached and cannot be downloaded, except in
//! CI.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_contracts::{Text, text};
use mergus_load::{
    CatalogSecrets, InputError, RawError, SourceCheck, TriggerCheck, Watermarks, check_source,
    load_raw, open_store, store_of,
};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{Database, DatabaseLocation, Environment, FileSystem, SqlValue, sql};
use mergus_project::Configuration;
use mergus_sim::SimKeychain;
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity};
use serde_json::json;

use crate::raw::on_disk::{clock, extension_unavailable, orders, scratch};
use crate::raw::retention::configuration;

/// The configuration of a project whose store lies under `dir`, with the source `app`.
#[cfg(test)]
fn stored(dir: &Path) -> Configuration {
    let orders = json!({"orders": {"key": "id"}});
    let app = json!({"kind": "database", "engine": "duckdb", "location": "app.duckdb",
        "tables": orders});
    let mut project = configuration(&[("app", app)]);
    let location = dir.join("store").display().to_string();
    project.project.value = json!({"warehouse": {"location": location}});
    project
}

/// Runs `read` with the ports a secret of the catalog is resolved through.
#[cfg(test)]
fn with_secrets<T>(read: impl FnOnce(&CatalogSecrets<'_>) -> T) -> T {
    let keychain = SimKeychain::new();
    read(&CatalogSecrets {
        environment: &RealEnvironment,
        keychain: &keychain,
        clock: clock(),
        witness: None,
    })
}

/// Loads `rows` of `app.orders` as the load `id`, up to the watermark `after <id>`, of the project `project` at `root`.
#[cfg(test)]
pub(super) fn load(
    database: &RealDatabase,
    (project, root): (&Configuration, &Path),
    id: &str,
    rows: &[(i64, &str)],
) -> Result<(), RawError> {
    let files = &RealFileSystem;
    let store = with_secrets(|secrets| store_of(project, root, secrets, files));
    let mut store = open_store(database, files, &store.map_err(raw)?, clock())?;
    let previous = store.latest().unwrap();
    let marks = Watermarks {
        before: None,
        after: Some(format!("after {id}")),
        deletes_checked_at: None,
    };
    let mut load = orders(rows);
    id.clone_into(&mut load.load_id);
    let clock = RealClock::new();
    load_raw((&mut store, None), &clock, &load, previous.as_ref(), &marks)?;
    Ok(())
}

/// The failure of the store behind `error`; a secret is never one here.
#[cfg(test)]
fn raw(error: InputError) -> RawError {
    let InputError::Raw(error) = error else {
        panic!("{error}");
    };
    error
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

/// What `read` finds in the store, through `database`, of the project `configuration` at `root`.
#[cfg(test)]
pub(super) fn with_check<T>(
    database: &RealDatabase,
    configuration: &Configuration,
    root: &Path,
    read: impl FnOnce(&TriggerCheck<'_>) -> T,
) -> T {
    with_secrets(|secrets| {
        read(&TriggerCheck {
            database,
            files: &RealFileSystem,
            secrets,
            root,
            configuration,
        })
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

/// The check asks the source for its newest rows only when `mergus.loads` says that it was
/// loaded.
#[test]
fn mg_req_0733_4_a_trigger_reads_the_registry_of_its_own_source() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    let checked = |name: &str| {
        let mut asked = Vec::new();
        let mut attach = |source: &mergus_project::Source| {
            asked.push(source.name.clone());
            Err(Text::verbatim("asked"))
        };
        let found = with_check(&database, &project, &root, |check| {
            check_source(check, name, &[], &mut attach)
        });
        (found, asked)
    };
    let asked = SourceCheck::Failed(Text::verbatim("asked"));
    assert_eq!(checked("app"), (asked, vec!["app".to_owned()]));
    let (undeclared, _) = checked("erp");
    let SourceCheck::Failed(message) = undeclared else {
        panic!("{undeclared:?}");
    };
    assert_eq!(message, text!("load-source-undeclared", name = "erp"));
}

/// A source with an `incremental` has something new only past the last watermark.
#[test]
fn mg_req_0733_4_a_source_has_something_new_past_its_last_watermark() {
    let Some((database, mut project, root)) = first_load() else {
        return;
    };
    let app = &mut project.sources[0].file.value;
    app["tables"]["orders"]["incremental"] = json!("changed");
    let checked = |largest: &str| {
        let mut attach = |_: &mergus_project::Source| {
            let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
            for statement in [
                sql!("ATTACH ':memory:' AS app"),
                sql!("CREATE TABLE app.orders (changed VARCHAR)"),
            ] {
                connection.execute(&statement, &[]).unwrap();
            }
            let insert = sql!("INSERT INTO app.orders VALUES (?)");
            let largest = SqlValue::Text(largest.to_owned());
            connection.execute(&insert, &[largest]).unwrap();
            Ok(AttachedSource {
                connection,
                alias: "app".to_owned(),
                identity: EngineIdentity {
                    engine: DatabaseEngine::DuckDb,
                    version: String::new(),
                },
            })
        };
        with_check(&database, &project, &root, |check| {
            check_source(check, "app", &[], &mut attach)
        })
    };
    // The last load is `l1`, whose watermark `load` gives.
    assert_eq!(checked("after l1"), SourceCheck::Quiet);
    assert_eq!(checked("after l2"), SourceCheck::Fired(Vec::new()));
}
