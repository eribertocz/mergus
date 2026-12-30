//! Tests of the secret references of configuration files (MG-REQ-1008).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{
    ConfigKind, Configuration, LayoutError, ProjectError, SecretForm, read_configuration,
    secret_references,
};
use mergus_sim::SimFileSystem;

/// The configuration of `code/project.toml` and `code/sources/crm.toml`.
fn read(project: &str, source: &str) -> Result<Configuration, LayoutError> {
    let root = Path::new("/project");
    let fs = SimFileSystem::new();
    fs.create_dir_all(&root.join("code/sources"))?;
    fs.write(&root.join("code/project.toml"), project.as_bytes())?;
    fs.write(&root.join("code/sources/crm.toml"), source.as_bytes())?;
    read_configuration(&fs, root)
}

/// The problems of `read`, none when it is valid or could not be read.
fn problems_of(read: Result<Configuration, LayoutError>) -> Vec<ProjectError> {
    match read {
        Err(LayoutError::Invalid(problems)) => problems,
        _ => Vec::new(),
    }
}

const NAME: &str = "name = \"sales\"\n";

/// A database source whose connection is `value`.
fn database(value: &str) -> String {
    format!("kind = \"database\"\nconnection = {value}\n")
}

/// The code, line and key of the only problem of a source whose connection is `value`.
fn refused(value: &str) -> (&'static str, Option<usize>, String) {
    let problems = problems_of(read(NAME, &database(value)));
    assert_eq!(problems.len(), 1, "{value}: {problems:?}");
    let message = problems[0].to_string();
    assert!(
        message.contains("code/sources/crm.toml") && !message.contains("hunter2"),
        "{message}"
    );
    let key = problems[0].key().unwrap_or_default().to_owned();
    (problems[0].code(), problems[0].line(), key)
}

#[test]
fn mg_req_1008_secret_reference_table() {
    for (written, read_as) in [
        ("{ secret = \"crm\" }", "{ secret = \"crm\" }"),
        ("{secret='crm'}", "{ secret = \"crm\" }"),
        ("{ file = \"keys/crm\" }", "{ file = \"keys/crm\" }"),
    ] {
        let configuration = read(NAME, &database(written)).unwrap();
        assert_eq!(
            configuration.sources[0].file.value["connection"], read_as,
            "{written}"
        );
    }
    // A table header is the same TOML table.
    let source = "kind = \"database\"\n[connection]\nsecret = \"crm\"\n";
    assert_eq!(
        read(NAME, source).unwrap().sources[0].file.value["connection"],
        "{ secret = \"crm\" }"
    );
}

#[test]
fn mg_req_1008_1_another_key_or_no_name_is_refused() {
    let malformed = ("MG-0309", Some(2), "connection".to_owned());
    for value in [
        "{ secret = \"crm\", file = \"keys/crm\" }",
        "{ secret = \"crm\", other = 1 }",
        "{ file = \"keys/crm\", other = 1 }",
        "{ secret = \"Crm\" }",
        "{ secret = \"postgres://app:hunter2@db/crm\" }",
        "{ secret = 1 }",
        "{ file = \"\" }",
        "{ name = \"crm\" }",
        "{}",
    ] {
        assert_eq!(refused(value), malformed, "{value}");
    }
    // MG-REQ-1546.1: the string of a former version is one more invalid value, and so is the
    // text of a table.
    let invalid = ("MG-0305", Some(2), "connection".to_owned());
    for value in [
        "\"crm\"",
        "\"secret:crm\"",
        "\"{ secret = \\\"crm\\\" }\"",
        "12",
    ] {
        assert_eq!(refused(value), invalid, "{value}");
        let problems = problems_of(read(NAME, &database(value)));
        let message = problems[0].to_string();
        assert!(
            message.contains("`{ secret = \"<name>\" }` or `{ file = \"<path>\" }`"),
            "{message}"
        );
    }
}

