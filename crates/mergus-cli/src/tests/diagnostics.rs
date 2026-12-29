//! MG-REQ-0008, MG-REQ-0297, MG-REQ-1324, MG-REQ-1334: typed, structured and actionable
//! diagnostics.

use serde_json::Value;

use super::{PROJECT, broken, mergus, project};

fn is_code(text: &str) -> bool {
    text.strip_prefix("MG-")
        .is_some_and(|digits| digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_digit()))
}

#[test]
fn mg_req_0008_every_error_has_code() {
    emitted_diagnostics_have_codes();
}

fn emitted_diagnostics_have_codes() {
    let outcome = mergus(&broken(), &["validate", "--json"]);
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 2, "{outcome:?}");
    for diagnostic in &diagnostics {
        assert!(
            is_code(diagnostic["code"].as_str().unwrap()),
            "{diagnostic}"
        );
        assert!(!diagnostic["message"].as_str().unwrap().is_empty());
    }
    assert_eq!(diagnostics[1]["location"]["file"], "code/project.toml");
    assert_eq!(diagnostics[1]["location"]["line"], 2);
}

/// The single diagnostic and the exit code of `mergus <args>`.
fn invalid(args: &[&str]) -> (Value, u8, Vec<Value>) {
    let outcome = mergus(&project(&[("code/project.toml", PROJECT)]), args);
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics.len(), 1, "{outcome:?}");
    (diagnostics[0].clone(), outcome.exit, outcome.events())
}

#[test]
fn mg_req_0297_invalid_command_line() {
    let cases: [(&[&str], &str); 5] = [
        (&["valdate", "--json"], "`validate`"),
        (&["--json", "validate", "--jsno"], "`--json`"),
        (&["validate", "--json=yes", "--json"], "`--json`"),
        (&["--json"], "`validate`"),
        (&["validate", "extra", "--json"], "`extra`"),
    ];
    for (args, word) in cases {
        let (diagnostic, exit, events) = invalid(args);
        assert_eq!(exit, 1, "{args:?}");
        assert_eq!(diagnostic["code"], "MG-1301");
        assert!(
            diagnostic["hint"].as_str().unwrap().contains(word),
            "{diagnostic}"
        );
        let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
        assert_eq!(
            kinds,
            ["diagnostic", "run_finished"],
            "no run_started: {args:?}"
        );
    }
    let human = mergus(&project(&[("code/project.toml", PROJECT)]), &["valdate"]);
    assert_eq!(human.exit, 1);
    assert_eq!(human.stdout, "");
    assert!(human.stderr.contains("`validate`"), "{}", human.stderr);
}

#[test]
fn mg_req_1324_diagnostics_structured() {
    let outcome = mergus(&broken(), &["validate", "--json"]);
    let diagnostics = outcome.of("diagnostic");
    assert_eq!(diagnostics[0]["code"], "MG-0302");
    assert_eq!(diagnostics[0]["severity"], "error");
    assert!(
        diagnostics[0].get("location").is_none(),
        "a directory entry has no line"
    );
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .unwrap()
            .contains("`orders`"),
        "the suggestion is in the message: {}",
        diagnostics[0]
    );
    assert_eq!(diagnostics[1]["code"], "MG-0304");
    assert_eq!(diagnostics[1]["severity"], "error");
    assert_eq!(diagnostics[1]["location"]["file"], "code/project.toml");
    assert_eq!(diagnostics[1]["location"]["line"], 2);
    assert!(
        diagnostics[1]["message"]
            .as_str()
            .unwrap()
            .contains("`name`")
    );
    let human = mergus(&broken(), &["validate"]);
    assert!(human.stderr.contains("MG-0302") && human.stderr.contains("MG-0304"));
    assert!(
        human.stderr.contains("code/project.toml:2"),
        "{}",
        human.stderr
    );
}

#[test]
fn mg_req_1334_diagnostics_are_actionable() {
    let secret = project(&[(
        "code/project.toml",
        "name = \"sales\"\n\n[warehouse]\ndata = \"s3://key:hunter2@bucket/data\"\n",
    )]);
    let outcomes = [
        mergus(&broken(), &["validate", "--json"]),
        mergus(&secret, &["validate", "--json"]),
        mergus(&project(&[]), &["validate", "--json"]),
        mergus(
            &project(&[("code/project.toml", PROJECT)]),
            &["valdate", "--json"],
        ),
    ];
    for outcome in &outcomes {
        assert!(!outcome.stdout.contains("hunter2"), "{}", outcome.stdout);
        for diagnostic in outcome.of("diagnostic") {
            let hint = diagnostic["hint"].as_str().unwrap();
            assert!(hint.ends_with('.'), "{hint}");
            assert_eq!(hint.matches(". ").count(), 0, "one sentence: {hint}");
            if let Some(next) = diagnostic.get("next") {
                for invocation in next.as_array().unwrap() {
                    assert_eq!(invocation[0], "mergus", "{invocation}");
                }
            }
        }
    }
    let again = mergus(&broken(), &["validate", "--json"]);
    assert_eq!(again.stdout, outcomes[0].stdout, "deterministic templates");
    let not_found = &outcomes[2].of("diagnostic")[0];
    assert_eq!(not_found["next"], serde_json::json!([["mergus", "init"]]));
}
