//! What the end of a run opens and resolves, from its own journal and its plan's model graph
//! (MG-REQ-1124.2, MG-REQ-1124.7, MG-REQ-1125.1, MG-REQ-1125.3).

use std::collections::{BTreeMap, BTreeSet};

use mergus_ports::Timestamp;
use serde_json::Value;

use super::{AlertKind, Findings, Incident, Resolved};
use crate::journal::LineKind;
use crate::load::JournalLines;
use crate::time::day;

/// Why raw lacks a table, so that no model is computed (MG-REQ-0754.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lacking {
    /// Since when it fails.
    pub since: Timestamp,
    /// The date of the data that the reports show; `None` before the first complete raw.
    pub shown: Option<Timestamp>,
    /// The code of its last error, when it has one.
    pub code: Option<String>,
}

/// What a run's journal does not hold.
pub struct RunFacts<'a> {
    /// The run's exit code.
    pub exit_code: u8,
    /// The retries that follow the run, from `--retries-left` (MG-REQ-0736.2).
    pub retries_left: u64,
    /// The time of the check.
    pub now: Timestamp,
    /// How long the run lasted, in milliseconds.
    pub duration_ms: i64,
    /// The input tables of each model of the plan, by model.
    pub inputs: &'a BTreeMap<String, Vec<String>>,
    /// The declared `owner` of each model that has one (MG-REQ-1125.4).
    pub owners: &'a BTreeMap<String, String>,
    /// The tables that raw lacks, by their lowercase name (MG-REQ-0754.3).
    pub missing: &'a BTreeMap<String, Lacking>,
    /// The English catalog title of a code, `None` for a code the catalog lacks.
    pub title: &'a dyn Fn(&str) -> Option<String>,
}

/// Whether exit `code`, followed by `retries_left` retries, opens `run_failed`: 1, 3, 5, 6
/// or 10 to 19, except 3 when a retry follows (MG-REQ-1124.2, MG-REQ-0736.2).
fn fails(code: u8, retries_left: u64) -> bool {
    match code {
        3 => retries_left == 0,
        1 | 5 | 6 | 10..=19 => true,
        _ => false,
    }
}

/// The findings of the run of `lines`, whose journal does not hold `run_finished` yet, and
/// of `facts`:
///
/// - `run_failed` when it exits with 1, 3 with no retry left, 5, 6 or 10 to 19, and `quality_blocked` when it
///   exits with 2, rooted at each model that failed, or whose blocking test failed, with no
///   upstream model that did; the code is the run's error code, the cause its catalog title,
///   or `test <test> failed` for a blocking test;
/// - `run_failed` too for each table that raw lacks, with the code of its own error and a cause
///   that says since when it fails;
/// - `volume_anomaly` for each table whose `volume` monitor warned;
/// - the run's duration, for `abnormal_duration`.
///
/// It resolves `run_failed` and `quality_blocked` for each model that succeeded with no
/// blocking test failed, and for each table that was loaded, and `volume_anomaly` for each table whose monitor passed.
#[must_use]
pub fn run_findings(lines: &JournalLines, facts: &RunFacts<'_>) -> Findings {
    let run = Run::of(lines);
    let mut findings = Findings {
        duration_ms: Some(facts.duration_ms),
        ..Findings::default()
    };
    findings.opened.extend(failed_roots(&run, facts));
    findings.opened.extend(blocked_roots(&run, facts));
    findings.opened.extend(missing_tables(&run, facts));
    volume(&run, facts, &mut findings);
    let loaded = run.loaded.iter().map(|table| spelled(facts, table));
    let loaded = loaded.map(|table| resolved(AlertKind::RunFailed, table));
    findings.resolved.extend(loaded);
    for model in run
        .succeeded
        .iter()
        .filter(|model| !run.blocked.contains_key(*model))
    {
        findings
            .resolved
            .push(resolved(AlertKind::RunFailed, model));
        findings
            .resolved
            .push(resolved(AlertKind::QualityBlocked, model));
    }
    findings
}

