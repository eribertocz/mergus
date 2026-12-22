//! MG-REQ-1008 and MG-REQ-1554: secret references as inline tables, the warning of the
//! deprecated string form, and `mergus migrate --project`, which rewrites it.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_ports::real::RealDatabase;
use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::{Value, json};

use super::{Outcome, ROOT, Setup, mergus, project, text};

/// A `project.toml` with the deprecated form in two of its keys, and comments, spacing and a
/// line ending to keep.
const PROJECT: &str = "# sales\r\nname = \"sales\"\n\n[alerts]\n\
                       webhook   =   'secret:hook'  # who is told\n\
                       signing_key = \"secret:sign\"\n";

/// A source with the deprecated form, the same text in a comment and in another key.
const SOURCE: &str = "# connection = \"secret:crm\"\nkind = \"database\"\n\
                      engine = \"postgresql\"\nconnection = \"secret:crm\"\n[tables.orders]\n";

/// The project of the deprecated forms, and a source already in the table form.
fn deprecated() -> SimFileSystem {
    project(&[
        ("project.toml", PROJECT),
        ("sources/crm.toml", SOURCE),
        (
            "sources/erp.toml",
            "kind = \"database\"\nengine = \"postgresql\"\nconnection = { file = \"keys/erp\" }\n",
        ),
        ("keys/erp", "hunter2\n"),
    ])
}

/// The file, line and message of each `MG-1017` of `outcome`.
fn warned(outcome: &Outcome) -> Vec<(String, u64, String)> {
    outcome
        .of("diagnostic")
        .into_iter()
        .filter(|event| event["code"] == "MG-1017")
        .map(|event| {
            assert_eq!(event["severity"], "warning", "{event}");
            let location = &event["location"];
            (
                location["file"].as_str().unwrap().to_owned(),
                location["line"].as_u64().unwrap(),
                event["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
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

#[test]
fn mg_req_1008_secret_reference_table() {
    // MG-REQ-1008.2: the string form warns once per occurrence, at its line, with its table.
    let files = deprecated();
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(validated.exit, 0, "{validated:?}");
    let expected = [
        ("project.toml", 5, "{ secret = \"hook\" }"),
        ("project.toml", 6, "{ secret = \"sign\" }"),
        ("sources/crm.toml", 4, "{ secret = \"crm\" }"),
    ];
    let found = warned(&validated);
    assert_eq!(found.len(), expected.len(), "{found:?}");
    for ((file, line, message), (path, at, table)) in found.iter().zip(expected) {
        assert_eq!((file.as_str(), *line), (path, at), "{message}");
        assert!(message.contains(table), "{message}");
    }
    let database = RealDatabase::new(Path::new("/nonexistent"));
    for args in [
        &["plan", "--json"][..],
        &["run", "--json"],
        &["backfill", "orders", "--from", "2026-01-01", "--json"],
    ] {
        let random = SimRandom::new(7);
        let outcome = Setup {
            files: &deprecated(),
            cwd: ROOT,
            args,
            vars: &[],
            random: &random,
            seed: 7,
            input: None,
            terminal: false,
        }
        .run_with_database(&database);
        assert_eq!(warned(&outcome), found, "{args:?}: {outcome:?}");
    }
    assert!(warned(&mergus(&files, &["ls", "--json"])).is_empty());
    // For a person, the warning shows the line and the table to write.
    let human = mergus(&files, &["validate"]);
    assert_eq!(human.stderr.matches("[MG-1017]").count(), 3, "{human:?}");
    assert!(
        human.stderr.contains("mergus migrate --project"),
        "{human:?}"
    );

    malformed_tables();
    secret_files();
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
        let source = SOURCE.replace("= \"secret:crm\"\n[", &format!("= {table}\n["));
        let files = project(&[
            ("project.toml", super::PROJECT),
            ("sources/crm.toml", &source),
        ]);
        let outcome = mergus(&files, &["validate", "--json"]);
        assert_eq!(outcome.exit, 6, "{table}: {outcome:?}");
        assert_eq!(errors(&outcome), ["MG-0309"], "{table}");
        let event = &outcome.of("diagnostic")[0];
        assert_eq!(event["location"]["file"], "sources/crm.toml");
        assert_eq!(event["location"]["line"], 4);
        let message = event["message"].as_str().unwrap();
        assert!(message.contains("`connection`"), "{message}");
    }
}

/// MG-REQ-1008.5: a secret file with no value is `MG-1018`, naming the key and the path.
fn secret_files() {
    let files = deprecated();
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

#[test]
fn mg_req_1554_migrate_project_rewrites_deprecated_forms() {
    let files = deprecated();
    let state = || files.exists(&Path::new(ROOT).join(".mergus/state_version"));
    let changed = json!({ "changed": ["project.toml", "sources/crm.toml"] });

    // `--dry-run` lists the files, with the same object, and writes none.
    let dry = mergus(&files, &["migrate", "--project", "--dry-run", "--json"]);
    assert_eq!((dry.exit, dry.stderr.as_str()), (0, ""), "{dry:?}");
    assert_eq!(dry.stdout.lines().count(), 1, "{dry:?}");
    assert_eq!(dry.events(), std::slice::from_ref(&changed));
    assert_eq!(text(&files, "project.toml").unwrap(), PROJECT);

    // It asks nothing, rewrites each reference and keeps every other byte.
    let done = mergus(&files, &["migrate", "--project", "--json"]);
    assert_eq!(done.exit, 0, "{done:?}");
    assert_eq!(done.events(), std::slice::from_ref(&changed));
    assert_eq!(
        text(&files, "project.toml").unwrap(),
        PROJECT
            .replace("'secret:hook'", "{ secret = \"hook\" }")
            .replace("\"secret:sign\"", "{ secret = \"sign\" }")
    );
    assert_eq!(
        text(&files, "sources/crm.toml").unwrap(),
        SOURCE.replace(
            "\nconnection = \"secret:crm\"",
            "\nconnection = { secret = \"crm\" }"
        )
    );
    assert!(!state().unwrap(), "it touches no state");

    // The project means the same, without the warning; run again, nothing changes.
    let validated = mergus(&files, &["validate", "--json"]);
    assert_eq!(validated.exit, 0, "{validated:?}");
    assert!(warned(&validated).is_empty(), "{validated:?}");
    let again = mergus(&files, &["migrate", "--project", "--json"]);
    assert_eq!(
        (again.exit, again.events()),
        (0, vec![json!({ "changed": [] })])
    );
    let human = mergus(&files, &["migrate", "--project"]);
    assert_eq!(human.exit, 0, "{human:?}");

    let both = mergus(&files, &["migrate", "--project", "--rollback", "--json"]);
    assert_eq!(both.exit, 1, "{both:?}");
    assert_eq!(errors(&both), ["MG-1301"]);
}
