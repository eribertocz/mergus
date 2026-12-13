//! MG-REQ-0233: `mergus run --force-schema --reason <text>` publishes despite the schema gate,
//! and records the forced findings, the reason and who started the run in its journal.

use mergus_sim::SimEnvironment;
use serde_json::{Value, json};

use super::{diagnostics, ossie};
use crate::tests::publish::{lake, published, publishing, run_on};
use crate::tests::{Outcome, mergus, shop};

/// The `code` of the only diagnostic of `outcome`.
fn only_code(outcome: &Outcome) -> String {
    let found = diagnostics(outcome);
    assert_eq!(found.len(), 1, "{outcome:?}");
    found[0].0.clone()
}

/// MG-REQ-0233.1: only `run` takes the options, both together, with a reason that holds text
/// of at most 500 characters; anything else is an invalid command line.
fn invalid_command_lines() {
    let files = shop();
    let long = "x".repeat(501);
    let invalid: [&[&str]; 6] = [
        &["run", "--json", "--force-schema"],
        &["run", "--json", "--reason", "accepted"],
        &["run", "--json", "--force-schema", "--reason", ""],
        &["run", "--json", "--force-schema", "--reason", " \t "],
        &["run", "--json", "--force-schema", "--reason", &long],
        &["plan", "--json", "--force-schema", "--reason", "accepted"],
    ];
    for args in invalid {
        let outcome = mergus(&files, args);
        assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
        assert_eq!(only_code(&outcome), "MG-1301", "{args:?}");
    }
}

/// The diagnostics of `outcome` as `(code, severity, message)`, and whether each comes before
/// the `published` event.
fn warnings_before_published(outcome: &Outcome) -> Vec<(String, String, String)> {
    let events = outcome.events();
    let published = events
        .iter()
        .position(|event| event["type"] == "published")
        .unwrap_or(events.len());
    events[..published]
        .iter()
        .filter(|event| event["type"] == "diagnostic")
        .map(|event| {
            let text = |key: &str| event[key].as_str().unwrap_or_default().to_owned();
            (text("code"), text("severity"), text("message"))
        })
        .collect()
}

#[test]
fn mg_req_0233_forced_schema_change_is_recorded() {
    invalid_command_lines();
    let Some((gold, database)) = lake("force-schema") else {
        return;
    };
    let files = publishing(&gold);
    ossie(&files, "breaks.yaml");
    let reason = "the semantic model is updated next week";
    let args = ["run", "--json", "--force-schema", "--reason", reason];
    let forced = run_on(&files, &database, 7, &args);
    // MG-REQ-0233.2: the run publishes, its exit code the rest of the run's.
    assert_eq!(forced.exit, 0, "{forced:?}");
    assert!(published(&files, &gold).is_some(), "{forced:?}");
    let found = warnings_before_published(&forced);
    let (last, findings) = found.split_last().unwrap();
    assert!(!findings.is_empty(), "{forced:?}");
    for (code, severity, message) in findings {
        assert_eq!((code.as_str(), severity.as_str()), ("MG-0209", "warning"));
        assert!(message.contains("Menura `validate` reports"), "{message}");
    }
    assert_eq!((last.0.as_str(), last.1.as_str()), ("MG-0214", "warning"));
    assert!(last.2.contains(reason), "{last:?}");
    // MG-REQ-0233.4: the journal holds every event as emitted, each naming the actor.
    let actor = json!({"id": SimEnvironment::DEFAULT_ACCOUNT, "kind": "person"});
    let events: Vec<Value> = forced.events();
    assert!(
        events.iter().all(|event| event["actor"] == actor),
        "{events:?}"
    );

    // MG-REQ-0233.3: with nothing to force the options change nothing: no `MG-0214`.
    let again = run_on(&files, &database, 8, &args);
    assert_eq!(again.exit, 0, "{again:?}");
    assert!(diagnostics(&again).is_empty(), "{again:?}");
}
