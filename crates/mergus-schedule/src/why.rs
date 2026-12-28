//! `mergus why` (MG-REQ-0740): the last decision about a model, the newer of the schedule
//! state's and of the model's step in the newest run, and the `mergus_why` document of it
//! with the facts behind it. The caller reads the facts; this decides and assembles.

use mergus_catalog::rfc3339;
use mergus_contracts::generated::mergus_why_v1::{
    MergusWhy, MergusWhyDecision, MergusWhyHeldBy, Source,
};
use mergus_contracts::{Contract, Text, Told, ValidDocument, validate};
use mergus_ops::NewestRun;
use mergus_ports::Timestamp;
use mergus_publish::{FreshTable, Judged};
use serde_json::Value;

use super::decision::{HeldBy, TableDecision};

/// The reason of a run the schedule did not start (MG-REQ-0740.1).
pub const MANUAL: &str = "manual";

/// What the newest run of the environment says.
pub struct WhyRun<'a> {
    /// The run, from the ops tables.
    pub run: &'a NewestRun,
    /// Its run report (MG-REQ-1106), when it was written: the action of each step and the
    /// run's error code.
    pub report: Option<&'a Value>,
}

/// What `why` reads about one model (MG-REQ-0740.2).
pub struct WhyFacts<'a> {
    /// The environment.
    pub environment: &'a str,
    /// The model.
    pub model: &'a str,
    /// The inputs of the model: a model bare, a raw table as `raw.<table>`.
    pub inputs: &'a [String],
    /// The schedule state's last decision about the model.
    pub state: Option<&'a TableDecision>,
    /// The newest run of the environment.
    pub run: Option<WhyRun<'a>>,
    /// The model's table and how fresh it is, when it has `fresh`.
    pub fresh: Option<(&'a FreshTable, &'a Judged)>,
    /// Each raw table the model reads, by `source` then `table`.
    pub sources: Vec<Source>,
    /// The `data_as_of` of its table in the current manifest.
    pub data_as_of: Option<String>,
}

/// A decision about one model.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Decided {
    decision: Option<MergusWhyDecision>,
    run_id: Option<String>,
    reasons: Option<Vec<String>>,
    changed_inputs: Option<Vec<String>>,
    error_code: Option<String>,
    held_by: Option<MergusWhyHeldBy>,
    due_at: Option<String>,
}

/// The `mergus_why` 1.0.0 document of `facts` (MG-REQ-0740.3); a model with `fresh` that
/// nothing decided yet is `waiting` until it is due.
///
/// # Errors
///
/// Fails with what is wrong when the document does not match its contract.
pub fn why_document(facts: &WhyFacts<'_>) -> Result<ValidDocument, Text> {
    let mut decided = decide(facts);
    let mut document = empty(facts.environment, facts.model);
    if let Some((table, judged)) = facts.fresh {
        document.fresh = Some(table.fresh_text.clone());
        document.age_seconds = judged.age.and_then(|age| i64::try_from(age.as_secs()).ok());
        if decided.decision.is_none() {
            decided.decision = Some(MergusWhyDecision::Waiting);
            decided.due_at = judged.due_at.map(rfc3339);
        }
    }
    document.decision = decided.decision;
    document.run_id = decided.run_id;
    document.reasons = decided.reasons;
    document.changed_inputs = decided.changed_inputs;
    document.error_code = decided.error_code;
    document.held_by = decided.held_by;
    document.due_at = decided.due_at;
    document.data_as_of.clone_from(&facts.data_as_of);
    document.sources.clone_from(&facts.sources);
    validate(&document).map_err(|error| error.text())
}

/// The document of `model` in `environment` with no fact yet.
fn empty(environment: &str, model: &str) -> MergusWhy {
    MergusWhy {
        contract: MergusWhy::NAME.to_owned(),
        contract_version: i64::from(MergusWhy::VERSION),
        environment: environment.to_owned(),
        model: model.to_owned(),
        decision: None,
        run_id: None,
        reasons: None,
        changed_inputs: None,
        error_code: None,
        held_by: None,
        due_at: None,
        fresh: None,
        age_seconds: None,
        data_as_of: None,
        sources: Vec::new(),
    }
}

