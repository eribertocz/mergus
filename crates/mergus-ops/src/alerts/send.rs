//! The second and third steps of a check: the events not yet sent go to the webhook, oldest
//! first, and each one sent is marked (MG-REQ-1124.3 to MG-REQ-1124.5).

use std::time::Duration;

use mergus_contracts::generated::mergus_alert_v1::{MergusAlert, MergusAlertEvent, Root};
use mergus_contracts::{Contract, Text, canonical_json, text, validate};
use mergus_ports::{HttpRequest, PortError, SqlText, Timestamp, sql};
use mergus_security::{ExposeSecret, SecretString, sign};

use super::rows::{text, texts};
use super::{ALERT_NOT_SENT, AlertPorts, AlertSecret, Check, Webhook, kind_of, root_kind};
use crate::store::OpsStore;
use crate::tables::ALERTS;
use crate::time::rfc3339;

/// The incidents of an environment whose current event was not sent, opened or resolved
/// after a given time, oldest event first.
const PENDING: SqlText = sql!(
    "SELECT i.incident_id, i.run_id, a.kind, a.model, i.code, i.cause, \
 i.affected_tables, i.owner, i.state, strftime(i.opened_at, '%Y-%m-%dT%H:%M:%S.%gZ'), \
 strftime(i.resolved_at, '%Y-%m-%dT%H:%M:%S.%gZ') FROM incidents i \
 JOIN alerts a ON a.alert_id = i.incident_id \
 WHERE i.environment = ? AND a.recipients = '[]' \
 AND coalesce(i.resolved_at, i.opened_at) > CAST(? AS TIMESTAMP) \
 ORDER BY coalesce(i.resolved_at, i.opened_at), i.incident_id"
);

/// How old an event may be and still be sent (MG-REQ-1124.5).
const MAX_AGE_NANOS: i128 = 24 * 3_600 * 1_000_000_000;

/// How long one check sends for in all (MG-REQ-1124.5).
const SENDING: Duration = Duration::from_secs(30);

/// How long one attempt waits (MG-REQ-1124.4).
const ATTEMPT: Duration = Duration::from_secs(10);

/// The pauses before the second and third attempts (MG-REQ-1124.4).
const RETRIES: [Duration; 2] = [Duration::from_secs(1), Duration::from_secs(2)];

/// The warning `MG-1104` of an event not sent (MG-REQ-1124.4): only the reason and the host
/// when the URL is valid, never the URL or the client's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlertWarning {
    /// One of `secret not resolved`, `not https`, `invalid document`, `timeout`,
    /// `connection error`, `redirect` or `status <n>`.
    pub reason: String,
    /// The host of the webhook, when its URL is valid.
    pub host: Option<String>,
}

impl AlertWarning {
    /// The code of the warning, `MG-1104`.
    #[must_use]
    pub fn code(&self) -> &'static str {
        ALERT_NOT_SENT
    }

    /// The message of the warning.
    #[must_use]
    pub fn message(&self) -> Text {
        match &self.host {
            Some(host) => text!("ops-alert-not-sent-to", host, reason = &self.reason),
            None => text!("ops-alert-not-sent", reason = &self.reason),
        }
    }
}

/// An event to send: the incident and its state.
struct Pending {
    id: String,
    state: String,
    alert: MergusAlert,
}

/// The webhook's URL and signing key, once both resolved and the URL an `https://` one.
struct Target<'w> {
    url: &'w SecretString,
    host: Option<String>,
    key: Option<&'w SecretString>,
}

/// Sends the pending events of the environment of `check` to `webhook`, oldest first,
/// stopping at the first that fails and after [`SENDING`] in all, then marks those sent.
/// A query that fails sends nothing more: the events wait for a later check.
pub(super) fn send(
    store: &mut OpsStore,
    ports: AlertPorts<'_>,
    check: &Check<'_>,
    webhook: &Webhook,
) -> Vec<AlertWarning> {
    let since = Timestamp::from_unix_nanos(ports.clock.now().unix_nanos() - MAX_AGE_NANOS);
    let Ok(rows) = texts(
        store,
        &PENDING,
        &[text(check.environment), text(&rfc3339(since))],
    ) else {
        return Vec::new();
    };
    let pending: Vec<Option<Pending>> = rows.iter().map(|row| pending(check, row)).collect();
    if pending.is_empty() {
        return Vec::new();
    }
    let target = match target(webhook) {
        Ok(target) => target,
        Err(warning) => return vec![warning],
    };
    let deadline = ports.clock.monotonic().elapsed().saturating_add(SENDING);
    let mut sent = Vec::new();
    let mut warnings = Vec::new();
    for event in pending {
        let Some(event) = event else {
            warnings.push(warn(&target, "invalid document"));
            break;
        };
        match post(ports, &target, &event.alert, deadline) {
            Ok(()) => sent.push(event),
            Err(Some(reason)) => {
                warnings.push(warn(&target, &reason));
                break;
            }
            Err(None) => break,
        }
    }
    mark_sent(store, &sent);
    warnings
}

/// Marks the events `sent`, each while its incident is still in the state sent.
fn mark_sent(store: &mut OpsStore, sent: &[Pending]) {
    let mark = sql!(
        "UPDATE {alerts} SET recipients = '[\"webhook\"]' WHERE alert_id = ? \
         AND EXISTS (SELECT 1 FROM incidents WHERE incident_id = ? AND state = ?)",
        alerts = store.table(&ALERTS)
    );
    for event in sent {
        let params = [text(&event.id), text(&event.id), text(&event.state)];
        if store
            .transaction(|store| store.execute(&mark, &params))
            .is_err()
        {
            break;
        }
    }
}

