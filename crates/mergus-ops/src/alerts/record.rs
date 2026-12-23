//! The first step of a check: one transaction opens the incidents found whose key is not
//! open, and resolves the open ones the check resolves (MG-REQ-1124.5, MG-REQ-1125.2,
//! MG-REQ-1125.3).

use mergus_ports::{Random, SqlText, SqlValue, sql};

use super::rows::{text, texts};
use super::{AlertKind, Check, Incident, Resolved, kind_name, kind_of};
use crate::error::OpsError;
use crate::store::OpsStore;

/// The open incidents of an environment: id, kind, model and code.
const OPEN: SqlText = sql!(
    "SELECT i.incident_id, a.kind, a.model, i.code FROM incidents i \
 JOIN alerts a ON a.alert_id = i.incident_id WHERE i.environment = ? AND i.state = 'open' \
 ORDER BY i.opened_at, i.incident_id"
);

/// The `duration_ms` of the last 10 succeeded runs of an environment (MG-REQ-1124.2).
const DURATIONS: SqlText = sql!(
    "SELECT CAST(duration_ms AS VARCHAR) FROM runs WHERE environment = ? \
 AND status = 'succeeded' AND duration_ms IS NOT NULL ORDER BY started_at DESC LIMIT 10"
);

const INSERT_INCIDENT: SqlText = sql!(
    "INSERT INTO incidents (incident_id, run_id, code, cause, \
 affected_tables, owner, state, opened_at, resolved_at, environment) \
 VALUES (?, ?, ?, ?, ?, ?, 'open', CAST(? AS TIMESTAMP), NULL, ?)"
);

const INSERT_ALERT: SqlText = sql!(
    "INSERT INTO alerts (alert_id, run_id, kind, model, message, \
 recipients, opened_at, resolved_at, environment) \
 VALUES (?, ?, ?, ?, ?, '[]', CAST(? AS TIMESTAMP), NULL, ?)"
);

const RESOLVE_INCIDENT: SqlText = sql!(
    "UPDATE incidents SET state = 'resolved', \
 resolved_at = CAST(? AS TIMESTAMP) WHERE incident_id = ? AND state = 'open'"
);

const RESOLVE_ALERT: SqlText = sql!(
    "UPDATE alerts SET resolved_at = CAST(? AS TIMESTAMP), \
 recipients = '[]' WHERE alert_id = ?"
);

/// One open incident: its id and key.
struct Open {
    id: String,
    kind: Option<AlertKind>,
    model: Option<String>,
    code: String,
}

/// Opens and resolves the incidents of `check` at `now`, in one transaction rolled back when
/// it fails.
pub(super) fn record(
    store: &mut OpsStore,
    random: &dyn Random,
    check: &Check<'_>,
    now: &str,
) -> Result<(), OpsError> {
    store.execute(&sql!("BEGIN TRANSACTION"), &[])?;
    match decisions(store, random, check, now) {
        Ok(()) => store.execute(&sql!("COMMIT"), &[]).map(|_| ()),
        Err(error) => {
            let _ = store.execute(&sql!("ROLLBACK"), &[]);
            Err(error)
        }
    }
}

/// The statements of [`record`], inside its transaction.
fn decisions(
    store: &mut OpsStore,
    random: &dyn Random,
    check: &Check<'_>,
    now: &str,
) -> Result<(), OpsError> {
    let open = open(store, check.environment)?;
    let (opened, resolved) = with_duration(store, check)?;
    let mut keys: Vec<(Option<AlertKind>, Option<String>, String)> = open
        .iter()
        .map(|row| (row.kind, row.model.clone(), row.code.clone()))
        .collect();
    for incident in &opened {
        let key = (
            Some(incident.kind),
            incident.model().map(str::to_owned),
            incident.code.clone(),
        );
        if !keys.contains(&key) {
            insert(store, random, check, incident, now)?;
            keys.push(key);
        }
    }
    for row in &open {
        if resolved
            .iter()
            .any(|resolve| Some(resolve.kind) == row.kind && resolve.model == row.model)
        {
            store.execute(&RESOLVE_INCIDENT, &[text(now), text(&row.id)])?;
            store.execute(&RESOLVE_ALERT, &[text(now), text(&row.id)])?;
        }
    }
    Ok(())
}

