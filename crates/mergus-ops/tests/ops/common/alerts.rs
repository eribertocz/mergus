//! Helpers of the alert tests: a webhook receiver, a model graph, run journals and a bench
//! that runs checks on real operations.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mergus_ops::alerts::{
    AlertPorts, AlertSecret, AlertWarning, Check, Findings, RunFacts, Webhook, check, run_findings,
};
use mergus_ops::{JournalLines, LineKind, OpsStore};
use mergus_ports::{
    Connection, HttpRequest, HttpResponse, Network, Operation, Place, PortError, PortName, SqlText,
    SqlValue, sql,
};
use mergus_security::SecretString;
use mergus_sim::{SimClock, SimRandom};
use serde_json::{Value, json};

use super::{FILES, RUN, clock, database, reopen, settings, strings, temp_root};

/// The webhook's URL.
pub const URL: &str = "https://hooks.example.com/mergus";

/// The signing key.
pub const KEY: &str = "signing-key";

/// The host of [`URL`].
pub const HOST: Option<&str> = Some("hooks.example.com");

/// A webhook receiver that answers with the responses queued, then `200`. An attempt that
/// times out takes the whole time it was given, on `clock`.
pub struct Receiver {
    clock: Arc<SimClock>,
    answers: Mutex<VecDeque<Result<u16, PortError>>>,
    received: Mutex<Vec<HttpRequest>>,
    /// The time each attempt was given.
    pub timeouts: Mutex<Vec<Duration>>,
}

impl Network for Receiver {
    fn http(&self, request: &HttpRequest) -> Result<HttpResponse, PortError> {
        self.http_within(request, Duration::from_secs(30))
    }

    fn http_within(
        &self,
        request: &HttpRequest,
        timeout: Duration,
    ) -> Result<HttpResponse, PortError> {
        self.timeouts.lock().unwrap().push(timeout);
        self.received.lock().unwrap().push(request.clone());
        let answer = self.answers.lock().unwrap().pop_front();
        if let Some(Err(PortError::TimedOut { .. })) = answer {
            self.clock.advance(timeout);
        }
        let status = answer.unwrap_or(Ok(200))?;
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        })
    }

    fn tcp_connect(&self, host: &str, _: u16) -> Result<Box<dyn Connection>, PortError> {
        let place = Place::new(PortName::Network, Operation::ConnectTo, host);
        Err(PortError::Unreachable(place.because("no network")))
    }
}

/// The webhook at `url`, signed with `key` when one is given.
pub fn webhook(url: &str, key: Option<&str>) -> Webhook {
    Webhook {
        url: AlertSecret::Resolved(SecretString::from(url)),
        signing_key: key.map(|key| AlertSecret::Resolved(SecretString::from(key))),
    }
}

/// The warning `MG-1104` of `reason` on `host`.
pub fn warning(reason: &str, host: Option<&str>) -> AlertWarning {
    AlertWarning {
        reason: reason.to_owned(),
        host: host.map(str::to_owned),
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

/// The journal of a run: `steps` (model, succeeded), `quality` rows (model, test, kind,
/// status) and the code of its error.
pub fn journal(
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
    super::journal_of(RUN, &lines)
}

/// The journal of a run in which `silver.orders` failed with `MG-0701`.
pub fn failed_run() -> JournalLines {
    journal(&[("silver.orders", false)], &[], Some("MG-0701"))
}

/// The findings of the run of `lines`, which exits with `exit_code` after `duration_ms`.
pub fn findings(lines: &JournalLines, exit_code: u8, duration_ms: i64) -> Findings {
    findings_retried(lines, exit_code, 0, duration_ms)
}

/// The findings of the run of `lines`, which exits with `exit_code` after `duration_ms`, with
/// `retries_left` retries after it (MG-REQ-0736.2).
pub fn findings_retried(
    lines: &JournalLines,
    exit_code: u8,
    retries_left: u64,
    duration_ms: i64,
) -> Findings {
    let inputs = graph();
    let owners = [("silver.orders".to_owned(), "sales-data".to_owned())].into();
    let title = |code: &str| (code == "MG-0701").then(|| "A secret is missing".to_owned());
    let facts = RunFacts {
        missing: &BTreeMap::new(),
        now: mergus_ports::Clock::now(&clock()),
        exit_code,
        retries_left,
        duration_ms,
        inputs: &inputs,
        owners: &owners,
        title: &title,
    };
    run_findings(lines, &facts)
}

/// The kind and event of each alert of `sent`, sorted.
pub fn kinds(sent: &[Value]) -> Vec<(String, String)> {
    let mut kinds: Vec<(String, String)> = sent
        .iter()
        .map(|alert| {
            let text = |key: &str| alert[key].as_str().unwrap().to_owned();
            (text("kind"), text("event"))
        })
        .collect();
    kinds.sort();
    kinds
}

/// A kind and an event, as [`kinds`] lists them.
pub fn pair(kind: &str, event: &str) -> (String, String) {
    (kind.to_owned(), event.to_owned())
}

/// The alert of `kind` in `sent`.
pub fn of_kind<'a>(sent: &'a [Value], kind: &str) -> &'a Value {
    sent.iter().find(|alert| alert["kind"] == kind).unwrap()
}

