//! Alerts sent by webhook: the kinds a run opens and resolves, and each event posted as a
//! signed `mergus_alert` document (MG-REQ-1124).

use std::time::Duration;

use crate::alerts::common::RUN;
use crate::alerts::common::alerts::{
    Bench, KEY, URL, failed_run, findings, findings_retried, journal, kinds, of_kind, pair, webhook,
};
use mergus_contracts::generated::mergus_alert_v1::MergusAlert;
use mergus_ops::alerts::{AlertKind, Findings, Incident, Resolved};
use mergus_ports::{HttpRequest, sql};
use mergus_security::{SecretString, sign};
use serde_json::{Value, json};

#[cfg(test)]
/// The value of the header `name` of `request`.
fn header(request: &HttpRequest, name: &str) -> Option<String> {
    request
        .headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.clone())
}

#[cfg(test)]
/// Checks that `request` posts the canonical JSON of a valid `mergus_alert` document, signed
/// with [`KEY`], with no secret in it.
fn signed_document(request: &HttpRequest) {
    assert_eq!(request.method, "POST");
    assert_eq!(request.url, URL);
    assert_eq!(
        header(request, "Content-Type").as_deref(),
        Some("application/json")
    );
    let signature = sign(&SecretString::from(KEY), &request.body);
    assert_eq!(header(request, "X-Mergus-Signature"), Some(signature));
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    let alert: MergusAlert = serde_json::from_value(body.clone()).unwrap();
    mergus_contracts::validate(&alert).unwrap();
    assert_eq!(
        mergus_contracts::canonical_json(&body).as_bytes(),
        request.body
    );
    assert!(!String::from_utf8_lossy(&request.body).contains(KEY));
}

#[cfg(test)]
/// A bench whose history makes 2200 ms the longest usual run, after a failed run of 5000 ms
/// whose two events were sent.
fn after_a_failed_slow_run(name: &str) -> Bench {
    let bench = Bench::new(name, 7);
    bench.history(&[1_000, 1_200, 1_100]);
    let hook = webhook(URL, Some(KEY));
    assert_eq!(
        bench.check("prod", findings(&failed_run(), 1, 5_000), Some(&hook)),
        []
    );
    bench
}

// size: each alert type is opened, kept and resolved in one history of checks
#[test]
fn mg_req_1124_alert_types_sent_by_webhook() {
    let bench = after_a_failed_slow_run("alerts-sent");
    let requests = bench.requests();
    assert_eq!(requests.len(), 2);
    requests.iter().for_each(signed_document);
    let sent: Vec<Value> = requests
        .iter()
        .map(|request| serde_json::from_slice(&request.body).unwrap())
        .collect();
    assert_eq!(
        kinds(&sent),
        [
            pair("abnormal_duration", "opened"),
            pair("run_failed", "opened")
        ]
    );
    let run_failed = of_kind(&sent, "run_failed");
    assert_eq!(run_failed["code"], "MG-0701");
    assert_eq!(run_failed["cause"], "A secret is missing");
    assert_eq!(run_failed["project"], "shop");
    assert_eq!(run_failed["environment"], "prod");
    assert_eq!(run_failed["run_id"], RUN);
    assert!(run_failed.get("resolved_at").is_none());
    let duration = of_kind(&sent, "abnormal_duration");
    assert_eq!(duration["code"], "MG-1107");
    assert_eq!(
        duration["cause"],
        "A run took more than twice its usual time"
    );
    assert_eq!(
        duration["root"],
        json!({"kind": "environment", "name": "prod"})
    );
    assert_eq!(duration["affected_tables"], json!([]));
    assert_eq!(
        bench.rows(&sql!(
            "SELECT DISTINCT recipients || ' ' || environment FROM alerts"
        )),
        ["[\"webhook\"] prod"]
    );
    assert_eq!(
        bench.rows(&sql!(
            "SELECT DISTINCT environment || ' ' || state FROM incidents"
        )),
        ["prod open"]
    );
    // MG-REQ-0732.1: a table in breach opens `freshness_breach`, rooted at the table and
    // affecting its downstream tables; the first check that finds it fresh resolves it.
    let hook = webhook(URL, Some(KEY));
    let breach = |opened: bool| Findings {
        opened: Incident::coded(
            AlertKind::FreshnessBreach,
            "gold.sales.orders",
            vec![
                "gold.sales.totals".to_owned(),
                "gold.sales.orders".to_owned(),
            ],
            Some("ana".to_owned()),
        )
        .into_iter()
        .filter(|_| opened)
        .collect(),
        resolved: (!opened)
            .then(|| Resolved {
                kind: AlertKind::FreshnessBreach,
                model: Some("gold.sales.orders".to_owned()),
            })
            .into_iter()
            .collect(),
        duration_ms: None,
    };
    bench.check("prod", breach(true), Some(&hook));
    // Found again while it lasts: one incident, nothing sent.
    bench.check("prod", breach(true), Some(&hook));
    let sent: Vec<Value> = bench
        .requests()
        .iter()
        .map(|request| serde_json::from_slice(&request.body).unwrap())
        .collect();
    assert_eq!(kinds(&sent), [pair("freshness_breach", "opened")]);
    let fresh = of_kind(&sent, "freshness_breach");
    assert_eq!(fresh["code"], "MG-1105");
    assert_eq!(fresh["cause"], "A table is older than its freshness target");
    assert_eq!(
        fresh["root"],
        json!({"kind": "table", "name": "gold.sales.orders"})
    );
    assert_eq!(
        fresh["affected_tables"],
        json!(["gold.sales.orders", "gold.sales.totals"])
    );
    assert_eq!(fresh["owner"], "ana");
    bench.clock.advance(Duration::from_secs(60));
    bench.check("prod", breach(false), Some(&hook));
    let sent: Vec<Value> = bench
        .requests()
        .iter()
        .map(|request| serde_json::from_slice(&request.body).unwrap())
        .collect();
    assert_eq!(kinds(&sent), [pair("freshness_breach", "resolved")]);
}

