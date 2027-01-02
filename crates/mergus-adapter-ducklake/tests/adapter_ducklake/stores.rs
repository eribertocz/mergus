//! The one store of a project (MG-REQ-0532), from its `code/project.toml` to the catalog a session
//! attaches.

use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};

use mergus_adapter::AdapterError;
use mergus_adapter_ducklake::{
    DuckLakeError, STORE, manifest_location, opening, opening_statements, reads_own, store_catalog,
    store_code,
};
use mergus_ports::{DuckLakeCatalog, FileSystem, Message, PortError, quote_qualified, sql};
use mergus_project::{Catalog, LayoutError, Warehouse, read_configuration};
use mergus_sim::SimFileSystem;

const ROOT: &str = "/project";

/// The store of the project whose `code/project.toml` ends with `keys`, or the codes and the keys of
/// what is wrong with it.
#[cfg(test)]
fn warehouse(keys: &str) -> Result<Warehouse, Vec<String>> {
    let (files, root) = (SimFileSystem::new(), Path::new(ROOT));
    files.create_dir_all(&root.join("code")).unwrap();
    let project = ["name = \"sales\"\n", keys].concat();
    files
        .write(&root.join("code/project.toml"), project.as_bytes())
        .unwrap();
    match read_configuration(&files, root) {
        Ok(configuration) => Ok(configuration.warehouse(root)),
        Err(LayoutError::Invalid(problems)) => Err(problems
            .iter()
            .map(|problem| format!("{} {}", problem.code(), problem.key().unwrap_or_default()))
            .collect()),
        Err(other) => panic!("{other}"),
    }
}

/// The catalog a session attaches for `keys`, whose secret has the value `connection`.
#[cfg(test)]
fn catalog(keys: &str, connection: Option<&str>) -> Option<DuckLakeCatalog> {
    store_catalog(&warehouse(keys).unwrap(), connection)
}

#[test]
fn mg_req_0532_1_the_store_is_in_sqlite_by_default() {
    for keys in ["", "[warehouse]\ncatalog = \"sqlite\"\n"] {
        let found = catalog(keys, None).unwrap();
        assert_eq!((found.alias.as_str(), found.encrypted), (STORE, false));
        // Both as this system writes them: DuckLake keeps the whole path of a data file whose folder
        // does not begin with the text of `data_path`, and such a store cannot move.
        let file = Path::new("/project/warehouse/catalog.sqlite");
        assert_eq!(found.sqlite().map(Path::new), Some(file), "{keys}");
        let data = ["", "project", "warehouse", "data", ""].join(MAIN_SEPARATOR_STR);
        assert_eq!(found.data_path, data, "{keys}");
        let location = ["ducklake:", &found.metadata].concat();
        assert_eq!(manifest_location(&found), location);
    }
}

#[test]
fn mg_req_0532_1_a_secret_names_a_catalog_in_postgresql() {
    let keys =
        "[warehouse]\ncatalog = { secret = \"store\" }\ndata = \"/mnt/d\"\nencrypted = true\n";
    let store = warehouse(keys).unwrap();
    let secret = "{ secret = \"store\" }".to_owned();
    assert_eq!(store.catalog, Catalog::Postgres { secret });
    // Without the value of the secret there is nothing to attach.
    assert_eq!(store_catalog(&store, None), None);
    let connection = "host=pg port=5432 dbname=sales user=mergus password=hunter2";
    let found = store_catalog(&store, Some(connection)).unwrap();
    assert_eq!(found.metadata, ["postgres:", connection].concat());
    assert!(found.encrypted);
    // MG-REQ-0254.8: a manifest names neither the user nor the password.
    let location = manifest_location(&found);
    assert_eq!(location, "ducklake:postgres:host=pg port=5432 dbname=sales");
}

#[test]
fn mg_req_0538_4_the_store_and_its_data_can_be_elsewhere() {
    let place = |keys: &str| {
        let store = warehouse(keys).unwrap();
        [store.location, store.data, store.published]
    };
    assert_eq!(
        place("[warehouse]\nlocation = \"stores/sales\"\n"),
        [
            "/project/stores/sales",
            "/project/stores/sales/data",
            "/project/mergus/published"
        ]
        .map(PathBuf::from)
    );
    // Who reads gold finds the documents beside it.
    assert_eq!(
        place("[warehouse]\ndata = \"/big disk/sales\"\n"),
        [
            "/project/warehouse",
            "/big disk/sales",
            "/big disk/sales/published"
        ]
        .map(PathBuf::from)
    );
}