/// The `run_failed` incidents of a run that exits with a code that opens it: one per model
/// that failed with no upstream model that did.
fn failed_roots(run: &Run, facts: &RunFacts<'_>) -> Vec<Incident> {
    let Some(code) = run
        .error
        .clone()
        .filter(|_| fails(facts.exit_code, facts.retries_left))
    else {
        return Vec::new();
    };
    let cause = (facts.title)(&code).unwrap_or_else(|| code.clone());
    run.roots(facts.inputs, &run.failed)
        .iter()
        .map(|model| run.incident(facts, (AlertKind::RunFailed, model), (&code, &cause)))
        .collect()
}

/// The `run_failed` incidents of the tables that raw lacks, when the run exits with a code that
/// opens it.
fn missing_tables(run: &Run, facts: &RunFacts<'_>) -> Vec<Incident> {
    if !fails(facts.exit_code, facts.retries_left) {
        return Vec::new();
    }
    let tables = facts.missing.iter().filter_map(|(table, lacking)| {
        let code = lacking.code.as_ref().or(run.error.as_ref())?;
        let title = (facts.title)(code).unwrap_or_else(|| code.clone());
        let cause = missing_cause(&title, (table, lacking), facts.now);
        let table = spelled(facts, table);
        Some(run.incident(facts, (AlertKind::RunFailed, table), (code, &cause)))
    });
    tables.collect()
}

/// The table `table` as the models that read it name it.
fn spelled<'n>(facts: &RunFacts<'n>, table: &'n str) -> &'n str {
    let mut inputs = facts.inputs.values().flatten();
    let same = |input: &&String| input.to_lowercase() == table;
    inputs.find(same).map_or(table, String::as_str)
}

/// `title`, with since when `table` fails and the date of the data that the reports show.
fn missing_cause(title: &str, (table, lacking): (&str, &Lacking), now: Timestamp) -> String {
    let nanos = (now.unix_nanos() - lacking.since.unix_nanos()).max(0);
    let days = nanos / 86_400_000_000_000;
    let reports = lacking.shown.map_or_else(
        || "the reports have no data yet".to_owned(),
        |shown| format!("the reports show the data of {}", day(shown)),
    );
    format!(
        "{title}; {table} fails since {}, {days} days; {reports}",
        day(lacking.since)
    )
}

/// The `quality_blocked` incidents of a run that exits with 2: one per model whose blocking
/// test failed with no upstream model that failed or was blocked.
fn blocked_roots(run: &Run, facts: &RunFacts<'_>) -> Vec<Incident> {
    let Some(code) = run.error.clone().filter(|_| facts.exit_code == 2) else {
        return Vec::new();
    };
    let failing: BTreeSet<String> = run.blocked.keys().chain(&run.failed).cloned().collect();
    run.roots(facts.inputs, &failing)
        .iter()
        .filter_map(|model| {
            let cause = format!("test {} failed", run.blocked.get(model)?);
            Some(run.incident(facts, (AlertKind::QualityBlocked, model), (&code, &cause)))
        })
        .collect()
}

/// Opens `volume_anomaly` for each table whose `volume` monitor warned, and resolves it for
/// each one whose monitor passed.
fn volume(run: &Run, facts: &RunFacts<'_>, findings: &mut Findings) {
    for (table, status) in &run.volume {
        match status.as_str() {
            "warned" => findings.opened.extend(Incident::coded(
                AlertKind::VolumeAnomaly,
                table,
                run.affected(facts.inputs, table),
                facts.owners.get(table).cloned(),
            )),
            "passed" => findings
                .resolved
                .push(resolved(AlertKind::VolumeAnomaly, table)),
            _ => {}
        }
    }
}

/// What resolves `kind` for `model`.
fn resolved(kind: AlertKind, model: &str) -> Resolved {
    Resolved {
        kind,
        model: Some(model.to_owned()),
    }
}

