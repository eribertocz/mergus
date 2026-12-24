//! What the scheduler reads of the project: its fresh tables and the sources of its gold
//! (MG-REQ-0731, MG-REQ-0734).

use std::collections::BTreeSet;
use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::{CancelToken, ParseOnce, PythonInstaller, ReadOnce, Timestamp};
use mergus_publish::{FreshTable, Taker, acquire, gold_catalog};
use mergus_schedule::{ScheduleWorld as _, ScheduledTable};
use mergus_sim::{
    ClockFaults, SimClock, SimEnvironment, SimKeychain, SimPythonInstaller, SimRandom,
};

use crate::run::Ports;
use crate::schedule::breach_findings;
use crate::schedule::world::{Turn, World};
use serde_json::json;

use crate::tests::publish::FakeMenura;
use crate::tests::{
    CACHE_DIR, NoInput, NoNetwork, OPS_DATABASE, ROOT, SPAWNER, SQL_PARSER, START, project,
};

/// Its zones, each at its own location.
const PROJECT: &str = "\
name = \"sales\"
[raw]
profile = \"local\"
location = \"data/raw\"
[gold]
profile = \"local\"
location = \"data/gold\"
";

// size: every port of a simulated scheduler is set here, one per line
#[test]
fn mg_req_0731_the_scheduler_reads_the_fresh_tables_and_their_sources() {
    let source = "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n";
    let files = project(&[
        ("project.toml", PROJECT),
        ("sources/erp.toml", source),
        ("models/stg.sql", "SELECT 1 AS id FROM raw.erp__orders"),
        ("models/gold/sales/fresh.sql", "SELECT id FROM stg"),
        ("models/gold/sales/later.sql", "SELECT id FROM fresh"),
        ("models/gold/sales/new.sql", "SELECT id FROM fresh"),
        ("models/gold/sales/plain.sql", "SELECT 1 AS id"),
        ("models/gold/sales/mergus.toml", "[fresh]\nfresh = \"6h\"\n"),
    ]);
    let once = ReadOnce::new(&files, crate::project::is_project_file);
    let parser = ParseOnce::new(&*SQL_PARSER);
    let environment = SimEnvironment::new([] as [(&str, &str); 0], None)
        .with_current_dir(ROOT)
        .with_cache_dir(CACHE_DIR);
    let now = Timestamp::from_unix_nanos(START);
    let clock = SimClock::new(7, now, ClockFaults::default());
    let (random, keychain) = (SimRandom::new(7), SimKeychain::new());
    let python = SimPythonInstaller::new(&files);
    let ports = Ports {
        environment: &environment,
        files: &once,
        clock: &clock,
        random: &random,
        sql_parser: &parser,
        terminal: false,
        input: None,
        confirmations: None,
        stderr_terminal: false,
        secret_input: &NoInput,
        keychain: &keychain,
        database: None,
        cancel: CancelToken::new(),
        cancel_again: CancelToken::new(),
        spawner: &*SPAWNER,
        python: &python as &dyn PythonInstaller,
        process: &FakeMenura,
        witness: None,
        ops_database: Some(&*OPS_DATABASE),
        network: &NoNetwork,
        env: mergus_project::PROD,
    };
    let world = World {
        ports: &ports,
        turn: Turn::new(&once, &parser),
        root: Path::new(ROOT).to_path_buf(),
        python: None,
        host: String::new(),
        run_id: String::new(),
    };
    let found = world.freshness(now).unwrap();
    let fresh: Vec<(&str, bool)> = found
        .iter()
        .map(|(table, judged)| (table.model.as_str(), judged.due))
        .collect();
    // Never checked: due.
    assert_eq!(fresh, [("fresh", true)]);
    let table = |model: &str, sources: &[&str]| ScheduledTable {
        model: model.to_owned(),
        sources: sources
            .iter()
            .map(|&name| name.to_owned())
            .collect::<BTreeSet<_>>(),
    };
    assert_eq!(
        world.gold_tables().unwrap(),
        [
            table("fresh", &["erp"]),
            table("later", &["erp"]),
            table("new", &["erp"]),
            table("plain", &[])
        ]
    );
    a_breach_reaches_the_published_tables(&found[0].0);
    the_lease_of_the_gold_is_seen(&world, now);
}

/// The scheduler sees the lease another command holds in the gold of its environment
/// (MG-REQ-0734).
fn the_lease_of_the_gold_is_seen(world: &World<'_, '_>, now: Timestamp) {
    assert!(world.live_lease(now).is_none());
    let (files, clock) = (world.ports.files, world.ports.clock);
    let gold = gold_catalog(files, &world.root, "data/gold");
    let taker = Taker {
        run_id: "b2".to_owned(),
        command: "run".to_owned(),
        host: "alpha".to_owned(),
        project: world.root.clone(),
        pid: 77,
    };
    let held = acquire(gold, files, clock, world.ports.env, taker).unwrap();
    let seen = world.live_lease(now).map(|lease| lease.run_id);
    assert_eq!(seen.as_deref(), Some("b2"));
    held.release().unwrap();
}

/// The breach of `table` affects it and what reads it, but `new`, which no manifest names;
/// without it in the manifest there is none (MG-REQ-0732.1).
fn a_breach_reaches_the_published_tables(table: &FreshTable) {
    let names = ["fresh", "later", "plain"].map(|name| format!("gold.sales.{name}"));
    let found = breach_findings(&manifest(&names), &[table], &[]);
    let affected: Vec<&[String]> = found
        .opened
        .iter()
        .map(|incident| incident.affected_tables.as_slice())
        .collect();
    assert_eq!(affected, [&names[..2]]);
    let found = breach_findings(&manifest(&names[1..]), &[table], &[table]);
    assert!(found.opened.is_empty());
    assert_eq!(found.resolved[0].model.as_ref(), Some(&names[0]));
}

/// A manifest of the tables `names`.
fn manifest(names: &[String]) -> MergusManifest {
    let id = json!({"origin": "ducklake:prod", "snapshot": "1"});
    let table = |name: &String| {
        json!({
            "name": name, "physical": name, "level": "A", "engine": "ducklake",
            "location": "/gold", "encrypted": false, "live": false, "freshness": {},
            "pin": {"kind": "live"}, "health": {"status": "healthy"},
            "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
        })
    };
    serde_json::from_value(json!({
        "contract": "mergus-manifest", "contract_version": 1, "manifest_id": "1",
        "environment": "prod", "schema_document_id": id, "state_document_id": id,
        "published_at": "", "readable_until": "", "catalogs": [],
        "tables": names.iter().map(table).collect::<Vec<_>>(),
        "model_hash": "", "run_id": "1", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap()
}