/// MG-REQ-0532.1, MG-REQ-0538.5: there is one kind of table for the store, and nothing of the
/// former ones is left.
#[test]
fn mg_req_0532_1_no_other_kind_of_store_is_read() {
    let refused = |keys: &str| warehouse(keys).unwrap_err();
    let other = refused("[warehouse]\ncatalog = \"duckdb\"\n");
    assert!(other.contains(&"MG-0305 warehouse.catalog".to_owned()));
    assert_eq!(
        refused("[warehouse]\nport = 1\n"),
        ["MG-0304 warehouse.port"]
    );
    for former in ["raw", "gold", "ops"] {
        let keys = format!("[{former}]\nlocation = \"x\"\n");
        assert_eq!(refused(&keys), [format!("MG-0304 {former}")]);
    }
}

/// MG-REQ-0544.4 and MG-REQ-1052: who copies the lines asks PostgreSQL for a verified server, unless
/// it is on the same computer.
#[test]
fn mg_req_0544_4_the_lines_of_a_server_ask_for_tls() {
    let keys = "[warehouse]\ncatalog = { secret = \"store\" }\ndata = \"/mnt/d\"\n";
    let attach = |connection: &str| {
        let lines = opening_statements(&catalog(keys, Some(connection)).unwrap());
        let mut attach = lines.into_iter().filter(|line| line.starts_with("ATTACH"));
        attach.next().unwrap()
    };
    for (given, expected) in [
        (
            "host=pg dbname=sales user=mergus password=hunter2",
            "'ducklake:postgres:host=pg dbname=sales sslmode=verify-full'",
        ),
        (
            "postgresql://mergus:hunter2@pg:5433/sales?sslmode=verify-full",
            "'ducklake:postgres:host=pg port=5433 dbname=sales sslmode=verify-full'",
        ),
        (
            "host=localhost dbname=sales sslmode=disable",
            "'ducklake:postgres:host=localhost dbname=sales'",
        ),
    ] {
        let attach = attach(given);
        assert!(attach.contains(expected), "{given}: {attach}");
    }
    let lines = opening_statements(&catalog("", None).unwrap()).concat();
    assert!(!lines.contains("sslmode"), "{lines}");
}

#[test]
fn mg_req_0544_4_python_runs_the_lines_of_duckdb() {
    let opens = opening(&catalog("[warehouse]\nencrypted = true\n", None).unwrap());
    assert!(!opens.server);
    assert_eq!(opens.duckdb[2], "INSTALL httpfs; LOAD httpfs;");
    assert_eq!(
        opens.python[..2],
        ["import duckdb", "store = duckdb.connect()"]
    );
    assert_eq!(opens.python.len(), opens.duckdb.len() + 2);
    for (python, line) in opens.python[2..].iter().zip(&opens.duckdb) {
        let line = line.replace('\\', "\\\\").replace('"', "\\\"");
        assert_eq!(python, &format!("store.execute(\"{line}\")"));
    }
}

/// MG-REQ-0532.4: only what the person can put right has a code of its own.
#[test]
fn mg_req_0532_4_a_store_tells_the_code_of_its_failure() {
    let code = |error| store_code(&AdapterError::Storage(DuckLakeError::Port(error).into()));
    let detail = "another writer".to_owned();
    assert_eq!(code(PortError::Contended { detail }), Some("MG-0515"));
    let catalog = "store".to_owned();
    let encrypted = true;
    let other = PortError::OtherEncryption { catalog, encrypted };
    assert_eq!(code(other), Some("MG-0512"));
    assert_eq!(code(PortError::Failed(Message::said("full"))), None);
}

#[test]
fn mg_req_0532_5_a_view_of_mergus_reads_the_table_of_its_name() {
    let reads = |name: &str, table: &str| {
        let table = quote_qualified(&["gold", table]);
        let made = sql!("CREATE VIEW x AS SELECT * FROM {table};", table);
        reads_own(name, made.as_str())
    };
    assert!(reads("gold.shop.Sales", "shop.sales__0a1b"));
    assert!(!reads("gold.shop.sales", "shop.sales_2__0a1b"));
    assert!(!reads("gold.shop.sales", "shop.sales"));
}
