//! MG-REQ-0731 and MG-REQ-0732: the age of a gold table, when it is due and when it is in
//! breach.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{ReadPorts, read_project};
use mergus_ops::FreshnessFacts;
use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem, Timestamp};
use mergus_publish::{
    FreshTable, breach_findings, fresh_tables, fresh_without_raw, in_breach, judge,
};
use mergus_sim::SimFileSystem;

use crate::stage6::fixture::entry;

const HOUR: i128 = 3_600_000_000_000;
const T: i128 = 1_800_000_000_000_000_000;

// size: one project, a file a line
#[cfg(test)]
fn project() -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in [
        ("code/project.toml", "name = \"sales\"\n"),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nmode = \"copy\"\nconnection = { secret = \"erp\" }\n[tables.orders]\nincremental = \"at\"\n[tables.items]\n",
        ),
        (
            "code/sources/crm.toml",
            "kind = \"database\"\nmode = \"connect\"\nengine = \"postgresql\"\nconnection = { secret = \"crm\" }\n[tables.leads]\n",
        ),
        (
            "code/sources/orders.model.yaml",
            "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/stg_orders.model.yaml",
            "pauta: 1\nname: intermediate.stg_orders\ninputs: {raw_orders: raw.orders}\n\
             code: {duckdb: stg_orders.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/stg_orders.sql", "SELECT * FROM raw_orders"),
        (
            "code/sources/items.model.yaml",
            "pauta: 1\nname: raw.items\nexternal: true\ncolumns: {id: int64}\n",
        ),
        (
            "code/models/stg_items.model.yaml",
            "pauta: 1\nname: intermediate.stg_items\ninputs: {items: raw.items}\n\
             code: {duckdb: stg_items.sql}\ncolumns: {id: int64}\n",
        ),
        ("code/models/stg_items.sql", "SELECT * FROM items"),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\n\
             inputs: {stg_items: intermediate.stg_items, stg_orders: intermediate.stg_orders}\n\
             code: {duckdb: orders.sql}\ncolumns: {id: int64}\nowner: ana\n",
        ),
        (
            "code/models/gold/sales/orders.sql",
            "SELECT o.* FROM stg_orders o JOIN stg_items i ON true",
        ),
        (
            "code/models/gold/sales/totals.model.yaml",
            "pauta: 1\nname: gold.sales.totals\ninputs: {orders: gold.sales.orders}\n\
             code: {duckdb: totals.sql}\ncolumns: {\"n\": int64}\n",
        ),
        (
            "code/models/gold/sales/totals.sql",
            "SELECT count(*) AS n FROM orders",
        ),
        (
            "code/models/gold/sales/calendar.model.yaml",
            "pauta: 1\nname: gold.sales.calendar\ncode: {duckdb: calendar.sql}\n\
             columns: {day: int32}\n",
        ),
        ("code/models/gold/sales/calendar.sql", "SELECT 1 AS day"),
        (
            "code/models/gold/sales/mergus.toml",
            "[orders]\nfresh = \"6 hours\"\n[calendar]\nfresh = \"1 day\"\n",
        ),
    ] {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

#[cfg(test)]
fn at(hours: i128) -> Timestamp {
    Timestamp::from_unix_nanos(T + hours * HOUR)
}

#[cfg(test)]
fn checked(pairs: &[(&str, i128)]) -> FreshnessFacts {
    FreshnessFacts {
        last_checked: pairs
            .iter()
            .map(|(table, hours)| (("erp".to_owned(), (*table).to_owned()), at(*hours)))
            .collect::<BTreeMap<_, _>>(),
        expected: None,
    }
}

// size: each case of MG-REQ-0731.1 to .3 on one project, in order
#[test]
fn mg_req_0731_fresh_runs_only_with_new_data() {
    let files = project();
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new("/p")).unwrap();
    let tables = fresh_tables(&read);
    let names: Vec<&str> = tables.iter().map(|table| table.model.as_str()).collect();
    assert_eq!(names, ["gold.sales.calendar", "gold.sales.orders"]);
    let orders = &tables[1];
    assert_eq!(orders.table, "gold.sales.orders");
    assert_eq!(orders.fresh, Duration::from_secs(6 * 3600));
    assert_eq!(orders.owner.as_deref(), Some("ana"));
    let raw: Vec<_> = orders.raw.iter().map(|(s, t)| format!("{s}.{t}")).collect();
    assert_eq!(raw, ["erp.items", "erp.orders"]);
    assert_eq!(
        orders.downstream().iter().collect::<Vec<_>>(),
        ["gold.sales.totals"]
    );
    // MG-REQ-0731.3: `calendar` reads no raw table: never due, never in breach, MG-0718.
    assert!(tables[0].raw.is_empty());
    let calendar = judge(&tables[0], &FreshnessFacts::default(), at(100));
    assert!(!calendar.due && !calendar.breach && calendar.due_at.is_none());
    assert_eq!(
        fresh_without_raw(&read),
        [(
            "gold.sales.calendar".to_owned(),
            "code/models/gold/sales/calendar.sql".to_owned()
        )]
    );
    // MG-REQ-0731.2: a raw table never checked makes it due at once.
    let never = judge(orders, &checked(&[("orders", 0)]), at(1));
    assert!(never.due && !never.breach);
    assert_eq!(never.age, None);
    // The age is from the oldest check; due at fresh minus a tenth of fresh.
    let facts = checked(&[("orders", 0), ("items", 1)]);
    let early = judge(orders, &facts, at(5));
    assert_eq!(early.checked_at, Some(at(0)));
    assert_eq!(early.age, Some(Duration::from_secs(5 * 3600)));
    assert_eq!(
        early.due_at,
        Some(Timestamp::from_unix_nanos(
            T + 6 * HOUR - 36 * 60_000_000_000
        ))
    );
    assert!(!early.due);
    assert!(judge(orders, &facts, at(6)).due);
    // With at least 3 runs, the expected duration is their median.
    let measured = FreshnessFacts {
        expected: Some(Duration::from_secs(3600)),
        ..facts.clone()
    };
    assert_eq!(judge(orders, &measured, at(0)).due_at, Some(at(5)));
    // A new check that brought no rows still makes the data fresh: nothing is due.
    let rechecked = checked(&[("orders", 5), ("items", 5)]);
    assert!(!judge(orders, &rechecked, at(6)).due);
}

