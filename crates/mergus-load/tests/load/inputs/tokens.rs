//! The raw token of a table (MG-REQ-0711.1), read from the store on the real DuckDB; the
//! test returns at once when an extension is not cached and cannot be downloaded, except in
//! CI.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mergus_contracts::{Text, text};
use mergus_load::{
    CatalogSecrets, InputError, InputPorts, ListedFile, RawError, RunInputs, SourceCheck,
    TriggerCheck, Watermarks, attach_kind, catalog_connection, check_source, load_raw, open_store,
    store_of,
};
use mergus_ports::real::{RealClock, RealDatabase, RealEnvironment, RealFileSystem};
use mergus_ports::{
    Clock as _, Database, DatabaseLocation, Environment, FileSystem, Operation, Place, PortError,
    PortName, SqlValue, Timestamp, sql,
};
use mergus_project::Configuration;
use mergus_security::{ExposeSecret as _, SecretRef};
use mergus_sim::{SimEnvironment, SimFileSystem, SimKeychain};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, SourceCare};
use serde_json::json;

use crate::inputs::world::{self, World};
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
        writer: None,
    })
}

/// Loads `rows` of `app.orders` as the load `id`, up to the watermark `after <id>`, of the project `project` at `root`.
#[cfg(test)]
pub(super) fn load(
    database: &RealDatabase,
    place: (&Configuration, &Path),
    id: &str,
    rows: &[(i64, &str)],
) -> Result<(), RawError> {
    let start = Timestamp::from_unix_nanos(0);
    load_from(database, place, (id, start), rows)
}

/// [`load`], of a load that began at `start` and ends now.
#[cfg(test)]
fn load_from(
    database: &RealDatabase,
    (project, root): (&Configuration, &Path),
    (id, start): (&str, Timestamp),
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
    load.extracted_at = start;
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
        let inputs = BTreeSet::from(["raw.orders".to_owned()]);
        let tokens = with_check(&database, &project, &root, |check| {
            check.raw(&[], &inputs, None).unwrap().tokens
        });
        tokens["raw.orders"].clone()
    };
    assert_eq!(token().as_deref(), Some("l1"));
    load(&database, place, "l2", &[(1, "CL")]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
    // A load without a changed row keeps the token.
    load(&database, place, "l3", &[]).unwrap();
    assert_eq!(token().as_deref(), Some("l2"));
}

/// Two loads that overlap: the one that began first ends last, and its rows are those that raw
/// holds. The token is its id, although the other one began after it.
#[test]
fn mg_req_0711_1_the_load_that_ended_last_gives_the_token() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    let place = (&project, root.as_path());
    let inputs = BTreeSet::from(["raw.orders".to_owned()]);
    let token = || {
        with_check(&database, &project, &root, |check| {
            let tokens = check.raw(&[], &inputs, None).unwrap().tokens;
            tokens["raw.orders"].clone()
        })
    };
    let now = RealClock::new().now();
    load_from(&database, place, ("newer", now), &[(1, "CL")]).unwrap();
    assert_eq!(token().as_deref(), Some("newer"));
    let before = Timestamp::from_unix_nanos(now.unix_nanos() - 3_600_000_000_000);
    load_from(&database, place, ("older", before), &[(1, "BO")]).unwrap();
    assert_eq!(token().as_deref(), Some("older"));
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

/// MG-REQ-0733.4: files read in place are new when the trigger did not list them, and files that
/// raw keeps are new until they are loaded, listed or not.
#[test]
fn mg_req_0733_4_files_are_new_until_they_are_seen_or_loaded() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    RealFileSystem.create_dir_all(&root.join("inbox")).unwrap();
    RealFileSystem
        .write(&root.join("inbox/a.csv"), b"id\n1\n")
        .unwrap();
    let app = project.project.value;
    for keeps_raw in [true, false] {
        let tables = json!({"days": {"path": "*.csv", "format": "csv"}});
        let files = json!({"kind": "files", "location": "inbox", "raw": keeps_raw,
            "tables": tables});
        let mut project = configuration(&[("exports", files)]);
        project.project.value = app.clone();
        let checked = |previous: &[ListedFile]| {
            let mut attach = |_: &mergus_project::Source| panic!("files are not attached");
            with_check(&database, &project, &root, |check| {
                check_source(check, "exports", previous, &mut attach)
            })
        };
        let SourceCheck::Fired(listing) = checked(&[]) else {
            panic!("nothing new");
        };
        assert_eq!(listing.len(), 1);
        let again = checked(&listing);
        let expected = if keeps_raw {
            SourceCheck::Fired(listing)
        } else {
            SourceCheck::Quiet
        };
        assert_eq!(again, expected, "{keeps_raw}");
        // A table that raw never held is loaded, though no file of it is there.
        RealFileSystem
            .remove_file(&root.join("inbox/a.csv"))
            .unwrap();
        let expected = if keeps_raw {
            SourceCheck::Fired(Vec::new())
        } else {
            SourceCheck::Quiet
        };
        assert_eq!(checked(&[]), expected, "{keeps_raw}");
        RealFileSystem
            .write(&root.join("inbox/a.csv"), b"id\n1\n")
            .unwrap();
    }
}

