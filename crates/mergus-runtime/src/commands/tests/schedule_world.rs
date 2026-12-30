//! What the scheduler reads of the project: its fresh tables and the sources of its gold
//! (MG-REQ-0731, MG-REQ-0734).

use std::collections::BTreeSet;
use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ops::alerts::{AlertKind, Findings, Incident};
use mergus_ports::{ParseOnce, ReadOnce, Timestamp};
use mergus_publish::{FreshTable, Taker, acquire};
use mergus_schedule::{ScheduleWorld as _, ScheduledTable};
use serde_json::json;

use super::{FileOps, ROOT, START, environment, on_a_project, operations, project};
use crate::commands::ops::alerts::Alerts;
use crate::commands::ports::Ports;
use crate::commands::project::is_project_file;
use crate::commands::schedule::breach_findings;
use crate::commands::schedule::world::{Turn, World};

const PROJECT: &str = "name = \"sales\"\n";

// size: one project and what the scheduler reads of it
#[test]
fn mg_req_0731_the_scheduler_reads_the_fresh_tables_and_their_sources() {
    let source = "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n";
    let files = project(&[
        ("code/project.toml", PROJECT),
        ("code/sources/erp.toml", source),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/stg.model.yaml",
            "pauta: 1\nname: intermediate.stg\ninputs: {orders: raw.orders}\n\
             code: {duckdb: stg.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/stg.sql", "SELECT 1 AS id FROM orders"),
        (
            "code/models/gold/sales/fresh.model.yaml",
            "pauta: 1\nname: gold.sales.fresh\ninputs: {stg: intermediate.stg}\n\
             code: {duckdb: fresh.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/gold/sales/fresh.sql", "SELECT id FROM stg"),
        (
            "code/models/gold/sales/later.model.yaml",
            "pauta: 1\nname: gold.sales.later\ninputs: {fresh: gold.sales.fresh}\n\
             code: {duckdb: later.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/gold/sales/later.sql", "SELECT id FROM fresh"),
        (
            "code/models/gold/sales/new.model.yaml",
            "pauta: 1\nname: gold.sales.new\ninputs: {fresh: gold.sales.fresh}\n\
             code: {duckdb: new.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/gold/sales/new.sql", "SELECT id FROM fresh"),
        (
            "code/models/gold/sales/plain.model.yaml",
            "pauta: 1\nname: gold.sales.plain\ncode: {duckdb: plain.sql}\ncolumns: {id: int32}\n",
        ),
        ("code/models/gold/sales/plain.sql", "SELECT 1 AS id"),
        (
            "code/models/gold/sales/mergus.toml",
            "[fresh]\nfresh = \"6 hours\"\n",
        ),
    ]);
    let ops = FileOps::new();
    on_a_project(|machine, call, _| {
        let (once, parser) = (
            ReadOnce::new(&files, is_project_file),
            ParseOnce::new(machine.sql_parser),
        );
        let machine = crate::Ports {
            environment: &environment(),
            files: &once,
            sql_parser: &parser,
            database: None,
            ops_database: Some(&ops),
            ..*machine
        };
        let world = World {
            ports: &Ports::new(&machine, call),
            turn: Turn::new(&once, &parser),
            root: Path::new(ROOT).to_path_buf(),
            python: None,
            host: String::new(),
            run_id: String::new(),
        };
        what_it_reads(&world);
        an_alert_that_is_not_sent_is_told(world.ports);
    });
}

/// `world` reads the fresh table, which is due, and the four gold tables with their sources.
fn what_it_reads(world: &World<'_, '_>) {
    let now = Timestamp::from_unix_nanos(START);
    let found = world.freshness(now).unwrap();
    let fresh: Vec<(&str, bool)> = found
        .iter()
        .map(|(table, judged)| (table.model.as_str(), judged.due))
        .collect();
    // Never checked: due.
    assert_eq!(fresh, [("gold.sales.fresh", true)]);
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
            table("gold.sales.fresh", &["erp"]),
            table("gold.sales.later", &["erp"]),
            table("gold.sales.new", &["erp"]),
            table("gold.sales.plain", &[])
        ]
    );
    a_breach_reaches_the_published_tables(&found[0].0);
    the_lease_of_the_gold_is_seen(world, now);
}

/// The event of an incident that no webhook takes is told, and waits (MG-REQ-1124.5).
fn an_alert_that_is_not_sent_is_told(ports: &Ports<'_>) {
    let declared = json!({"alerts": {
        "webhook": { "secret": "none" },
    }});
    let alerts = Alerts::of_project(ports, Some(&declared));
    let brake = Incident::coded(AlertKind::EmergencyBrake, ports.env, Vec::new(), None);
    let findings = Findings {
        opened: brake.into_iter().collect(),
        resolved: Vec::new(),
        duration_ms: None,
    };
    let settings = operations(Path::new(ROOT));
    let told = alerts.record(ports, &settings, "b2", findings).unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
}

/// The scheduler sees the lease another command holds in what its environment published
/// (MG-REQ-0734).
fn the_lease_of_the_gold_is_seen(world: &World<'_, '_>, now: Timestamp) {
    assert!(world.live_lease(now).is_none());
    let (files, clock) = (world.ports.files, world.ports.clock);
    let published = CatalogStore::local(files, &world.root.join("mergus").join("published"));
    let taker = Taker {
        run_id: "b2".to_owned(),
        command: "run".to_owned(),
        host: "alpha".to_owned(),
        project: world.root.clone(),
        work: operations(&world.root).work,
        pid: 77,
    };
    let held = acquire(
        published,
        (files, &|_| false),
        clock,
        world.ports.env,
        taker,
    )
    .unwrap();
    let seen = world.live_lease(now).map(|lease| lease.run_id);
    assert_eq!(seen.as_deref(), Some("b2"));
    held.release().unwrap();
}

/// The breach of `table` affects it and what reads it, but `new`, which no manifest names;
/// without it in the manifest there is none (MG-REQ-0732.1).
fn a_breach_reaches_the_published_tables(table: &FreshTable) {
    let names = ["gold.sales.fresh", "gold.sales.later", "gold.sales.plain"].map(str::to_owned);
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