#[test]
fn mg_req_1124_blocked_run_opens_and_resolves() {
    // A blocked run: its blocking test and its volume monitor open; its model that
    // succeeded and its usual duration resolve.
    let bench = after_a_failed_slow_run("alerts-blocked");
    bench.requests();
    bench.clock.advance(Duration::from_secs(60));
    let blocked = journal(
        &[("silver.orders", true), ("gold.revenue", true)],
        &[
            ("gold.revenue", "not_null_id", "test", "failed"),
            ("silver.orders", "volume", "monitor", "warned"),
        ],
        Some("MG-0804"),
    );
    bench.check(
        "prod",
        findings(&blocked, 2, 1_000),
        Some(&webhook(URL, None)),
    );
    let sent = bench.sent();
    assert_eq!(
        kinds(&sent),
        [
            pair("abnormal_duration", "resolved"),
            pair("quality_blocked", "opened"),
            pair("run_failed", "resolved"),
            pair("volume_anomaly", "opened"),
        ]
    );
    let quality = of_kind(&sent, "quality_blocked");
    assert_eq!(quality["code"], "MG-0804");
    assert_eq!(quality["cause"], "test not_null_id failed");
    let volume = of_kind(&sent, "volume_anomaly");
    assert_eq!(volume["code"], "MG-1106");
    assert_eq!(
        volume["root"],
        json!({"kind": "table", "name": "silver.orders"})
    );
    assert_eq!(volume["owner"], "sales-data");
    let resolved = of_kind(&sent, "run_failed");
    assert_eq!(resolved["resolved_at"], "2026-11-22T23:16:14.000Z");
    assert_eq!(resolved["opened_at"], "2026-11-22T23:15:14.000Z");
}

#[test]
fn mg_req_1124_exit_codes_0_4_and_7_never_alert() {
    for code in [0, 4, 7] {
        let found = findings(&failed_run(), code, 1_000);
        assert!(found.opened.is_empty(), "exit {code}");
    }
    for code in [1, 3, 5, 6, 10, 19] {
        let found = findings(&failed_run(), code, 1_000);
        assert_eq!(found.opened.len(), 1, "exit {code}");
    }
    // MG-REQ-0736.2: an exit code 3 that a retry follows opens nothing; other codes still do.
    for retries_left in [1, 3] {
        let found = findings_retried(&failed_run(), 3, retries_left, 1_000);
        assert!(found.opened.is_empty(), "{retries_left} retries left");
        let found = findings_retried(&failed_run(), 1, retries_left, 1_000);
        assert_eq!(found.opened.len(), 1, "{retries_left} retries left");
    }
}

#[test]
fn mg_req_1124_dev_environments_record_and_send_nothing() {
    let bench = Bench::new("alerts-dev", 5);
    for environment in ["dev", "dev-ana"] {
        let found = findings(&failed_run(), 1, 10);
        bench.check(environment, found, Some(&webhook(URL, None)));
    }
    assert_eq!(bench.requests().len(), 0);
    bench.check("develop", findings(&failed_run(), 1, 10), None);
    assert_eq!(
        bench.rows(&sql!("SELECT environment FROM incidents")),
        ["develop"]
    );
}
