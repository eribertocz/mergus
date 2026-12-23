//! The fields each event type requires besides the common ones (MG-REQ-0295).
//!
//! The `mergus_events` schema is one closed object for every type, so the fields a type
//! requires are optional there; [`validate_event`] checks them before the event is emitted.

use serde_json::Value;

use crate::Contract;
use crate::emit::{EmitError, ValidDocument, validate};
use crate::generated::mergus_events_v1::{MergusEvents, MergusEventsType};
use crate::validate::Violation;

/// Returns the fields an event of `kind` requires besides the common ones
/// (`contracts/events.md` section 1). A diagnostic's `location` is absent when the cause has
/// no location (MG-REQ-0296.4), so it is not listed.
///
/// ```
/// use mergus_contracts::generated::mergus_events_v1::MergusEventsType;
/// use mergus_contracts::required_fields;
///
/// assert_eq!(
///     required_fields(MergusEventsType::Published),
///     ["environment", "manifest_id"]
/// );
/// ```
#[must_use]
pub fn required_fields(kind: MergusEventsType) -> &'static [&'static str] {
    match kind {
        MergusEventsType::RunStarted => &["command", "arguments", "environment"],
        MergusEventsType::PlanReady => &["steps"],
        MergusEventsType::StepStarted => &["step_id", "model", "engine"],
        MergusEventsType::StepFinished => &["step_id", "status", "rows", "bytes", "duration_ms"],
        MergusEventsType::Diagnostic => &["code", "severity", "message", "hint"],
        MergusEventsType::QualityResult => &["test", "model", "status", "failing_rows"],
        MergusEventsType::Published => &["environment", "manifest_id"],
        MergusEventsType::RunFinished => &["status", "exit_code", "retryable", "duration_ms"],
    }
}

/// Validates `event` against the `mergus_events` schema, then checks that it carries every
/// field its type requires, and that `result` is only on `run_finished`, with exactly one
/// member (MG-REQ-0265).
///
/// # Errors
///
/// Fails as [`validate`] does, and with [`EmitError::Invalid`] listing every required field
/// of its type the event lacks and what is wrong with its `result`.
///
/// ```
/// use mergus_contracts::generated::mergus_events_v1::MergusEvents;
/// use mergus_contracts::{read, validate_event};
/// use serde_json::json;
///
/// let mut event: MergusEvents = read(&json!({
///     "contract": "mergus_events",
///     "contract_version": 1,
///     "type": "published",
///     "run_id": "4bf92f3577b34da6a3ce929d0e0e4736",
///     "sequence": 1,
///     "timestamp": "2026-01-15T10:00:00.000Z",
///     "environment": "prod",
///     "manifest_id": "m1",
/// }))?;
/// assert!(validate_event(&event).is_ok());
///
/// // Its type requires the manifest.
/// event.manifest_id = None;
/// assert!(validate_event(&event).is_err());
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn validate_event(event: &MergusEvents) -> Result<ValidDocument, EmitError> {
    let valid = validate(event)?;
    let mut violations: Vec<Violation> = required_fields(event.r#type)
        .iter()
        .filter(|field| matches!(valid.value().get(**field), None | Some(Value::Null)))
        .map(|field| Violation {
            pointer: String::new(),
            message: format!("the property `{field}`, required by the event type, is missing"),
        })
        .collect();
    violations.extend(result_violation(event.r#type, valid.value().get("result")));
    if violations.is_empty() {
        Ok(valid)
    } else {
        Err(EmitError::Invalid {
            contract: MergusEvents::NAME,
            violations,
        })
    }
}

/// What is wrong with the `result` of an event of `kind` (MG-REQ-0265, MG-REQ-0265.1).
fn result_violation(kind: MergusEventsType, result: Option<&Value>) -> Option<Violation> {
    let members = result?.as_object()?.len();
    let message = if kind != MergusEventsType::RunFinished {
        "only `run_finished` has a `result`".to_owned()
    } else if members != 1 {
        format!("`result` has {members} members, not exactly one")
    } else {
        return None;
    };
    Some(Violation {
        pointer: "/result".to_owned(),
        message,
    })
}