/// The open incidents of `environment`.
fn open(store: &mut OpsStore, environment: &str) -> Result<Vec<Open>, OpsError> {
    Ok(texts(store, &OPEN, &[text(environment)])?
        .into_iter()
        .map(|row| {
            let column = |index: usize| row.get(index).cloned().flatten();
            Open {
                id: column(0).unwrap_or_default(),
                kind: column(1).as_deref().and_then(kind_of),
                model: column(2),
                code: column(3).unwrap_or_default(),
            }
        })
        .collect())
}

/// What `check` opens and resolves, with `abnormal_duration` decided from its run's
/// duration and the history of `ops.runs` (MG-REQ-1124.2, MG-REQ-1125.3).
fn with_duration(
    store: &mut OpsStore,
    check: &Check<'_>,
) -> Result<(Vec<Incident>, Vec<Resolved>), OpsError> {
    let mut opened = check.findings.opened.clone();
    let mut resolved = check.findings.resolved.clone();
    if let Some(duration) = check.findings.duration_ms {
        match limit(store, check.environment)? {
            Some(limit) if i128::from(duration) > limit => opened.extend(Incident::coded(
                AlertKind::AbnormalDuration,
                check.environment,
                Vec::new(),
                None,
            )),
            Some(_) => resolved.push(Resolved {
                kind: AlertKind::AbnormalDuration,
                model: None,
            }),
            None => {}
        }
    }
    Ok((opened, resolved))
}

/// The longest a run of `environment` may last: twice the median `duration_ms` of its last
/// 10 succeeded runs, with at least 3 of them; `None` with fewer (MG-REQ-1124.2).
fn limit(store: &mut OpsStore, environment: &str) -> Result<Option<i128>, OpsError> {
    let mut durations: Vec<i128> = texts(store, &DURATIONS, &[text(environment)])?
        .into_iter()
        .filter_map(|row| row.into_iter().next().flatten()?.parse().ok())
        .collect();
    if durations.len() < 3 {
        return Ok(None);
    }
    durations.sort_unstable();
    let middle = durations.len() / 2;
    let limit = if durations.len() % 2 == 1 {
        durations.get(middle).map(|median| median * 2)
    } else {
        durations
            .get(middle - 1)
            .zip(durations.get(middle))
            .map(|(low, high)| low + high)
    };
    Ok(limit)
}

/// Inserts the `ops.incidents` and `ops.alerts` rows of `incident`, opened at `now` by the
/// run of `check`, with no recipient yet.
fn insert(
    store: &mut OpsStore,
    random: &dyn Random,
    check: &Check<'_>,
    incident: &Incident,
    now: &str,
) -> Result<(), OpsError> {
    let id = incident_id(random);
    let affected = serde_json::Value::from(incident.affected_tables.clone()).to_string();
    let owner = incident.owner.as_deref().map_or(SqlValue::Null, text);
    store.execute(
        &INSERT_INCIDENT,
        &[
            text(&id),
            text(check.run_id),
            text(&incident.code),
            text(&incident.cause),
            text(&affected),
            owner,
            text(now),
            text(check.environment),
        ],
    )?;
    let model = incident.model().map_or(SqlValue::Null, text);
    store.execute(
        &INSERT_ALERT,
        &[
            text(&id),
            text(check.run_id),
            text(kind_name(incident.kind)),
            model,
            text(&incident.cause),
            text(now),
            text(check.environment),
        ],
    )?;
    Ok(())
}

/// An `incident_id` drawn from `random` like a `run_id`: 32 lowercase hexadecimal
/// characters, never all zero (MG-REQ-0296.1, MG-REQ-1125.2).
fn incident_id(random: &dyn Random) -> String {
    let mut bytes = [0_u8; 16];
    for _ in 0..8 {
        random.fill(&mut bytes);
        if bytes.iter().any(|byte| *byte != 0) {
            break;
        }
    }
    if bytes.iter().all(|byte| *byte == 0) {
        bytes[15] = 1;
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
