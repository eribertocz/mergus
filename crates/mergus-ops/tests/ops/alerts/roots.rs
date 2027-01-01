//! One incident per root cause: lineage walked up to the first failing point, repeats
//! grouped, the owner carried, and the incident resolved by a later run that passes
//! (MG-REQ-1125).

use mergus_ports::sql;
use std::time::Duration;

use crate::alerts::common::alerts::{Bench, URL, findings, journal, kinds, pair, webhook};
use crate::common::{RUN, journal_of};
use mergus_ops::alerts::{
    AlertKind, Findings, Incident, Lacking, Resolved, RunFacts, kind_code, run_findings,
};
use mergus_ops::{JournalLines, LineKind};
use mergus_ports::Timestamp;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[cfg(test)]
/// A run in which `silver.orders`, `gold.revenue` downstream of it, and `silver.customers`
/// failed, or all three succeeded.
fn three(ok: bool) -> JournalLines {
    let steps = [
        ("silver.orders", ok),
        ("gold.revenue", ok),
        ("silver.customers", ok),
    ];
    journal(&steps, &[], (!ok).then_some("MG-0701"))
}

#[cfg(test)]
/// The root, affected tables and owner of each alert of `sent`, sorted by root.
fn roots(sent: &[Value]) -> Vec<(Value, Value, Option<Value>)> {
    let mut roots: Vec<(Value, Value, Option<Value>)> = sent
        .iter()
        .map(|alert| {
            let root = alert["root"].clone();
            (
                root,
                alert["affected_tables"].clone(),
                alert.get("owner").cloned(),
            )
        })
        .collect();
    roots.sort_by_key(|root| root.0.to_string());
    roots
}

#[test]
fn mg_req_1125_alerts_grouped_by_root_cause() {
    // `gold.revenue` failed because `silver.orders` did: one incident, at the first failing
    // point, with every table downstream of it the run did not publish.
    let bench = Bench::new("alerts-grouped", 11);
    let hook = webhook(URL, None);
    bench.check("prod", findings(&three(false), 1, 10), Some(&hook));
    assert_eq!(
        roots(&bench.sent()),
        [
            (
                json!({"kind": "model", "name": "silver.customers"}),
                json!(["silver.customers"]),
                None,
            ),
            (
                json!({"kind": "model", "name": "silver.orders"}),
                json!(["gold.kpi", "gold.revenue", "silver.orders"]),
                Some(json!("sales-data")),
            ),
        ]
    );
    let ids = bench.rows(&sql!(
        "SELECT incident_id FROM incidents ORDER BY incident_id"
    ));
    assert_eq!(ids.len(), 2);
    let hex =
        |id: &String| id.len() == 32 && id.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
    assert!(ids.iter().all(hex));
    assert_eq!(
        bench.rows(&sql!("SELECT alert_id FROM alerts ORDER BY alert_id")),
        ids
    );
    assert_eq!(
        bench.rows(&sql!(
            "SELECT coalesce(owner, 'NULL') FROM incidents ORDER BY owner"
        )),
        ["sales-data", "NULL"]
    );
    assert_eq!(
        bench.rows(&sql!(
            "SELECT model || ' ' || message FROM alerts ORDER BY model"
        )),
        [
            "silver.customers A secret is missing",
            "silver.orders A secret is missing"
        ]
    );
}

#[test]
fn mg_req_1125_repeats_grouped_and_resolved_by_a_passing_run() {
    let bench = Bench::new("alerts-repeats", 11);
    let hook = webhook(URL, None);
    bench.check("prod", findings(&three(false), 1, 10), Some(&hook));
    bench.requests();
    // The same failure again changes nothing and sends nothing.
    bench.clock.advance(Duration::from_secs(60));
    bench.check("prod", findings(&three(false), 1, 10), Some(&hook));
    assert_eq!(bench.requests().len(), 0);
    assert_eq!(bench.rows(&sql!("SELECT count(*) FROM incidents")), ["2"]);
    // A later run in which the root models succeed resolves both.
    bench.clock.advance(Duration::from_secs(60));
    bench.check("prod", findings(&three(true), 0, 10), Some(&hook));
    let sent = bench.sent();
    assert_eq!(
        kinds(&sent),
        [
            pair("run_failed", "resolved"),
            pair("run_failed", "resolved")
        ]
    );
    assert!(
        sent.iter()
            .all(|alert| alert["resolved_at"] == "2026-11-22T23:17:14.000Z")
    );
    assert_eq!(
        bench.rows(&sql!("SELECT DISTINCT state FROM incidents")),
        ["resolved"]
    );
}

