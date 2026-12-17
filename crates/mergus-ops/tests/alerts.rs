//! Alerts: incidents opened and resolved at each check, grouped by root cause, and their
//! events posted to the webhook (MG-REQ-1124, MG-REQ-1125).

#[cfg(test)]
mod common;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use common::{FILES, RUN, clock, database, reopen, settings, strings, temp_root};
use mergus_contracts::generated::mergus_alert_v1::MergusAlert;
use mergus_ops::alerts::{
    AlertKind, AlertPorts, AlertSecret, AlertWarning, Check, Findings, Incident, Resolved,
    RunFacts, Webhook, check, kind_code, run_findings,
};
use mergus_ops::{JournalLines, LineKind, OpsStore};
use mergus_ports::{Clock, Connection, HttpRequest, HttpResponse, Network, PortError, SqlValue};
use mergus_security::{SecretString, sign};
use mergus_sim::SimRandom;
use serde_json::{Value, json};

/// A webhook receiver that answers with the responses queued, then `200`.
#[derive(Default)]
struct Receiver {
    answers: Mutex<VecDeque<Result<u16, PortError>>>,
    received: Mutex<Vec<HttpRequest>>,
}

#[cfg(test)]
impl Receiver {
    fn answering(answers: Vec<Result<u16, PortError>>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            received: Mutex::default(),
        }
    }

    /// The bodies received since the last call, parsed.
    fn take(&self) -> Vec<Value> {
        let requests: Vec<HttpRequest> = std::mem::take(&mut *self.received.lock().unwrap());
        requests
            .iter()
            .map(|request| serde_json::from_slice(&request.body).unwrap())
            .collect()
    }
}

#[cfg(test)]
impl Network for Receiver {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        self.received.lock().unwrap().push(request.clone());
        let status = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Ok(200))?;
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        Err(PortError::NotFound(host.to_owned()))
    }
}

const URL: &str = "https://hooks.example.com/mergus";
const KEY: &str = "signing-key";

fn webhook(url: &str, key: Option<&str>) -> Webhook {
    Webhook {
        url: AlertSecret::Resolved(SecretString::from(url)),
        signing_key: key.map(|key| AlertSecret::Resolved(SecretString::from(key))),
    }
}

/// The model graph: `silver.orders` reads `raw.orders`, `gold.revenue` reads it and
/// `gold.kpi` reads `gold.revenue`; `silver.customers` reads `raw.customers`.
fn graph() -> BTreeMap<String, Vec<String>> {
    [
        ("silver.orders", "raw.orders"),
        ("gold.revenue", "silver.orders"),
        ("gold.kpi", "gold.revenue"),
        ("silver.customers", "raw.customers"),
    ]
    .into_iter()
    .map(|(model, input)| (model.to_owned(), vec![input.to_owned()]))
    .collect()
}

fn owners() -> BTreeMap<String, String> {
    [("silver.orders".to_owned(), "sales-data".to_owned())].into()
}

fn title(code: &str) -> Option<String> {
    (code == "MG-0701").then(|| "A secret is missing".to_owned())
}

/// The journal of a run: `steps` (model, succeeded), `quality` rows (model, test, kind,
/// status) and the code of its error.
fn journal(
    steps: &[(&str, bool)],
    quality: &[(&str, &str, &str, &str)],
    error: Option<&str>,
) -> JournalLines {
    let mut lines = Vec::new();
    for (model, ok) in steps {
        let status = if *ok { "succeeded" } else { "failed" };
        lines.push((
            LineKind::Event,
            json!({"type": "step_finished", "run_id": RUN, "model": model, "status": status}),
        ));
    }
    if let Some(code) = error {
        lines.push((
            LineKind::Event,
            json!({"type": "diagnostic", "run_id": RUN, "severity": "error", "code": code}),
        ));
    }
    for (model, test, kind, status) in quality {
        lines.push((
            LineKind::Quality,
            json!({"run_id": RUN, "model": model, "test": test, "kind": kind, "status": status}),
        ));
    }
    JournalLines {
        path: "journal".to_owned(),
        run_id: RUN.to_owned(),
        lines,
    }
}

