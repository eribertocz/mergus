//! The `[pii]` decisions in the inputs of a run (MG-REQ-1031, MG-REQ-1033.1): checked and
//! keyed before any source is read, applied to the columns the models see, and a table
//! stopped by a missing decided column leaves the other tables to load.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mergus_cycle::{Run, RunError, Work};
use mergus_load::{CatalogSecrets, InputPorts, RunInputs};
use mergus_plan::StepFailure;
use mergus_ports::{CancelToken, Clock, Database, DatabaseLocation, SqlText, Timestamp};
use mergus_project::Source;
use mergus_sim::{ClockFaults, SimClock, SimEnvironment, SimKeychain};
use mergus_source::{AttachedSource, DatabaseEngine, EngineIdentity, SourceCare};

use crate::inputs::world::{self, World, column_names};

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
    let world = world("\"customers.phone\" = \"block\"\n\"orders.amount\" = \"pseudonymize\"\n");
    let project = world.read();
    let plan = world::plan(&project, &std::collections::BTreeSet::new());
    let mut attach = |_: &Source, _: &SourceCare| Ok(attached(&world.database));
    let inputs = world.inputs_with(&project, &plan, &mut attach);
    let columns = inputs.columns();
    let customers = column_names(&columns["raw.customers"]);
    assert_eq!(customers[..2], ["id BIGINT", "email VARCHAR"]);
    assert!(!customers.iter().any(|column| column.starts_with("phone")));
    let orders = column_names(&columns["raw.orders"]);
    assert_eq!(orders[..2], ["id BIGINT", "amount VARCHAR"]);
}

#[test]
fn mg_req_1031_other_tables_load_after_a_missing_column() {
    // MG-REQ-1031.1: `MG-1005` stops `customers` only; `orders` loads, then the run fails.
    let world = world("\"customers.mobile\" = \"block\"\n");
    let project = world.read();
    let run = Run::begin(&world.files, world::root(), "run1", CancelToken::new()).unwrap();
    let plan = world::plan(&project, run.available());
    let adopted = run.adopt(&plan).unwrap();
    let mut attach = |_: &Source, _: &SourceCare| Ok(attached(&world.database));
    let inputs = world.inputs_with(&project, &plan, &mut attach);
    let mut work = Work {
        extractions: inputs.extractions(),
        raw_snapshot: None,
        models: BTreeMap::new(),
        bytes_scanned: None,
    };
    let outcome = run.execute(&adopted, &world::cleared(), &mut work);
    drop(work);
    let Err(RunError::Extraction(failure)) = &outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(failure.code, Some("MG-1005"));
    assert!(world.store.has("raw.orders"));
    assert!(!world.store.has("raw.customers"));
    let report = run.finish(outcome);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
}

/// Opens the inputs of `world` with the keychain `keychain`, counting the sources attached.
#[cfg(test)]
fn open(world: &World, keychain: &SimKeychain) -> (Option<&'static str>, usize) {
    let project = world.read();
    let plan = world::plan(&project, &std::collections::BTreeSet::new());
    let ports = InputPorts {
        database: &world.database,
        files: &world.files,
        clock: &world.clock,
        random: &world.random,
        environment: "dev",
    };
    let environment = SimEnvironment::new(std::iter::empty::<(&str, &str)>(), None);
    let clock: Arc<dyn Clock> = Arc::new(SimClock::new(
        1,
        Timestamp::from_unix_nanos(0),
        ClockFaults::default(),
    ));
    let secrets = CatalogSecrets {
        environment: &environment,
        keychain,
        clock,
        witness: None,
    };
    let count = AtomicUsize::new(0);
    let mut attach = |_: &Source, _: &SourceCare| -> Result<AttachedSource, StepFailure> {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(attached(&world.database))
    };
    let code = RunInputs::open(&ports, &secrets, &project, &plan, &mut attach)
        .err()
        .and_then(|error| error.code());
    (code, count.load(Ordering::SeqCst))
}

#[test]
fn mg_req_1033_run_resolves_pii_key_before_any_source() {
    // MG-REQ-1033.1: a decision that pseudonymizes, and no `pii_key`: `MG-1003`, and no source
    // is attached.
    let world = world("\"customers.email\" = \"pseudonymize\"\n");
    assert_eq!(open(&world, &SimKeychain::new()), (Some("MG-1003"), 0));
    // MG-REQ-1031.4 and MG-REQ-1031.5 are checked first, the same way.
    let world = self::world("\"customers.id\" = \"block\"\n");
    assert_eq!(open(&world, &SimKeychain::new()), (Some("MG-1006"), 0));
}