#[test]
fn mg_req_1125_table_and_schedule_roots() {
    // The freshness breach (MG-1105) and the emergency brake (MG-1108) are opened by the
    // scheduler's checks; their incidents go through the same API.
    let bench = Bench::new("alerts-coded", 13);
    let hook = webhook(URL, None);
    let affected = ["gold.revenue", "gold.kpi", "gold.kpi"]
        .map(str::to_owned)
        .to_vec();
    let breach = Incident::coded(AlertKind::FreshnessBreach, "gold.revenue", affected, None);
    let breach = breach.unwrap();
    assert_eq!(breach.affected_tables, ["gold.kpi", "gold.revenue"]);
    let brake = Incident::coded(AlertKind::EmergencyBrake, "prod", Vec::new(), None).unwrap();
    assert_eq!(brake.model(), None);
    let found = Findings {
        opened: vec![breach, brake],
        ..Findings::default()
    };
    bench.check("prod", found, Some(&hook));
    let mut sent = bench.sent();
    sent.sort_by_key(|alert| alert["code"].to_string());
    let summary: Vec<Value> = sent
        .iter()
        .map(|alert| json!([alert["code"], alert["cause"], alert["root"]]))
        .collect();
    assert_eq!(
        summary,
        [
            json!(["MG-1105", "A table is older than its freshness target",
                {"kind": "table", "name": "gold.revenue"}]),
            json!(["MG-1108", "The schedule paused after repeated failures",
                {"kind": "schedule", "name": "prod"}]),
        ]
    );
    // `schedule resume` resolves the brake.
    bench.clock.advance(Duration::from_secs(1));
    let resume = Findings {
        resolved: vec![Resolved {
            kind: AlertKind::EmergencyBrake,
            model: None,
        }],
        ..Findings::default()
    };
    bench.check("prod", resume, Some(&hook));
    assert_eq!(kinds(&bench.sent()), [pair("emergency_brake", "resolved")]);
}

#[test]
fn mg_req_1125_kinds_with_their_own_code() {
    assert_eq!(
        kind_code(AlertKind::VolumeAnomaly),
        Some(("MG-1106", "A volume monitor warned"))
    );
    assert_eq!(kind_code(AlertKind::RunFailed), None);
    assert_eq!(
        Incident::coded(AlertKind::RunFailed, "x", Vec::new(), None),
        None
    );
}

/// The `number`th day of 1970.
#[cfg(test)]
fn day(number: i128) -> Timestamp {
    Timestamp::from_unix_nanos((number - 1) * 86_400_000_000_000)
}

/// A run without a load of `orders` that ends well, or with one.
#[cfg(test)]
fn loads(loaded: bool) -> JournalLines {
    let status = if loaded { "succeeded" } else { "failed" };
    let load = json!({"run_id": RUN, "table_name": "Orders", "status": status});
    let failed =
        json!({"type": "diagnostic", "run_id": RUN, "severity": "error", "code": "MG-0701"});
    let mut lines = vec![(LineKind::Load, load)];
    if !loaded {
        lines.push((LineKind::Event, failed));
    }
    journal_of(RUN, &lines)
}

/// The incidents that the run of `lines` opens and resolves, which exits with `exit_code` and
/// lacks `missing`, in a project whose model reads `raw.Orders`.
#[cfg(test)]
fn lacking(lines: &JournalLines, exit_code: u8, missing: &BTreeMap<String, Lacking>) -> Findings {
    let inputs = [("silver.orders".to_owned(), vec!["raw.Orders".to_owned()])].into();
    run_findings(
        lines,
        &RunFacts {
            exit_code,
            retries_left: 0,
            now: day(16),
            missing,
            duration_ms: 10,
            inputs: &inputs,
            owners: &BTreeMap::new(),
            title: &|code| (code == "MG-0701").then(|| "A secret is missing".to_owned()),
        },
    )
}

/// The kind, root, code, affected tables and cause of each incident that `findings` open.
#[cfg(test)]
fn described(findings: &Findings) -> Vec<String> {
    let opened = findings.opened.iter().map(|incident| {
        let affected = incident.affected_tables.join(" ");
        format!(
            "{:?} {} {} [{affected}] {}",
            incident.kind, incident.root, incident.code, incident.cause
        )
    });
    opened.collect()
}

/// The alert of a table that raw lacks says its name, since when it fails, in days, and the date of
/// the data that the reports show; the next load of it resolves it.
#[test]
fn mg_req_0754_3_an_alert_says_since_when_a_table_fails() {
    let table = |shown, code: Option<&str>| Lacking {
        since: day(13),
        shown,
        code: code.map(str::to_owned),
    };
    let missing = [
        ("raw.orders".to_owned(), table(Some(day(12)), None)),
        ("raw.stock".to_owned(), table(None, Some("MG-0408"))),
    ];
    let missing = missing.into();
    let found = lacking(&loads(false), 6, &missing);
    assert_eq!(
        described(&found),
        [
            "RunFailed raw.Orders MG-0701 [raw.Orders silver.orders] A secret is missing; \
             raw.orders fails since 1970-01-13, 3 days; the reports show the data of 1970-01-12",
            "RunFailed raw.stock MG-0408 [raw.stock] MG-0408; raw.stock fails since 1970-01-13, \
             3 days; the reports have no data yet",
        ]
    );
    assert!(found.resolved.is_empty());
    assert!(lacking(&loads(false), 0, &missing).opened.is_empty());
    let found = lacking(&loads(true), 0, &BTreeMap::new());
    let resolved = Resolved {
        kind: AlertKind::RunFailed,
        model: Some("raw.Orders".to_owned()),
    };
    assert_eq!(found.resolved, [resolved]);
}
