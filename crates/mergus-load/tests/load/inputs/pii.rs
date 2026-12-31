//! The `[pii]` decisions in the inputs of a run (MG-REQ-1031, MG-REQ-1033.1): checked and
//! keyed before any source is read, applied to the columns the models see, and a table
//! stopped by a missing decided column leaves the other tables to load.

use std::cell::Cell;
use std::collections::BTreeMap;

use arrow::datatypes::DataType;
use mergus_load::{CatalogSecrets, InputPorts, Loadable, RawLoads, Wanted};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{CancelToken, Database, DatabaseLocation, FileSystem, SqlText};
use mergus_project::{ReadProject, Source, read_loadable};
use mergus_security::PiiKey;
use mergus_sim::{SimEnvironment, SimKeychain};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, SourceCare};

use crate::inputs::tokens::first_load;
use crate::inputs::world::World;
use crate::raw::on_disk::clock;

/// A key of pseudonyms.
const KEY: &str = "0123456789abcdef0123456789abcdef";

/// The source `erp`, a DuckDB file declaring `customers` and `orders`, with `pii`.
#[cfg(test)]
fn erp(pii: &str) -> String {
    format!(
        "kind = \"database\"\nengine = \"duckdb\"\nlocation = \"erp.duckdb\"\n\n\
         [tables.customers]\nkey = \"id\"\n\n[tables.orders]\nkey = \"id\"\n\n[pii]\n{pii}"
    )
}

/// A world whose models read both tables of `erp` with `pii`.
#[cfg(test)]
fn world(pii: &str) -> World {
    World::new(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", &erp(pii)),
        (
            "code/sources/customers.model.yaml",
            "pauta: 1\nname: raw.customers\nexternal: true\n\
             columns: {id: int64, email: string, phone: string}\n",
        ),
        (
            "code/models/c.model.yaml",
            "pauta: 1\nname: intermediate.c\ninputs: {customers: raw.customers}\n\
             code: {duckdb: c.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/c.sql", "SELECT id FROM customers"),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64, amount: int64}\n",
        ),
        (
            "code/models/o.model.yaml",
            "pauta: 1\nname: intermediate.o\ninputs: {orders: raw.orders}\n\
             code: {duckdb: o.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/o.sql", "SELECT id FROM orders"),
    ])
}

/// `customers` and `orders` in a real DuckDB in memory, attached as `erp`.
#[cfg(test)]
fn attached(database: &dyn Database) -> AttachedSource {
    let mut connection = database.connect(&DatabaseLocation::InMemory).unwrap();
    for sql in [
        "ATTACH ':memory:' AS erp",
        "CREATE TABLE erp.customers (id BIGINT, email VARCHAR, phone VARCHAR)",
        "INSERT INTO erp.customers VALUES (1, 'ana@example.com', '555-123-4567')",
        "CREATE TABLE erp.orders (id BIGINT, amount BIGINT)",
        "INSERT INTO erp.orders VALUES (7, 70)",
    ] {
        connection.execute(&SqlText::external(sql), &[]).unwrap();
    }
    AttachedSource {
        connection,
        alias: "erp".to_owned(),
        identity: EngineIdentity {
            engine: DatabaseEngine::DuckDb,
            version: "v1.4.2".to_owned(),
        },
    }
}

#[test]
fn mg_req_1031_models_see_decided_columns() {
    // MG-REQ-1031.3: a blocked column is absent from raw, a pseudonymized one is `VARCHAR`.
    let world = world(
        "\"customers.phone\" = \"block\"\n\"customers.email\" = { none = true, reason = \"public\" }\n\
         \"orders.amount\" = \"pseudonymize\"\n",
    );
    let project = world.read();
    let codes = codes(&loads(
        &world,
        &project,
        Some(PiiKey::new(KEY.into()).unwrap()),
    ));
    assert_eq!(codes, [None, None]);
    let columns = |table: &str| {
        let schema = world.store.latest(table).schema();
        let fields = schema.fields().iter();
        let fields = fields.map(|field| (field.name().clone(), field.data_type().clone()));
        fields.collect::<Vec<_>>()
    };
    let customers = columns("raw.customers");
    assert_eq!(customers[1], ("email".to_owned(), DataType::Utf8));
    assert!(!customers.iter().any(|(column, _)| column == "phone"));
    assert_eq!(
        columns("raw.orders")[1],
        ("amount".to_owned(), DataType::Utf8)
    );
}