/// The contract's value of `held`.
const fn held_by(held: HeldBy) -> MergusWhyHeldBy {
    match held {
        HeldBy::Pause => MergusWhyHeldBy::Pause,
        HeldBy::Lease => MergusWhyHeldBy::Lease,
        HeldBy::Run => MergusWhyHeldBy::Run,
        HeldBy::Retry => MergusWhyHeldBy::Retry,
    }
}

/// The decision of the schedule state, with its time.
fn of_state(state: &TableDecision) -> (Timestamp, Decided) {
    let decided = match state {
        TableDecision::Ran {
            reasons, run_id, ..
        } => Decided {
            decision: Some(MergusWhyDecision::Ran),
            run_id: run_id.clone(),
            reasons: Some(reasons.clone()),
            ..Decided::default()
        },
        TableDecision::Waiting {
            due_at,
            held_by: held,
            ..
        } => Decided {
            decision: Some(MergusWhyDecision::Waiting),
            held_by: held.map(held_by),
            due_at: due_at.map(rfc3339),
            ..Decided::default()
        },
    };
    (state.at(), decided)
}

/// The action of the step of `model` in the plan of `report`: `skip`, `full` or
/// `incremental`.
fn action<'r>(report: &'r Value, model: &str) -> Option<&'r str> {
    report["models"]
        .as_array()?
        .iter()
        .filter(|step| step["model"] == model)
        .find_map(|step| step["action"].as_str())
}

/// The decision of the model's step in the newest run; `None` when its plan has no step of
/// the model.
fn of_run(facts: &WhyFacts<'_>, run: &WhyRun<'_>) -> Option<Decided> {
    let report = run.report?;
    let action = action(report, facts.model)?;
    let newest = run.run;
    let mut decided = Decided {
        run_id: Some(newest.run_id.clone()),
        ..Decided::default()
    };
    let succeeded = newest
        .steps
        .get(facts.model)
        .is_some_and(|step| step.status == "succeeded");
    if action == "skip" {
        decided.decision = Some(MergusWhyDecision::Skipped);
    } else if succeeded || newest.status == "succeeded" {
        decided.decision = Some(MergusWhyDecision::Ran);
        decided.reasons = Some(vec![MANUAL.to_owned()]);
        decided.changed_inputs = Some(changed_inputs(newest, facts.inputs));
    } else {
        decided.decision = Some(MergusWhyDecision::Failed);
        decided.error_code = report["error_code"].as_str().map(str::to_owned);
    }
    Some(decided)
}

/// The inputs of `inputs` that changed since the newest earlier run that computed the model
/// (MG-REQ-0740.1): a model input whose `step_id` in `run` differs from the one it had in that
/// run, a raw input `raw.<source>__<table>` loaded with rows between that run's start and this one's; every input when
/// there is no such run. Sorted.
fn changed_inputs(run: &NewestRun, inputs: &[String]) -> Vec<String> {
    let mut changed: Vec<String> = inputs
        .iter()
        .filter(|input| {
            let Some(earlier) = &run.earlier else {
                return true;
            };
            match input.strip_prefix("raw.") {
                Some(name) => run.loaded.iter().any(|(source, table)| {
                    name.to_lowercase() == format!("{source}__{table}").to_lowercase()
                }),
                None => run.steps.get(*input).is_some_and(|step| {
                    step.status == "succeeded" && earlier.steps.get(*input) != Some(&step.step_id)
                }),
            }
        })
        .cloned()
        .collect();
    changed.sort();
    changed.dedup();
    changed
}

/// The last decision about the model of `facts`: the newer of the schedule state's and of
/// the model's step in the newest run. A run the state started and saw takes the state's
/// reasons; any other run is `manual`.
fn decide(facts: &WhyFacts<'_>) -> Decided {
    let scheduled = facts.state.map(of_state);
    let ran = facts
        .run
        .as_ref()
        .and_then(|run| Some((run.run.started_at, of_run(facts, run)?)));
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