fn findings(lines: &JournalLines, exit_code: u8, duration_ms: i64) -> Findings {
    let (inputs, owners) = (graph(), owners());
    let facts = RunFacts {
        exit_code,
        duration_ms,
        inputs: &inputs,
        owners: &owners,
        title: &title,
    };
    run_findings(lines, &facts)
}

#[cfg(test)]
/// Runs one check of `prod` with `findings` on the ops database of `root`.
fn run_check(
    root: &std::path::Path,
    ports: (&dyn Network, &dyn Clock, &SimRandom),
    environment: &str,
    findings: Findings,
    webhook: Option<&Webhook>,
) -> Vec<AlertWarning> {
    let database = database(root);
    let alert_ports = AlertPorts {
        database: &database,
        files: &FILES,
        network: ports.0,
        clock: ports.1,
        random: ports.2,
    };
    let checked = Check {
        project: "shop",
        environment,
        run_id: RUN,
        findings,
        webhook,
    };
    check(alert_ports, &settings(root), &checked).unwrap()
}

#[cfg(test)]
/// Seeds `ops.runs` with succeeded runs of `prod` lasting `durations`.
fn history(store: &mut OpsStore, durations: &[i64]) {
    for (index, duration) in durations.iter().enumerate() {
        let sql = "INSERT INTO runs (run_id, command, environment, started_at, duration_ms, \
                   status) VALUES (?, 'run', 'prod', CAST(? AS TIMESTAMP), ?, 'succeeded')";
        let params = [
            SqlValue::Text(format!("{index:032x}")),
            SqlValue::Text(format!("2026-11-0{}T00:00:00.000Z", index + 1)),
            SqlValue::Integer(*duration),
        ];
        store.connection().execute(sql, &params).unwrap();
    }
}