/// The warning of `reason` on `target`.
fn warn(target: &Target<'_>, reason: &str) -> AlertWarning {
    AlertWarning {
        reason: reason.to_owned(),
        host: target.host.clone(),
    }
}

/// The URL and key of `webhook`, or the warning of a secret not resolved or of a URL that is
/// not `https://`.
fn target(webhook: &Webhook) -> Result<Target<'_>, AlertWarning> {
    let AlertSecret::Resolved(url) = &webhook.url else {
        return Err(AlertWarning {
            reason: "secret not resolved".to_owned(),
            host: None,
        });
    };
    let address = url.expose_secret();
    let host = host(address);
    let key = match &webhook.signing_key {
        None => None,
        Some(AlertSecret::Resolved(key)) => Some(key),
        Some(AlertSecret::Unresolved) => {
            return Err(AlertWarning {
                reason: "secret not resolved".to_owned(),
                host,
            });
        }
    };
    if !address.starts_with("https://") || host.is_none() {
        return Err(AlertWarning {
            reason: "not https".to_owned(),
            host,
        });
    }
    Ok(Target { url, host, key })
}

/// The host of `url`, `<scheme>://[<user>@]<host>[:<port>]...`, or `None` when it has none.
fn host(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match host_port.strip_prefix('[') {
        Some(bracketed) => bracketed.split_once(']')?.0,
        None => host_port.split(':').next()?,
    };
    let valid = !scheme.is_empty()
        && !host.is_empty()
        && host
            .chars()
            .all(|char| char.is_ascii_alphanumeric() || "-.:".contains(char));
    valid.then(|| host.to_ascii_lowercase())
}

/// The event of one row of [`PENDING`], or `None` when it is not a valid document.
fn pending(check: &Check<'_>, row: &[Option<String>]) -> Option<Pending> {
    let column = |index: usize| row.get(index).cloned().flatten();
    let id = column(0)?;
    let kind = kind_of(&column(2)?)?;
    let state = column(8)?;
    let resolved = state == "resolved";
    let name = column(3).unwrap_or_else(|| check.environment.to_owned());
    let affected_tables: Vec<String> = serde_json::from_str(&column(6)?).ok()?;
    let alert = MergusAlert {
        contract: MergusAlert::NAME.to_owned(),
        contract_version: i64::from(MergusAlert::VERSION),
        incident_id: id.clone(),
        event: if resolved {
            MergusAlertEvent::Resolved
        } else {
            MergusAlertEvent::Opened
        },
        kind,
        project: check.project.to_owned(),
        environment: check.environment.to_owned(),
        run_id: column(1)?,
        root: Root {
            kind: root_kind(kind),
            name,
        },
        code: column(4)?,
        cause: column(5)?,
        affected_tables,
        owner: column(7),
        opened_at: column(9)?,
        resolved_at: if resolved { column(10) } else { None },
    };
    Some(Pending { id, state, alert })
}

/// Posts `alert` to `target`, trying again on a connection error, a timeout or a `5xx`
/// status, each attempt and pause within the monotonic `deadline` (MG-REQ-1124.5): the
/// reason of the last failure, or `None` when no time was left for a first attempt.
fn post(
    ports: AlertPorts<'_>,
    target: &Target<'_>,
    alert: &MergusAlert,
    deadline: Duration,
) -> Result<(), Option<String>> {
    let left = || deadline.saturating_sub(ports.clock.monotonic().elapsed());
    let valid = validate(alert).map_err(|_| Some("invalid document".to_owned()))?;
    let body = canonical_json(valid.value()).into_bytes();
    let mut headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
    if let Some(key) = target.key {
        headers.push(("X-Mergus-Signature".to_owned(), sign(key, &body)));
    }
    let request = HttpRequest {
        method: "POST".to_owned(),
        url: target.url.expose_secret().to_owned(),
        headers,
        body,
    };
    if left().is_zero() {
        return Err(None);
    }
    let mut reason = attempt(ports, &request, left());
    for pause in RETRIES {
        match &reason {
            Attempt::Retry(_) if left() > pause => {
                ports.clock.sleep(pause);
                reason = attempt(ports, &request, left());
            }
            Attempt::Retry(_) | Attempt::Sent | Attempt::Failed(_) => break,
        }
    }
    match reason {
        Attempt::Sent => Ok(()),
        Attempt::Retry(reason) | Attempt::Failed(reason) => Err(Some(reason)),
    }
}

/// How one attempt ended.
enum Attempt {
    Sent,
    /// A failure tried again: a connection error, a timeout or a `5xx` status.
    Retry(String),
    /// A failure not tried again: a redirect or another status.
    Failed(String),
}

/// One attempt of `request`, waiting at most [`ATTEMPT`] and at most `left`.
fn attempt(ports: AlertPorts<'_>, request: &HttpRequest, left: Duration) -> Attempt {
    match ports.network.http_within(request, ATTEMPT.min(left)) {
        Ok(response) if (200..300).contains(&response.status) => Attempt::Sent,
        Ok(response) if (300..400).contains(&response.status) => {
            Attempt::Failed("redirect".to_owned())
        }
        Ok(response) if response.status >= 500 => {
            Attempt::Retry(format!("status {}", response.status))
        }
        Ok(response) => Attempt::Failed(format!("status {}", response.status)),
        Err(PortError::TimedOut { .. }) => Attempt::Retry("timeout".to_owned()),
        Err(_) => Attempt::Retry("connection error".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn host_of_a_url() {
        assert_eq!(
            host("https://user:pw@Hooks.Example.com:8443/a?b").as_deref(),
            Some("hooks.example.com")
        );
        assert_eq!(host("https://[::1]:8443/a").as_deref(), Some("::1"));
        assert_eq!(host("http://example.com").as_deref(), Some("example.com"));
        assert_eq!(host("not a url"), None);
    }
}
