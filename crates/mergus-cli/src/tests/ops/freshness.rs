//! MG-REQ-0259 and MG-REQ-0732: a run judges its tables from the ops tables of the project,
//! which hold the runs of every environment (MG-REQ-1205.1), and from its own loads.

use std::path::Path;

use mergus_ops::{OpsSettings, OpsStore};
use mergus_ports::real::RealDatabase;
use mergus_ports::{Database, FileSystem, SqlValue, Timestamp, sql};
use mergus_runtime::{CancelToken, ReadPorts, read_project};
use mergus_security::{PII_KEY_DEV, SecretRef};
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimFileSystem, SimKeychain, SimPythonInstaller,
    SimRandom,
};
use serde_json::{Value, json};

use super::FileOps;
use crate::environment;
use crate::freshness::{breaches, facts};
use crate::run::Ports;
use crate::tests::publish::FakeMenura;
use crate::tests::{CACHE_DIR, NoInput, NoNetwork, ROOT, SPAWNER, SQL_PARSER, START, project};

/// A published model with `fresh = "1h"` that reads two raw tables, in the environment
/// `dev-ana`.
fn two_sources() -> SimFileSystem {
    let source = "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n\
                  key = \"id\"\n";
    project(&[
        (
            "project.toml",
            "name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"/srv/raw\"\n\
             [gold]\nprofile = \"local\"\nlocation = \"/srv/gold\"\n[environments.dev-ana]\n",
        ),
        ("sources/erp.toml", source),
        ("sources/crm.toml", source),
        (
            "models/gold/sales/mergus.toml",
            "[orders]\nfresh = \"1h\"\n",
        ),
        (
            "models/gold/sales/orders.sql",
            "SELECT o.id FROM raw.erp__orders AS o JOIN raw.crm__orders AS c ON o.id = c.id",
        ),
    ])
}

/// The ops database of the project in `files`, which knows a run of `dev-ana` that loaded
/// `erp` at 21:00 and `crm` at 23:00, and one of `prod` that loaded `erp` at 23:10.
fn history(files: &SimFileSystem) -> FileOps {
    let ops = FileOps::new();
    let settings = OpsSettings::of_project(Path::new(ROOT), None);
    let mut store = OpsStore::open(&ops, files, &settings).unwrap();
    for (environment, source, at) in [
        ("dev-ana", "erp", "21:00:00"),
        ("dev-ana", "crm", "23:00:00"),
        ("prod", "erp", "23:10:00"),
    ] {
        let at = format!("2026-11-22 {at}+00");
        let run = format!("{environment}-{source}");
        let text = |text: &str| SqlValue::Text(text.to_owned());
        let (run, environment, at) = (text(&run), text(environment), text(&at));
        let written = sql!(
            "INSERT INTO runs (run_id, command, environment, started_at, status) \
             VALUES (?, 'run', ?, CAST(? AS TIMESTAMPTZ), 'succeeded')"
        );
        let params = [run.clone(), environment, at.clone()];
        store.connection().execute(&written, &params).unwrap();
        let loaded = sql!(
            "INSERT INTO loads (run_id, source, table_name, mode, rows, status, started_at) \
             VALUES (?, ?, 'orders', 'full', 1, 'succeeded', CAST(? AS TIMESTAMPTZ))"
        );
        let params = [run, text(source), at];
        store.connection().execute(&loaded, &params).unwrap();
    }
    drop(store);
    // `ops.duckdb` is a real file of `ops`; the project's ops directory names it.
    files.write(&settings.database(), b"ops").unwrap();
    ops
}

/// Does `work` with the ports of a run of the environment `env` at 23:15:14, on `files` and the
/// ops database `ops`, with the secret `pii_key_dev` set.
// size: every port of a simulated run is set here, one per line
pub(in crate::tests) fn in_environment<T>(
    files: &SimFileSystem,
    ops: Option<&dyn Database>,
    env: &str,
    work: impl FnOnce(&Ports<'_>) -> T,
) -> T {
    let clock = SimClock::new(7, Timestamp::from_unix_nanos(START), ClockFaults::default());
    let key = SecretRef::from_name(PII_KEY_DEV).unwrap().variable();
    let environment =
        SimEnvironment::new([(key.as_str(), "fedcba9876543210fedcba9876543210")], None)
            .with_current_dir(ROOT)
            .with_cache_dir(CACHE_DIR);
    let database = RealDatabase::new(Path::new(""));
    let python = SimPythonInstaller::new(files);
    work(&Ports {
        environment: &environment,
        files,
        clock: &clock,
        random: &SimRandom::new(7),
        sql_parser: &*SQL_PARSER,
        terminal: false,
        input: None,
        confirmations: None,
        stderr_terminal: false,
        secret_input: &NoInput,
        keychain: &SimKeychain::new(),
        database: Some(&database),
        cancel: CancelToken::new(),
        cancel_again: CancelToken::new(),
        spawner: &*SPAWNER,
        python: &python,
        process: &FakeMenura,
        witness: None,
        ops_database: ops,
        network: &NoNetwork,
        env,
    })
}

/// The breaches a run of `dev-ana` with the loads `rows` finds at 23:15:14 in the project of
/// `files`, and when each of the two raw tables was last loaded.
fn judged(files: &SimFileSystem, ops: &FileOps, rows: &[Value]) -> (Vec<String>, Vec<Value>) {
    in_environment(files, Some(ops), "dev-ana", |ports| judged_by(ports, rows))
}

/// [`judged`] with the ports of the run.
fn judged_by(ports: &Ports<'_>, rows: &[Value]) -> (Vec<String>, Vec<Value>) {
    let read_ports = ReadPorts {
        files: ports.files,
        parser: ports.sql_parser,
        python: None,
        database: ports.database,
    };
    let root = Path::new(ROOT);
    let mut read = read_project(&read_ports, root).unwrap();
    let every = read.configuration.clone();
    read.configuration = environment::seen(ports, root, &every).unwrap();
    let rows: Vec<_> = rows
        .iter()
        .filter_map(|row| row.as_object().cloned())
        .collect();
    let facts = facts(ports, (root, &every), &rows);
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
    // Neither `prod`'s load nor the empty ops of the cache counts: `erp` is two hours old.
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
