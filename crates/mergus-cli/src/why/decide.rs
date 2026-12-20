//! The last decision about a model (MG-REQ-0740.1): the newer of the schedule state's and of
//! the model's step in the newest run.

use std::collections::BTreeMap;

use mergus_catalog::parse_rfc3339;
use mergus_contracts::generated::mergus_why_v1::{MergusWhyDecision, MergusWhyHeldBy};
use mergus_ops::NewestRun;
use mergus_ports::Timestamp;
use serde_json::Value;

/// The reason of a run the schedule did not start.
pub(crate) const MANUAL: &str = "manual";

/// A decision about one model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Decided {
    /// What was decided; `None` when nothing was.
    pub(crate) decision: Option<MergusWhyDecision>,
    /// The run that ran, skipped or failed the model.
    pub(crate) run_id: Option<String>,
    /// Why it ran.
    pub(crate) reasons: Option<Vec<String>>,
    /// The inputs of a model that ran whose version changed.
    pub(crate) changed_inputs: Option<Vec<String>>,
    /// The error code of the run that failed it.
    pub(crate) error_code: Option<String>,
    /// What holds a waiting model.
    pub(crate) held_by: Option<MergusWhyHeldBy>,
    /// When a waiting model becomes due.
    pub(crate) due_at: Option<String>,
}

/// What the newest run says about the model.
pub(crate) struct RunFacts<'a> {
    /// The run, from the ops tables.
    pub(crate) run: &'a NewestRun,
    /// Its plan's action for the model, from its report: `skip`, `full` or `incremental`;
    /// `None` when its plan has no step of the model.
    pub(crate) action: Option<&'a str>,
    /// The error code of the run, from its report.
    pub(crate) error_code: Option<&'a str>,
    /// The inputs of the model that are models.
    pub(crate) model_inputs: &'a [String],
}

/// The decision of `state`, a value the scheduler keeps for the model, with its time.
fn of_state(state: &Value) -> Option<(Timestamp, Decided)> {
    let text = |key: &str| state.get(key).and_then(Value::as_str).map(str::to_owned);
    let at = text("at").as_deref().and_then(parse_rfc3339)?;
    let mut decided = Decided {
        run_id: text("run_id"),
        ..Decided::default()
    };
    match text("decision")?.as_str() {
        "ran" => {
            decided.decision = Some(MergusWhyDecision::Ran);
            let reasons = state.get("reasons").and_then(Value::as_array);
            decided.reasons = Some(
                reasons
                    .map(|reasons| {
                        reasons
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            );
        }
        "waiting" => {
            decided.decision = Some(MergusWhyDecision::Waiting);
            decided.run_id = None;
            decided.held_by = text("held_by").as_deref().and_then(held_by);
            decided.due_at = text("due_at");
        }
        _ => return None,
    }
    Some((at, decided))
}

fn held_by(text: &str) -> Option<MergusWhyHeldBy> {
    match text {
        "pause" => Some(MergusWhyHeldBy::Pause),
        "lease" => Some(MergusWhyHeldBy::Lease),
        "run" => Some(MergusWhyHeldBy::Run),
        "retry" => Some(MergusWhyHeldBy::Retry),
        _ => None,
    }
}

/// The decision of the model's step in the newest run; `None` when its plan has no step of
/// the model.
fn of_run(facts: &RunFacts<'_>, model: &str) -> Option<Decided> {
    let run = facts.run;
    let action = facts.action?;
    let mut decided = Decided {
        run_id: Some(run.run_id.clone()),
        ..Decided::default()
    };
    let succeeded = run
        .steps
        .get(model)
        .is_some_and(|step| step.status == "succeeded");
    if action == "skip" {
        decided.decision = Some(MergusWhyDecision::Skipped);
    } else if succeeded || run.status == "succeeded" {
        decided.decision = Some(MergusWhyDecision::Ran);
        decided.reasons = Some(vec![MANUAL.to_owned()]);
        decided.changed_inputs = Some(changed_inputs(facts));
    } else {
        decided.decision = Some(MergusWhyDecision::Failed);
        decided.error_code = facts.error_code.map(str::to_owned);
    }
    Some(decided)
}

/// The inputs of the model that are models and that the run computed with another
/// fingerprint than the one they had in the runs before it, sorted.
fn changed_inputs(facts: &RunFacts<'_>) -> Vec<String> {
    let earlier: &BTreeMap<String, String> = &facts.run.earlier;
    let mut changed: Vec<String> = facts
        .model_inputs
        .iter()
        .filter(|input| {
            facts.run.steps.get(*input).is_some_and(|step| {
                step.status == "succeeded" && earlier.get(*input) != Some(&step.step_id)
            })
        })
        .cloned()
        .collect();
    changed.sort();
    changed.dedup();
    changed
}

/// The last decision about `model`: the newer of `state`, the schedule state's, and of the
/// model's step in the newest run of `run`. A run the state started and saw takes the
/// state's reasons; any other run is `manual`.
pub(crate) fn decide(model: &str, state: Option<&Value>, run: Option<&RunFacts<'_>>) -> Decided {
    let scheduled = state.and_then(of_state);
    let ran = run.and_then(|facts| Some((facts.run.started_at, of_run(facts, model)?)));
    match (scheduled, ran) {
        (Some((_, state)), Some((_, mut ran)))
            if state.decision == Some(MergusWhyDecision::Ran) && state.run_id == ran.run_id =>
        {
            if ran.decision == Some(MergusWhyDecision::Ran) {
                ran.reasons = state.reasons;
            }
            ran
        }
        (Some((at, state)), Some((started_at, ran))) => {
            if at > started_at {
                state
            } else {
                ran
            }
        }
        (Some((_, state)), None) => state,
        (None, Some((_, ran))) => ran,
        (None, None) => Decided::default(),
    }
}
