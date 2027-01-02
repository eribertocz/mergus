//! MG-REQ-1008: secret references as inline tables, and the errors of what is none.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_sim::SimFileSystem;
use serde_json::Value;

use super::{Outcome, ROOT, mergus, project};

/// A `code/project.toml` with a reference in two of its keys.
const PROJECT: &str = "# sales\nname = \"sales\"\n\n[alerts]\n\
                       webhook = { secret = \"hook\" }\n\
                       signing_key = { secret = \"sign\" }\n";

/// A source with a reference, and one of former versions in a comment.
const SOURCE: &str = "# connection = \"secret:crm\"\nkind = \"database\"\n\
                      engine = \"postgresql\"\nconnection = { secret = \"crm\" }\n[tables.orders]\n";

/// A project with a reference of each kind.
fn tables() -> SimFileSystem {
    project(&[
        ("code/project.toml", PROJECT),
        ("code/sources/crm.toml", SOURCE),
        (
            "code/sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { file = \"keys/erp\" }\n",
        ),
        ("keys/erp", "hunter2\n"),
    ])
}

/// The error codes among the diagnostics of `outcome`.
fn errors(outcome: &Outcome) -> Vec<Value> {
    outcome
        .of("diagnostic")
        .into_iter()
        .filter(|event| event["severity"] == "error")
        .map(|event| event["code"].clone())
        .collect()
}

/// Each error of `outcome`: its code, file and line, and its message.
fn places(outcome: &Outcome) -> Vec<((String, String, u64), String)> {
    let events = outcome.of("diagnostic");
    let errors = events.iter().filter(|event| event["severity"] == "error");
    errors
        .map(|event| {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let location = &event["location"];
            let line = location["line"].as_u64().unwrap();
            let place = (text(&event["code"]), text(&location["file"]), line);
            (place, text(&event["message"]))
        })
        .collect()
}

#[test]
fn mg_req_1008_secret_reference_table() {
    let files = tables();
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(validated.exit, 0, "{validated:?}");
    assert!(validated.of("diagnostic").is_empty(), "{validated:?}");

    // MG-REQ-1546.1: the string of former versions is one more value that is no reference.
    let files = project(&[
        ("code/project.toml", &with_strings(PROJECT)),
        ("code/sources/crm.toml", &with_strings(SOURCE)),
    ]);
    for args in [
        &["validate", "--json"][..],
        &["plan", "--json"],
        &["run", "--json"],
    ] {
        let outcome = mergus(&files, args);
        assert_eq!(outcome.exit, 1, "{args:?}: {outcome:?}");
        let (found, messages): (Vec<_>, Vec<_>) = places(&outcome).into_iter().unzip();
        let expected = [
            ("code/project.toml", 5),
            ("code/project.toml", 6),
            ("code/sources/crm.toml", 4),
        ];
        let expected = expected.map(|(file, line)| ("MG-0305".to_owned(), file.to_owned(), line));
        assert_eq!(found, expected, "{args:?}: {outcome:?}");
        for message in messages {
            assert!(message.contains("{ secret = \"<name>\" }"), "{message}");
        }
    }

    malformed_tables();
    secret_files();
}

/// `text` with each reference to a named secret written as the string of former versions.
fn with_strings(text: &str) -> String {
    ["hook", "sign", "crm"]
        .iter()
        .fold(text.to_owned(), |text, name| {
            text.replace(
                &format!("{{ secret = \"{name}\" }}"),
                &format!("\"secret:{name}\""),
            )
        })
}

/// MG-REQ-1008.1: a table with another key, or a name that is not one, is an error with exit
/// code 6 that names the file, the line and the key.
fn malformed_tables() {
    for table in [
        "{ secret = \"crm\", x = 1 }",
        "{ secret = \"crm\", file = \"crm\" }",
        "{ secret = \"Not a name\" }",
        "{ secret = 1 }",
        "{ file = \"\" }",
        "{ }",
    ] {
        let source = SOURCE.replace("{ secret = \"crm\" }", table);
        let files = project(&[
            ("code/project.toml", super::PROJECT),
            ("code/sources/crm.toml", &source),
        ]);
        let outcome = mergus(&files, &["validate", "--json"]);
        assert_eq!(outcome.exit, 6, "{table}: {outcome:?}");
        assert_eq!(errors(&outcome), ["MG-0309"], "{table}");
        let event = &outcome.of("diagnostic")[0];
        assert_eq!(event["location"]["file"], "code/sources/crm.toml");
        assert_eq!(event["location"]["line"], 4);
        let message = event["message"].as_str().unwrap();
        assert!(message.contains("`connection`"), "{message}");
    }
}

/// MG-REQ-1008.5: a secret file with no value is `MG-1018`, naming the key and the path.
fn secret_files() {
    let files = tables();
    let doctor = mergus(&files, &["doctor"]);
    assert!(
        doctor.stdout.contains("erp.connection: file keys/erp\n"),
        "{doctor:?}"
    );
    files
        .write(&Path::new(ROOT).join("keys/erp"), b"\n")
        .unwrap();
    let outcome = mergus(&files, &["validate", "--json"]);
    assert_eq!(outcome.exit, 1, "{outcome:?}");
    assert_eq!(errors(&outcome), ["MG-1018"]);
    let diagnostics = outcome.of("diagnostic");
    let failed = diagnostics.iter().find(|event| event["code"] == "MG-1018");
    let message = failed.unwrap()["message"].to_string();
    assert!(
        message.contains("keys/erp") && message.contains("connection"),
        "{message}"
    );
}