/// Operations, a receiver, a clock and random numbers for the checks of one test.
pub struct Bench {
    pub root: PathBuf,
    pub receiver: Receiver,
    pub clock: Arc<SimClock>,
    pub random: SimRandom,
}

impl Bench {
    /// A bench in a new directory named after `name`, drawing ids from `seed`.
    pub fn new(name: &str, seed: u64) -> Self {
        let clock = Arc::new(clock());
        Self {
            root: temp_root(name),
            receiver: Receiver {
                clock: Arc::clone(&clock),
                answers: Mutex::default(),
                received: Mutex::default(),
                timeouts: Mutex::default(),
            },
            clock,
            random: SimRandom::new(seed),
        }
    }

    /// Makes the receiver answer the next requests with `answers`.
    pub fn answer(&self, answers: Vec<Result<u16, PortError>>) {
        self.receiver.answers.lock().unwrap().extend(answers);
    }

    /// Runs one check of `environment` with `findings` and `webhook`.
    pub fn check(
        &self,
        environment: &str,
        findings: Findings,
        webhook: Option<&Webhook>,
    ) -> Vec<AlertWarning> {
        let database = database();
        let ports = AlertPorts {
            database: &database,
            files: &FILES,
            network: &self.receiver,
            clock: &*self.clock,
            random: &self.random,
        };
        let checked = Check {
            project: "shop",
            environment,
            run_id: RUN,
            findings,
            webhook,
        };
        check(ports, &settings(&self.root), &checked).unwrap()
    }

    /// The requests received since the last call.
    pub fn requests(&self) -> Vec<HttpRequest> {
        std::mem::take(&mut *self.receiver.received.lock().unwrap())
    }

    /// The bodies received since the last call, parsed.
    pub fn sent(&self) -> Vec<Value> {
        self.requests()
            .iter()
            .map(|request| serde_json::from_slice(&request.body).unwrap())
            .collect()
    }

    /// Every value of the first column of `sql` on operations, as text.
    pub fn rows(&self, sql: &SqlText) -> Vec<String> {
        strings(&mut reopen(&self.root), sql)
    }

    /// Seeds `runs` with succeeded runs of `prod` lasting `durations`.
    pub fn history(&self, durations: &[i64]) {
        let mut store: OpsStore = reopen(&self.root);
        for (index, duration) in durations.iter().enumerate() {
            let sql = sql!(
                "INSERT INTO {into} (run_id, command, environment, started_at, duration_ms, \
                       status) VALUES (?, 'run', 'prod', CAST(? AS TIMESTAMP), ?, 'succeeded')",
                into = super::table("runs")
            );
            let params = [
                SqlValue::Text(format!("{index:032x}")),
                SqlValue::Text(format!("2026-11-0{}T00:00:00.000Z", index + 1)),
                SqlValue::Integer(*duration),
            ];
            store.execute(&sql, &params).unwrap();
        }
    }
}