#[test]
fn mg_req_1031_other_tables_load_after_a_missing_column() {
    // MG-REQ-1031.1: `MG-1005` stops `customers` only; `orders` loads.
    let world = world("\"customers.mobile\" = \"block\"\n");
    let project = world.read();
    assert_eq!(
        codes(&loads(&world, &project, None)),
        [Some("MG-1005"), None]
    );
    assert!(world.store.has("raw.orders"));
    assert!(!world.store.has("raw.customers"));
}

/// The loads of `project`, whose decisions pseudonymize with `pii_key`.
#[cfg(test)]
fn loads<'a>(world: &'a World, project: &'a ReadProject, pii_key: Option<PiiKey>) -> RawLoads<'a> {
    let attach = |_: &Source, _: &SourceCare| Ok(attached(&world.database));
    world.loads_keyed(project, pii_key, Box::new(attach))
}

/// The code of the failure of each extraction of `loads`, `None` for one that ended well.
#[cfg(test)]
fn codes(loads: &RawLoads<'_>) -> Vec<Option<&'static str>> {
    let extractions = loads.extractions().into_iter();
    let codes = extractions.map(|mut extraction| {
        let failure = extraction.run(&CancelToken::new()).err()?;
        Some(failure.code.unwrap_or("without a code"))
    });
    let codes = codes.collect();
    loads.end(None).unwrap();
    codes
}

// size: one project, with the literals of the ports of its loads
/// Opens the loads of the source `erp` with `pii`, whose keychain is empty, beside the files of a
/// source `exports`: the code of the failure of each table, and how many times a source was
/// attached. `None` outside CI when an extension is not cached and cannot be downloaded.
#[cfg(test)]
fn opened(pii: &str) -> Option<(Vec<Option<&'static str>>, usize)> {
    let (database, project, root) = first_load()?;
    let files = &RealFileSystem;
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    let warehouse = project.project.value["warehouse"]["location"].clone();
    write(
        "code/project.toml",
        &format!("name = \"sales\"\n[warehouse]\nlocation = {warehouse}\n"),
    );
    write("code/sources/erp.toml", &erp(pii));
    write(
        "code/sources/exports.toml",
        "kind = \"files\"\nlocation = \"data\"\n[tables.days]\npath = \"*.csv\"\n\
         format = \"csv\"\nkey = \"id\"\n",
    );
    write("data/a.csv", "id\n1\n");
    let read = read_loadable(files, &root).unwrap();
    assert!(read.broken.is_empty());
    let world = World::new(&[]);
    let ports = InputPorts {
        database: &database,
        files,
        clock: &world.clock,
        random: &world.random,
        environment: "dev",
        work: &root,
    };
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let secrets = CatalogSecrets {
        environment: &environment,
        keychain: &SimKeychain::new(),
        clock: clock(),
        witness: None,
        writer: None,
    };
    let count = Cell::new(0);
    let attach = |_: &Source, _: &SourceCare| {
        count.set(count.get() + 1);
        Ok(attached(&world.database))
    };
    let project = Loadable {
        root: &root,
        configuration: &read.configuration,
        seeds: &[],
    };
    let every = (Wanted::default(), BTreeMap::new());
    let loads = RawLoads::open(&ports, &secrets, project, every, Box::new(attach)).unwrap();
    Some((codes(&loads), count.get()))
}

#[test]
fn mg_req_1033_run_resolves_pii_key_before_any_source() {
    // MG-REQ-1033.1 and MG-REQ-0756.3: a decision that pseudonymizes, and no `pii_key`: `MG-1003`,
    // its source is not attached, and the others load.
    let Some(found) = opened("\"customers.email\" = \"pseudonymize\"\n") else {
        return;
    };
    let stopped = |code| (vec![Some(code), Some(code), None], 0);
    assert_eq!(found, stopped("MG-1003"));
    // MG-REQ-1031.4 and MG-REQ-1031.5 are checked first, the same way.
    let found = opened("\"customers.id\" = \"block\"\n").unwrap();
    assert_eq!(found, stopped("MG-1006"));
}