#[test]
fn mg_req_1008_project_keys_hold_references() {
    let with = |value: &str| {
        format!(
            "{NAME}[warehouse]\ndata = \"/raw\"\ncatalog = {value}\n\
             [environments.partner.warehouse]\ndata = \"/partner\"\n\
             catalog = {value}\n[alerts]\nwebhook = {value}\nsigning_key = {value}\n"
        )
    };
    let read_project = |text: &str| read(text, "kind = \"rest\"\n");
    let project = read_project(&with("{ secret = \"one\" }")).unwrap().project;
    let shown = "{ secret = \"one\" }";
    assert_eq!(project.value["warehouse"]["catalog"], shown);
    assert_eq!(
        project.value["environments"]["partner"]["warehouse"]["catalog"],
        shown
    );
    assert_eq!(project.value["alerts"]["signing_key"], shown);
    let problems = problems_of(read_project(&with("{ secret = \"one\", x = 1 }")));
    let keys: Vec<_> = problems
        .iter()
        .map(|problem| (problem.code(), problem.line(), problem.key()))
        .collect();
    assert_eq!(
        keys,
        [
            ("MG-0309", Some(4), Some("warehouse.catalog")),
            (
                "MG-0309",
                Some(7),
                Some("environments.partner.warehouse.catalog"),
            ),
            ("MG-0309", Some(9), Some("alerts.webhook")),
            ("MG-0309", Some(10), Some("alerts.signing_key")),
        ]
    );
    // MG-REQ-0532.1: there is no other kind of catalog.
    let other = format!("{NAME}[warehouse]\ncatalog = \"duckdb\"\n");
    let problems = problems_of(read_project(&other));
    let mut keys = problems.iter().map(|problem| problem.key());
    assert!(keys.any(|key| key == Some("warehouse.catalog")));
}

#[test]
fn mg_req_1008_references_are_found_where_they_are_written() {
    let text = "kind = \"database\"\nreplica = { file = \"keys/replica\" }\n\
                connection = { secret = \"crm\" }\n";
    let found = secret_references(ConfigKind::Source, "code/sources/crm.toml", text);
    let shown: Vec<_> = found
        .iter()
        .map(|used| (used.line, used.key.as_str(), &used.form))
        .collect();
    assert_eq!(
        shown,
        [
            (2, "replica", &SecretForm::File("keys/replica".to_owned())),
            (3, "connection", &SecretForm::Name("crm".to_owned())),
        ]
    );
    // A value that is no reference is not one.
    let text = "kind = \"database\"\nconnection = \"secret:crm\"\nengine = \"secret:x\"\n";
    let found = secret_references(ConfigKind::Source, "code/sources/crm.toml", text);
    assert_eq!(found, []);
}

/// The text of a table is read back as the same reference, whatever its path holds.
#[test]
fn mg_req_1008_the_text_of_a_reference_is_read_back() {
    for form in [
        SecretForm::Name("crm".to_owned()),
        SecretForm::File("/run/secrets/a \"b\"\\c = d }".to_owned()),
    ] {
        assert_eq!(SecretForm::of_text(&form.text()), Some(form));
    }
}

/// MG-REQ-1550.2: `[cache] location` is a local directory.
#[test]
fn mg_req_1550_2_cache_has_one_key() {
    let of = |cache: &str| read(&format!("{NAME}[cache]\n{cache}\n"), "kind = \"rest\"\n");
    let project = of("location = \"/var/cache/mergus\"").unwrap().project;
    assert_eq!(project.value["cache"]["location"], "/var/cache/mergus");
    for wrong in ["location = \"s3://b\"", "location = \"\"", "size = 1"] {
        assert_eq!(problems_of(of(wrong)).len(), 1, "{wrong}");
    }
}

/// What makes a reference that does not resolve resolve: the fix says it by the kind of the
/// reference.
#[test]
fn mg_req_1008_the_fix_of_a_reference_names_what_is_missing() {
    let name = "run `mergus secret set crm`";
    for (form, fix) in [
        (SecretForm::Name("crm".to_owned()), name),
        (
            SecretForm::File("keys/crm".to_owned()),
            "write the secret file `keys/crm`",
        ),
    ] {
        assert_eq!(form.fix(), fix);
    }
}

/// The keys of a REST source are open (MG-REQ-0376.7): one named as a reference holds what its
/// source wants, and only a reference is read as one.
#[test]
fn mg_req_1008_an_open_key_is_no_reference() {
    let rest = |value: &str| {
        let source = format!("kind = \"rest\"\nconnection = {value}\n");
        let configuration = read(NAME, &source).unwrap();
        configuration.sources[0].file.value["connection"].clone()
    };
    assert_eq!(rest("3"), 3);
    assert_eq!(rest("{ secret = \"crm\" }"), "{ secret = \"crm\" }");
}

/// Whatever `[alerts]` holds in place of its table, no message shows it: it may be the URL.
#[test]
fn mg_req_1124_1_the_value_of_alerts_is_never_shown() {
    let said = |project: &str| {
        let problems = problems_of(read(&[NAME, project].concat(), "kind = \"rest\"\n"));
        let shown = problems.iter().map(ToString::to_string);
        shown.collect::<Vec<_>>().join("\n")
    };
    let alerts = said("alerts = \"https://hooks.test/hunter2\"\n");
    assert!(
        alerts.contains("is not a table of `webhook` and `signing_key`"),
        "{alerts}"
    );
    assert!(!alerts.contains("hunter2"), "{alerts}");
    // The other keys are not secret, and a message shows their value.
    let other = said("strict_integrity = 3\n");
    assert!(other.contains("3 is not of type \"boolean\""), "{other}");
}
