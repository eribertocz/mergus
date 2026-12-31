//! What a run knows of the stores and the sources it attaches (MG-REQ-0704, MG-REQ-1002).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mergus_load::{
    CatalogSecrets, InputError, InputPorts, RunInputs, attach_kind, catalog_connection, store_of,
};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{Operation, Place, PortError, PortName};
use mergus_security::{ExposeSecret as _, SecretRef};
use mergus_sim::{SimEnvironment, SimFileSystem, SimKeychain};
use mergus_source::SourceCare;
use serde_json::json;

use crate::inputs::tokens::{first_load, with_secrets};
use crate::inputs::world::{self, World};
use crate::raw::on_disk::clock;
use crate::raw::retention::configuration;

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

// size: one test, whose length is the project it reads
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
    assert!(inputs.store().is_some());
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