/// MG-REQ-0711.2: before the first load no database is asked, and once a store is there it is.
#[test]
fn mg_req_0711_2_the_tokens_before_a_load_need_no_store() {
    let root = scratch();
    let project = stored(&root);
    let known = |inputs: &[&str]| {
        let inputs = inputs.iter().map(|&input| input.to_owned()).collect();
        let files = (&RealFileSystem as &dyn FileSystem, root.as_path());
        TriggerCheck::tokens_before_loads(files, &project, &[], &inputs)
    };
    let none = BTreeMap::from([("raw.orders".to_owned(), None)]);
    assert_eq!(known(&["raw.orders", "raw.other"]), Some(none));
    let store = root.join("store");
    RealFileSystem.create_dir_all(&store).unwrap();
    RealFileSystem
        .write(&store.join("catalog.sqlite"), b"")
        .unwrap();
    assert_eq!(known(&["raw.orders"]), None);
    // What no source declares was never loaded.
    assert_eq!(known(&["raw.other"]), Some(BTreeMap::new()));
}

/// MG-REQ-1002: what does not attach is told by its kind alone.
#[test]
fn mg_req_1002_the_kind_of_a_failed_attach_is_told() {
    let extension = PortError::ExtensionUnavailable {
        extension: "hunter2".to_owned(),
        host: "hunter2".to_owned(),
        cache_dir: PathBuf::from("hunter2"),
    };
    let place = Place::new(PortName::FileSystem, Operation::Read, "hunter2");
    let kinds = [
        PortError::NotFound(place),
        extension,
        PortError::Refused {
            said: "hunter2".to_owned(),
            line: None,
        },
    ];
    let told = kinds.map(|error| attach_kind(&error).to_string());
    assert!(
        told.iter().all(|text| !text.contains("hunter2")),
        "{told:?}"
    );
    assert_eq!(told.iter().collect::<BTreeSet<_>>().len(), 3, "{told:?}");
}

/// MG-REQ-0704: a table that raw holds is read under the names and the types it has there, and one
/// never loaded is not known.
#[test]
fn mg_req_0704_the_columns_of_a_loaded_table_are_those_of_raw() {
    let Some((database, project, root)) = first_load() else {
        return;
    };
    let store = with_secrets(|secrets| store_of(&project, &root, secrets, &RealFileSystem));
    let store = store.unwrap();
    let source = "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"app.duckdb\"\n\
                  [tables.orders]\nkey = \"id\"\n[tables.visits]\nkey = \"id\"\n";
    let world = World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/app.toml", source),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64, changed: string}\n",
        ),
        (
            "code/models/orders.model.yaml",
            "pauta: 1\nname: intermediate.orders\ninputs: {raw_orders: raw.orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/orders.sql", "SELECT id FROM raw_orders"),
        (
            "code/sources/visits.model.yaml",
            "pauta: 1\nname: raw.visits\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/visits.model.yaml",
            "pauta: 1\nname: intermediate.visits\ninputs: {raw_visits: raw.visits}\n\
             code: {duckdb: visits.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/visits.sql", "SELECT id FROM raw_visits"),
    ]);
    let read = world.read();
    let plan = world::plan(&read, &BTreeSet::new());
    let ports = InputPorts {
        database: &database,
        files: &world.files,
        clock: &world.clock,
        random: &world.random,
        environment: "dev",
        work: world::root(),
    };
    let mut attach = |_: &mergus_project::Source, _: &SourceCare| panic!("nothing is attached");
    let inputs = RunInputs::as_loaded(&ports, &read, &plan, Some(&store), &mut attach).unwrap();
    let columns = inputs.columns();
    assert!(!columns.contains_key("raw.visits"), "{columns:?}");
    assert!(columns.keys().all(|name| name.starts_with("raw.orders")));
    let names = world::column_names(&columns["raw.orders"]);
    assert_eq!(names[0], "id BIGINT", "{names:?}");
    assert!(names.contains(&"_load_id VARCHAR".to_owned()), "{names:?}");
}

/// MG-REQ-1002: the connection of a catalog in PostgreSQL is the value of its secret, and one in
/// SQLite has none.
#[test]
fn mg_req_1002_the_connection_of_a_catalog_is_its_secret() {
    let root = Path::new("/work/shop");
    let files = SimFileSystem::new();
    let secret = SecretRef::from_name("lake").unwrap().variable();
    let keychain = SimKeychain::new();
    let connection = |catalog: serde_json::Value, value: Option<&str>| {
        let variables = value.map(|value| (secret.as_str(), value));
        let environment = SimEnvironment::new(variables, None);
        let secrets = CatalogSecrets {
            environment: &environment,
            keychain: &keychain,
            clock: clock(),
            witness: None,
            writer: None,
        };
        let mut project = configuration(&[]);
        project.project.value = json!({ "warehouse": { "catalog": catalog } });
        let warehouse = project.warehouse(root);
        catalog_connection(&warehouse, &secrets, &files, root)
    };
    let lake = json!("{ secret = \"lake\" }");
    let found = connection(lake.clone(), Some("host=db")).unwrap().unwrap();
    assert_eq!(found.expose_secret(), "host=db");
    assert!(connection(json!("sqlite"), None).unwrap().is_none());
    let missing = connection(lake, None);
    assert!(matches!(missing, Err(InputError::Secret(_))));
}