#[cfg(test)]
fn kinds(sent: &[Value]) -> Vec<(String, String)> {
    let mut kinds: Vec<(String, String)> = sent
        .iter()
        .map(|alert| {
            (
                alert["kind"].as_str().unwrap().to_owned(),
                alert["event"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    kinds.sort();
    kinds
}

fn pair(kind: &str, event: &str) -> (String, String) {
    (kind.to_owned(), event.to_owned())
}

#[test]
fn mg_req_1124_alert_types_sent_by_webhook() {
    let root = temp_root("alerts-sent");
    history(&mut reopen(&root), &[1_000, 1_200, 1_100]);
    let (receiver, clock, random) = (Receiver::default(), clock(), SimRandom::new(7));
    let ports = (&receiver as &dyn Network, &clock as &dyn Clock, &random);
    let hook = webhook(URL, Some(KEY));

    // A failed run that lasted more than twice the median of the last succeeded runs.
    let failed = journal(&[("silver.orders", false)], &[], Some("MG-0701"));
    let warnings = run_check(
        &root,
        ports,
        "prod",
        findings(&failed, 1, 5_000),
        Some(&hook),
    );
    assert_eq!(warnings, []);
    let requests = receiver.received.lock().unwrap().clone();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, URL);
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        };
        assert_eq!(header("Content-Type").as_deref(), Some("application/json"));
        let signature = sign(&SecretString::from(KEY), &request.body);
        assert_eq!(header("X-Mergus-Signature"), Some(signature));
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        // The canonical JSON of a valid `mergus_alert` document, with no secret.
        let alert: MergusAlert = serde_json::from_value(body.clone()).unwrap();
        mergus_contracts::validate(&alert).unwrap();
        assert_eq!(
            mergus_contracts::canonical_json(&body).as_bytes(),
            request.body
        );
        assert!(!String::from_utf8_lossy(&request.body).contains(KEY));
    }
    let sent = receiver.take();
    assert_eq!(
        kinds(&sent),
        [
            pair("abnormal_duration", "opened"),
            pair("run_failed", "opened")
        ]
    );
    let run_failed = sent
        .iter()
        .find(|alert| alert["kind"] == "run_failed")
        .unwrap();
    assert_eq!(run_failed["code"], "MG-0701");
    assert_eq!(run_failed["cause"], "A secret is missing");
    assert_eq!(run_failed["project"], "shop");
    assert_eq!(run_failed["environment"], "prod");
    assert_eq!(run_failed["run_id"], RUN);
    assert!(run_failed.get("resolved_at").is_none());
    let duration = sent
        .iter()
        .find(|alert| alert["kind"] == "abnormal_duration")
        .unwrap();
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
    let mut store = reopen(&root);
    assert_eq!(
        strings(
            &mut store,
            "SELECT DISTINCT recipients || ' ' || environment FROM alerts"
        ),
        ["[\"webhook\"] prod"]
    );
    assert_eq!(
        strings(
            &mut store,
            "SELECT DISTINCT environment || ' ' || state FROM incidents"
        ),
        ["prod open"]
    );
    drop(store);

    // A blocked run: its blocking test and its volume monitor open, its model that succeeded
    // and its usual duration resolve.
    clock.advance(Duration::from_secs(60));
    let blocked = journal(
        &[("silver.orders", true), ("gold.revenue", true)],
        &[
            ("gold.revenue", "not_null_id", "test", "failed"),
            ("silver.orders", "volume", "monitor", "warned"),
        ],
        Some("MG-0804"),
    );
    run_check(
        &root,
        ports,
        "prod",
        findings(&blocked, 2, 1_000),
        Some(&hook),
    );
    let sent = receiver.take();
    assert_eq!(
        kinds(&sent),
        [
            pair("abnormal_duration", "resolved"),
            pair("quality_blocked", "opened"),
            pair("run_failed", "resolved"),
            pair("volume_anomaly", "opened"),
        ]
    );
    let quality = sent
        .iter()
        .find(|alert| alert["kind"] == "quality_blocked")
        .unwrap();
    assert_eq!(quality["code"], "MG-0804");
    assert_eq!(quality["cause"], "test not_null_id failed");
    let volume = sent
        .iter()
        .find(|alert| alert["kind"] == "volume_anomaly")
        .unwrap();
    assert_eq!(volume["code"], "MG-1106");
    assert_eq!(
        volume["root"],
        json!({"kind": "table", "name": "silver.orders"})
    );
    assert_eq!(volume["owner"], "sales-data");
    let resolved = sent
        .iter()
        .find(|alert| alert["kind"] == "run_failed")
        .unwrap();
    assert_eq!(resolved["resolved_at"], "2026-11-22T23:16:14.000Z");
    assert_eq!(resolved["opened_at"], "2026-11-22T23:15:14.000Z");

    // Exit codes 0, 4 and 7 never alert by themselves.
    for code in [0, 4, 7] {
        let found = findings(&failed, code, 1_000);
        assert!(found.opened.is_empty(), "exit {code}");
    }
}

#[test]
fn mg_req_1124_failed_sends_wait_for_a_later_check() {
    let root = temp_root("alerts-failed");
    let (clock, random) = (clock(), SimRandom::new(3));
    let failed = journal(&[("silver.orders", false)], &[], Some("MG-0701"));
    let check_with = |receiver: &Receiver, hook: Option<&Webhook>| {
        let ports = (receiver as &dyn Network, &clock as &dyn Clock, &random);
        run_check(&root, ports, "prod", findings(&failed, 1, 10), hook)
    };
    let warning = |reason: &str, host: Option<&str>| AlertWarning {
        reason: reason.to_owned(),
        host: host.map(str::to_owned),
    };
    let host = Some("hooks.example.com");

    // A 5xx status is tried twice again, after 1 and 2 seconds.
    let receiver = Receiver::answering(vec![Ok(503), Ok(503), Ok(503)]);
    let before = clock.monotonic().elapsed();
    let warnings = check_with(&receiver, Some(&webhook(URL, None)));
    assert_eq!(warnings, [warning("status 503", host)]);
    assert_eq!(warnings[0].code(), "MG-1104");
    assert_eq!(
        warnings[0].message(),
        "an alert could not be sent to `hooks.example.com`: status 503"
    );
    assert_eq!(receiver.take().len(), 3);
    assert_eq!(clock.monotonic().elapsed() - before, Duration::from_secs(3));

    // A timeout, then a connection error: tried again; a redirect is not.
    let timed_out = PortError::TimedOut {
        program: "hooks.example.com".to_owned(),
        after: Duration::from_secs(10),
    };
    let lost = PortError::Failed("refused".to_owned());
    let receiver = Receiver::answering(vec![Err(lost.clone()), Err(lost), Err(timed_out)]);
    assert_eq!(
        check_with(&receiver, Some(&webhook(URL, None))),
        [warning("timeout", host)]
    );
    let receiver = Receiver::answering(vec![Ok(302)]);
    assert_eq!(
        check_with(&receiver, Some(&webhook(URL, None))),
        [warning("redirect", host)]
    );
    assert_eq!(receiver.take().len(), 1);
    let receiver = Receiver::answering(vec![Ok(404)]);
    assert_eq!(
        check_with(&receiver, Some(&webhook(URL, None))),
        [warning("status 404", host)]
    );

    // Nothing is sent, never unsigned, without both secrets or to a URL that is not HTTPS.
    let receiver = Receiver::default();
    let unresolved = Webhook {
        url: AlertSecret::Resolved(SecretString::from(URL)),
        signing_key: Some(AlertSecret::Unresolved),
    };
    assert_eq!(
        check_with(&receiver, Some(&unresolved)),
        [warning("secret not resolved", None)]
    );
    let plain = webhook("http://hooks.example.com/mergus", None);
    assert_eq!(
        check_with(&receiver, Some(&plain)),
        [warning("not https", host)]
    );
    assert_eq!(receiver.take().len(), 0);

    // Without `[alerts]`, the incident is recorded and sent nowhere; the event still waits.
    assert_eq!(check_with(&receiver, None), []);
    assert_eq!(receiver.take().len(), 0);
    assert_eq!(
        strings(&mut reopen(&root), "SELECT recipients FROM alerts"),
        ["[]"]
    );

    // The next check sends it, once.
    assert_eq!(check_with(&receiver, Some(&webhook(URL, None))), []);
    assert_eq!(kinds(&receiver.take()), [pair("run_failed", "opened")]);
    assert_eq!(check_with(&receiver, Some(&webhook(URL, None))), []);
    assert_eq!(receiver.take().len(), 0);

    // An event older than 24 hours is not sent.
    let root = temp_root("alerts-old");
    let receiver = Receiver::default();
    let ports = (&receiver as &dyn Network, &clock as &dyn Clock, &random);
    run_check(&root, ports, "prod", findings(&failed, 1, 10), None);
    clock.advance(Duration::from_secs(24 * 3_600));
    run_check(
        &root,
        ports,
        "prod",
        Findings::default(),
        Some(&webhook(URL, None)),
    );
    assert_eq!(receiver.take().len(), 0);
}

#[test]
fn mg_req_1124_dev_environments_record_and_send_nothing() {
    let root = temp_root("alerts-dev");
    let (receiver, clock, random) = (Receiver::default(), clock(), SimRandom::new(5));
    let ports = (&receiver as &dyn Network, &clock as &dyn Clock, &random);
    let failed = journal(&[("silver.orders", false)], &[], Some("MG-0701"));
    for environment in ["dev", "dev-ana"] {
        let found = findings(&failed, 1, 10);
        run_check(&root, ports, environment, found, Some(&webhook(URL, None)));
    }
    assert_eq!(receiver.take().len(), 0);
    let found = findings(&failed, 1, 10);
    run_check(&root, ports, "develop", found, None);
    let mut store = OpsStore::open(&database(&root), &FILES, &settings(&root)).unwrap();
    assert_eq!(
        strings(&mut store, "SELECT environment FROM incidents"),
        ["develop"]
    );
}

#[test]
fn mg_req_1125_alerts_grouped_by_root_cause() {
    let root = temp_root("alerts-grouped");
    let (receiver, clock, random) = (Receiver::default(), clock(), SimRandom::new(11));
    let ports = (&receiver as &dyn Network, &clock as &dyn Clock, &random);
    let hook = webhook(URL, None);

    // `gold.revenue` failed because `silver.orders` did: one incident, at the first failing
    // point, with every table downstream of it the run did not publish.
    let failed = journal(
        &[
            ("silver.orders", false),
            ("gold.revenue", false),
            ("silver.customers", false),
        ],
        &[],
        Some("MG-0701"),
    );
    run_check(&root, ports, "prod", findings(&failed, 1, 10), Some(&hook));
    let sent = receiver.take();
    let mut roots: Vec<(Value, Value, Option<Value>)> = sent
        .iter()
        .map(|alert| {
            (
                alert["root"].clone(),
                alert["affected_tables"].clone(),
                alert.get("owner").cloned(),
            )
        })
        .collect();
    roots.sort_by_key(|root| root.0.to_string());
    assert_eq!(
        roots,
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
    let mut store = reopen(&root);
    let ids = strings(
        &mut store,
        "SELECT incident_id FROM incidents ORDER BY incident_id",
    );
    assert_eq!(ids.len(), 2);
    assert!(ids.iter().all(|id| {
        id.len() == 32
            && id
                .chars()
                .all(|char| char.is_ascii_hexdigit() && !char.is_ascii_uppercase())
    }));
    assert_eq!(
        strings(&mut store, "SELECT alert_id FROM alerts ORDER BY alert_id"),
        ids
    );
    assert_eq!(
        strings(
            &mut store,
            "SELECT coalesce(owner, 'NULL') FROM incidents ORDER BY owner"
        ),
        ["sales-data", "NULL"]
    );
    assert_eq!(
        strings(
            &mut store,
            "SELECT model || ' ' || message FROM alerts ORDER BY model"
        ),
        [
            "silver.customers A secret is missing",
            "silver.orders A secret is missing"
        ]
    );
    drop(store);

    // The same failure again changes nothing and sends nothing.
    clock.advance(Duration::from_secs(60));
    run_check(&root, ports, "prod", findings(&failed, 1, 10), Some(&hook));
    assert_eq!(receiver.take().len(), 0);
    assert_eq!(
        strings(&mut reopen(&root), "SELECT count(*) FROM incidents"),
        ["2"]
    );

    // A later run in which the root models succeed resolves both.
    clock.advance(Duration::from_secs(60));
    let passed = journal(
        &[
            ("silver.orders", true),
            ("gold.revenue", true),
            ("silver.customers", true),
        ],
        &[],
        None,
    );
    run_check(&root, ports, "prod", findings(&passed, 0, 10), Some(&hook));
    let sent = receiver.take();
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
        strings(&mut reopen(&root), "SELECT DISTINCT state FROM incidents"),
        ["resolved"]
    );
}

#[test]
fn mg_req_1125_table_and_schedule_roots() {
    // The freshness breach (MG-1105) and the emergency brake (MG-1108) are opened by the
    // scheduler's checks; their incidents go through the same API.
    let root = temp_root("alerts-coded");
    let (receiver, clock, random) = (Receiver::default(), clock(), SimRandom::new(13));
    let ports = (&receiver as &dyn Network, &clock as &dyn Clock, &random);
    let hook = webhook(URL, None);
    let breach = Incident::coded(
        AlertKind::FreshnessBreach,
        "gold.revenue",
        vec![
            "gold.revenue".to_owned(),
            "gold.kpi".to_owned(),
            "gold.kpi".to_owned(),
        ],
        None,
    )
    .unwrap();
    assert_eq!(breach.affected_tables, ["gold.kpi", "gold.revenue"]);
    let brake = Incident::coded(AlertKind::EmergencyBrake, "prod", Vec::new(), None).unwrap();
    assert_eq!(brake.model(), None);
    assert_eq!(
        Incident::coded(AlertKind::RunFailed, "x", Vec::new(), None),
        None
    );
    let found = Findings {
        opened: vec![breach, brake],
        ..Findings::default()
    };
    run_check(&root, ports, "prod", found, Some(&hook));
    let mut sent = receiver.take();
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
    assert_eq!(
        kind_code(AlertKind::VolumeAnomaly),
        Some(("MG-1106", "A volume monitor warned"))
    );
    // `schedule resume` resolves the brake.
    clock.advance(Duration::from_secs(1));
    let resume = Findings {
        resolved: vec![Resolved {
            kind: AlertKind::EmergencyBrake,
            model: None,
        }],
        ..Findings::default()
    };
    run_check(&root, ports, "prod", resume, Some(&hook));
    assert_eq!(
        kinds(&receiver.take()),
        [pair("emergency_brake", "resolved")]
    );
}