/// What a run's journal says.
#[derive(Default)]
struct Run {
    /// The code of its first error.
    error: Option<String>,
    /// The models whose step failed.
    failed: BTreeSet<String>,
    /// The models whose every step succeeded.
    succeeded: BTreeSet<String>,
    /// The first blocking test that failed, by model.
    blocked: BTreeMap<String, String>,
    /// The status of the `volume` monitor, by table.
    volume: BTreeMap<String, String>,
    /// The lowercase names of the tables that it loaded, `raw.<table>`.
    loaded: BTreeSet<String>,
    /// Whether it published a manifest.
    published: bool,
}

impl Run {
    fn of(lines: &JournalLines) -> Self {
        let mut run = Self::default();
        let mut steps: BTreeMap<String, bool> = BTreeMap::new();
        for (kind, data) in &lines.lines {
            let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
            match (kind, text("type").as_deref()) {
                (LineKind::Event, Some("diagnostic")) if data["severity"] == "error" => {
                    run.error = run.error.take().or_else(|| text("code"));
                }
                (LineKind::Event, Some("step_finished")) => {
                    if let Some(model) = text("model") {
                        let ok = data["status"] == "succeeded";
                        *steps.entry(model).or_insert(true) &= ok;
                    }
                }
                (LineKind::Event, Some("published")) => run.published = true,
                (LineKind::Quality, _) => run.quality(data),
                (LineKind::Load, _) if data["status"] == "succeeded" => {
                    let table = text("table_name");
                    let table = table.map(|table| format!("raw.{}", table.to_lowercase()));
                    run.loaded.extend(table);
                }
                _ => {}
            }
        }
        for (model, ok) in steps {
            if ok {
                run.succeeded.insert(model);
            } else {
                run.failed.insert(model);
            }
        }
        run
    }

    /// Keeps the `quality` row `data`.
    fn quality(&mut self, data: &Value) {
        let text = |key: &str| data.get(key).and_then(Value::as_str).unwrap_or_default();
        let (model, test, kind, status) =
            (text("model"), text("test"), text("kind"), text("status"));
        match kind {
            "test" | "integrity" if status == "failed" => {
                self.blocked
                    .entry(model.to_owned())
                    .or_insert_with(|| test.to_owned());
            }
            "monitor" if test == "volume" => {
                self.volume.insert(model.to_owned(), status.to_owned());
            }
            _ => {}
        }
    }

    /// The models of `failing` none of whose upstream models is in `failing`.
    fn roots(
        &self,
        inputs: &BTreeMap<String, Vec<String>>,
        failing: &BTreeSet<String>,
    ) -> Vec<String> {
        failing
            .iter()
            .filter(|model| upstream(inputs, model).is_disjoint(failing))
            .cloned()
            .collect()
    }

    /// The root `table` and every table downstream of it that the run did not publish
    /// (MG-REQ-1125.1).
    fn affected(&self, inputs: &BTreeMap<String, Vec<String>>, table: &str) -> Vec<String> {
        let mut affected = vec![table.to_owned()];
        affected.extend(
            inputs
                .keys()
                .filter(|model| upstream(inputs, model).contains(table))
                .filter(|model| !(self.published && self.succeeded.contains(*model)))
                .cloned(),
        );
        affected
    }

    /// The incident of `kind` rooted at `model`, with `code` and `cause`.
    fn incident(
        &self,
        facts: &RunFacts<'_>,
        (kind, model): (AlertKind, &str),
        (code, cause): (&str, &str),
    ) -> Incident {
        let mut affected_tables = self.affected(facts.inputs, model);
        affected_tables.sort();
        affected_tables.dedup();
        Incident {
            kind,
            root: model.to_owned(),
            code: code.to_owned(),
            cause: cause.to_owned(),
            affected_tables,
            owner: facts.owners.get(model).cloned(),
        }
    }
}

/// Every table `model` reads from, directly or through other models.
fn upstream(inputs: &BTreeMap<String, Vec<String>>, model: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut next: Vec<&str> = vec![model];
    while let Some(current) = next.pop() {
        for input in inputs.get(current).into_iter().flatten() {
            if seen.insert(input.clone()) {
                next.push(input);
            }
        }
    }
    seen
}
