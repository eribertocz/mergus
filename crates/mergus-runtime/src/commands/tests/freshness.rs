//! MG-REQ-0259 and MG-REQ-0732: a run judges its tables from the operations of the project,
//! which hold the runs of every environment (MG-REQ-1205.1), and from its own loads.

use std::path::Path;

use mergus_cycle::{ReadPorts, read_project, seen};
use mergus_ops::OpsStore;
use mergus_ports::{FileSystem, SqlValue, Timestamp, quote_qualified, sql};
use mergus_sim::{ClockFaults, SimClock, SimFileSystem};
use serde_json::{Value, json};

use super::{FileOps, ROOT, START, environment, on_a_project, operations, project};
use crate::commands::freshness::{breaches, facts};
use crate::commands::ports::Ports;

/// A published model with `fresh = "1h"` that reads two raw tables, in the environment
/// `dev-ana`.
fn two_sources() -> SimFileSystem {
    let source = "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
                  key = \"id\"\n";
    project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n[environments.dev-ana]\n",
        ),
        ("code/sources/erp.toml", source),
        (
            "code/sources/crm.toml",
            &source.replace("key", "name = \"crm_orders\"\nkey"),
        ),
        (
            "code/sources/crm_orders.model.yaml",
            "pauta: 1\nname: raw.crm_orders\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/gold/sales/mergus.toml",
            "[orders]\nfresh = \"1 hour\"\n",
        ),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ninputs: {raw_orders: raw.orders, crm: raw.crm_orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/gold/sales/orders.sql",
            "SELECT o.id FROM raw_orders AS o JOIN crm AS c ON o.id = c.id",
        ),
    ])
}

/// The operations of the project in `files`, which knows a run of `dev-ana` that loaded
/// `erp` at 21:00 and `crm` at 23:00, and one of `prod` that loaded `erp` at 23:10.
fn history(files: &SimFileSystem) -> FileOps {
    let ops = FileOps::new();
    let settings = operations(Path::new(ROOT));
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let mut store = OpsStore::open(&ops, files, &settings, &clock).unwrap();
    let into = |name: &str| quote_qualified(&["operations", "main", name]);
    for (environment, source, at) in [
        ("dev-ana", "erp", "21:00:00"),
        ("dev-ana", "crm", "23:00:00"),
        ("prod", "erp", "23:10:00"),
    ] {
        let at = format!("2026-11-22 {at}");
        let run = format!("{environment}-{source}");
        let text = |text: &str| SqlValue::Text(text.to_owned());
        let (run, environment, at) = (text(&run), text(environment), text(&at));
        let written = sql!(
            "INSERT INTO {runs} (run_id, command, environment, started_at, status) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMP), 'succeeded')",
            runs = into("runs")
        );
        let params = [run.clone(), environment, at.clone()];
        store.execute(&written, &params).unwrap();
        let loaded = sql!(
            "INSERT INTO {loads} (run_id, source, table_name, mode, rows, status, started_at) \
             VALUES (?, ?, 'orders', 'full', 1, 'succeeded', CAST(? AS TIMESTAMP))",
            loads = into("loads")
        );
        let params = [run, text(source), at];
        store.execute(&loaded, &params).unwrap();
    }
    drop(store);
    // They are a real file of `ops`; the project's folder names it.
    files.write(settings.place.file().unwrap(), b"").unwrap();
    ops
}

/// The breaches a run of `dev-ana` with the loads `rows` finds at 23:15:14 in the project of
/// `files`, and when each of the two raw tables was last loaded.
fn judged(files: &SimFileSystem, ops: &FileOps, rows: &[Value]) -> (Vec<String>, Vec<Value>) {
    let mut found = Default::default();
    on_a_project(|machine, call, _| {
        let machine = crate::Ports {
            environment: &environment(),
            files,
            clock: &SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default()),
            ops_database: Some(ops),
            ..*machine
        };
        found = judged_on(&Ports::new(&machine, call).on_environment("dev-ana"), rows);
    });
    found
}

/// [`judged`], on `ports`.
fn judged_on(ports: &Ports<'_>, rows: &[Value]) -> (Vec<String>, Vec<Value>) {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: None,
        database: ports.database,
    };
    let root = Path::new(ROOT);
    let mut read = read_project(&read_ports, root).unwrap();
    let every = read.configuration.clone();
    read.configuration = seen(&ports.cycle(), root, &every).unwrap();
    let rows: Vec<_> = rows
        .iter()
        .filter_map(|row| row.as_object().cloned())
        .collect();
    let facts = facts(ports, root, &rows);
    let last = ["crm", "erp"].map(|source| {
        let key = (source.to_owned(), "orders".to_owned());
        let at = facts.last_checked.get(&key).copied();
        json!(at.map(mergus_catalog::rfc3339))
    });
    let breached = breaches(ports, &read, &facts).into_keys().collect();
    (breached, last.to_vec())
}

#[test]
fn mg_req_0732_a_dev_run_is_judged_with_its_earlier_loads() {
    let files = two_sources();
    let ops = history(&files);
    // `prod`'s load does not count: `erp` is two hours old.
    let (breached, last) = judged(&files, &ops, &[]);
    assert_eq!(breached, ["gold.sales.orders"]);
    let crm = "2026-11-22T23:00:00.000Z";
    assert_eq!(last, [crm, "2026-11-22T21:00:00.000Z"]);
    // This run loads `erp` alone: the load of `crm` by the run before still counts.
    let now = "2026-11-22T23:15:14.000Z";
    let load = json!({"source": "erp", "table_name": "orders", "status": "succeeded",
        "started_at": now});
    let (breached, last) = judged(&files, &ops, &[load]);
    assert_eq!(breached, [""; 0]);
    assert_eq!(last, [crm, now]);
}