#[test]
fn mg_req_0732_freshness_breach_recorded() {
    let files = project();
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new("/p")).unwrap();
    let tables = fresh_tables(&read);
    let orders = &tables[1];
    let facts = checked(&[("orders", 0), ("items", 0)]);
    assert!(!judge(orders, &facts, at(6)).breach);
    let after = Timestamp::from_unix_nanos(T + 6 * HOUR + 1);
    let late = judge(orders, &facts, after);
    assert!(late.breach && late.due);

    // `calendar` has no age: it is in neither.
    let names = |tables: Vec<&FreshTable>| -> Vec<String> {
        tables.iter().map(|table| table.model.clone()).collect()
    };
    let judged = |at| {
        let (breached, fresh) = in_breach(&tables, &facts, at);
        (names(breached), names(fresh))
    };
    let orders = "gold.sales.orders".to_owned();
    assert_eq!(judged(at(6)), (vec![], vec![orders.clone()]));
    assert_eq!(judged(after), (vec![orders], vec![]));
}

/// A manifest of the tables `names`.
#[cfg(test)]
fn published_with(names: &[&str]) -> MergusManifest {
    let document = serde_json::json!({ "origin": "ducklake:prod", "snapshot": "1" });
    let tables: Vec<_> = names.iter().map(|name| entry(name)).collect();
    serde_json::from_value(serde_json::json!({
        "contract": "mergus_manifest",
        "contract_version": 1,
        "manifest_id": "0190",
        "environment": "prod",
        "previous_manifest_id": null,
        "schema_document_id": document,
        "state_document_id": document,
        "published_at": "2026-11-29T12:00:00.000Z",
        "readable_until": "2026-12-06T12:00:00.000Z",
        "catalogs": [],
        "tables": tables,
        "run_id": "r",
        "mergus_version": "0.10.0",
        "previous_hash": null,
        "hash": "",
    }))
    .unwrap()
}

/// MG-REQ-1125.1: only what is published opens an incident, with the published tables that read it.
#[test]
fn mg_req_0732_a_breach_affects_the_published_tables_after_it() {
    let files = project();
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files: &files,
        parser: &parser,
        python: None,
        database: None,
    };
    let read = read_project(&ports, Path::new("/p")).unwrap();
    let tables = fresh_tables(&read);
    let (calendar, orders) = (&tables[0], &tables[1]);
    let affected = |published: &[&str]| {
        let manifest = published_with(published);
        let findings = breach_findings(&manifest, &[orders], &[calendar]);
        let resolved = findings.resolved.iter().map(|it| it.model.clone());
        assert_eq!(
            resolved.collect::<Vec<_>>(),
            [Some("gold.sales.calendar".to_owned())]
        );
        let opened = findings.opened.into_iter();
        opened
            .map(|incident| incident.affected_tables)
            .collect::<Vec<_>>()
    };
    let (own, after) = ("gold.sales.orders", "gold.sales.totals");
    assert_eq!(affected(&[after]), Vec::<Vec<String>>::new());
    assert_eq!(affected(&[own]), [[own]]);
    assert_eq!(affected(&[own, after]), [[own, after]]);
}
