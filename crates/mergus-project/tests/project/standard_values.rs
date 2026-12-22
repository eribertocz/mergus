//! MG-REQ-0384: durations, windows and delete columns in standard syntax, and their
//! deprecated forms, in the three kinds of files.

use std::path::Path;
use std::time::Duration;

use mergus_ports::FileSystem;
use mergus_project::{
    ConfigKind, LayoutError, ProjectError, deprecated_values, parse_wall_time, read_configuration,
    read_layout, read_model_options,
};
use mergus_sim::SimFileSystem;

/// Reads a project whose file of `kind` holds `text`.
#[cfg(test)]
fn read(kind: ConfigKind, text: &str) -> Result<(), LayoutError> {
    let fs = SimFileSystem::new();
    let root = Path::new("/project");
    fs.create_dir_all(&root.join("sources"))?;
    fs.create_dir_all(&root.join("models"))?;
    fs.write(&root.join("models/orders.sql"), b"")?;
    fs.write(&root.join("project.toml"), b"name = \"sales\"\n")?;
    let path = match kind {
        ConfigKind::Project => "project.toml",
        ConfigKind::Source => "sources/erp.toml",
        ConfigKind::Folder => "models/mergus.toml",
    };
    fs.write(&root.join(path), text.as_bytes())?;
    if kind == ConfigKind::Project {
        let table = "[tables.sales]\nkey = \"id\"\nincremental = \"at\"\n";
        let source = format!("{DATABASE}{table}");
        fs.write(&root.join("sources/erp.toml"), source.as_bytes())?;
    }
    read_configuration(&fs, root)?;
    let layout = read_layout(&fs, root)?;
    read_model_options(&fs, root, &layout).map(|_| ())
}

/// The problems of `text`, a file of `kind`; none when valid.
#[cfg(test)]
fn problems(kind: ConfigKind, text: &str) -> Vec<ProjectError> {
    match read(kind, text) {
        Ok(()) => Vec::new(),
        Err(LayoutError::Invalid(problems)) => problems,
        Err(other) => panic!("{other}"),
    }
}

/// The one problem of `text`: its code, line, key and message.
#[cfg(test)]
fn one(kind: ConfigKind, text: &str) -> (&'static str, Option<usize>, String, String) {
    let found = problems(kind, text);
    assert_eq!(found.len(), 1, "{text}: {found:?}");
    let problem = &found[0];
    let key = problem.key().unwrap_or_default().to_owned();
    (problem.code(), problem.line(), key, problem.to_string())
}

const DATABASE: &str = "kind = \"database\"\nconnection = { secret = \"crm\" }\n";
const FILES: &str = "kind = \"files\"\nlocation = \"data/crm\"\n";

#[test]
fn mg_req_0384_standard_values() {
    valid_values();
    invalid_durations();
    invalid_windows();
    invalid_deletes();
    deprecated_forms();
}

#[cfg(test)]
fn valid_values() {
    let project = "name = \"sales\"\n[limits]\nwall_time = \"1 hour 30 minutes\"\n\
                   [[triggers]]\nname = \"erp\"\nsource = \"erp\"\nevery = \"90 seconds\"\n";
    assert_eq!(problems(ConfigKind::Project, project), []);
    let database = format!(
        "{DATABASE}retention = \"90 days\"\nquery_timeout = \"5 minutes\"\noverlap = \"1 day\"\n\
         window = {{ start = 22:00:00, end = 06:00:00 }}\n[tables.sales]\nkey = \"id\"\n\
         incremental = \"at\"\noverlap = \"2 hours\"\ndelete_window = \"30 days\"\n\
         deletes = {{ column = \"is_deleted\" }}\n"
    );
    assert_eq!(problems(ConfigKind::Source, &database), []);
    let files = format!(
        "{FILES}[tables.orders]\npath = \"*.csv\"\nformat = \"csv\"\nkey = \"id\"\n\
         deletes = {{ column = \"Is Deleted\" }}\n"
    );
    assert_eq!(problems(ConfigKind::Source, &files), []);
    let folder = "[orders]\nfresh = \"1 day 12 hours\"\nwall_time = \"45 seconds\"\n\
                  [orders.checks]\nfreshness = { day = \"6 hours\" }\n";
    assert_eq!(problems(ConfigKind::Folder, folder), []);
}

/// Any other duration is one `MG-0305` that shows the accepted form.
#[cfg(test)]
fn invalid_durations() {
    for value in [
        "\"6 weeks\"",
        "\"0 hours\"",
        "\"1.5 hours\"",
        "\"6 HOURS\"",
        "\"6  hours\"",
        "\"\"",
        "\"6 seconds\"",
        "\"6s\"",
        "\"6w\"",
        "6",
        "{ hours = 6 }",
        "[\"6 hours\"]",
    ] {
        let text = format!("[orders]\nfresh = {value}\n");
        let (code, line, key, message) = one(ConfigKind::Folder, &text);
        assert_eq!(
            (code, line, key.as_str()),
            ("MG-0305", Some(2), "orders.fresh"),
            "{value}"
        );
        assert!(message.contains("`\"1 day 12 hours\"`"), "{message}");
    }
    let limits = one(
        ConfigKind::Project,
        "name = \"a\"\n[limits]\nwall_time = \"6 weeks\"\n",
    );
    assert_eq!(
        (limits.0, limits.2.as_str()),
        ("MG-0305", "limits.wall_time")
    );
    assert!(limits.3.contains("`6 weeks` is not"), "{}", limits.3);
    assert!(limits.3.contains("`\"30 minutes\"`"), "{}", limits.3);
    // The other errors of the file stay.
    let two = problems(ConfigKind::Folder, "[orders]\nfresh = 6\nowner = 1\n");
    let keys: Vec<_> = two.iter().map(ProjectError::key).collect();
    assert_eq!(keys, [Some("orders.fresh"), Some("orders.owner")]);
    let freshness = "[orders.warnings]\nfreshness = { day = \"soon\" }\n";
    let (code, _, key, _) = one(ConfigKind::Folder, freshness);
    assert_eq!(
        (code, key.as_str()),
        ("MG-0305", "orders.warnings.freshness.day")
    );
}

/// Any other window is one `MG-0305`: its times are TOML local times with their seconds.
#[cfg(test)]
fn invalid_windows() {
    for value in [
        "\"22:00\"",
        "\"24:00-06:00\"",
        "{ start = 22:00:00 }",
        "{}",
        "{ start = \"22:00:00\", end = \"06:00:00\" }",
        "{ start = 22:00:00.5, end = 06:00:00 }",
        "{ start = 2026-01-01, end = 06:00:00 }",
        "{ start = 22:00:00, end = 06:00:00, zone = \"UTC\" }",
    ] {
        let (code, line, key, message) =
            one(ConfigKind::Source, &format!("{DATABASE}window = {value}\n"));
        assert_eq!(
            (code, line, key.as_str()),
            ("MG-0305", Some(3), "window"),
            "{value}"
        );
        assert!(
            message.contains("`{ start = 22:00:00, end = 06:00:00 }`"),
            "{message}"
        );
    }
}

/// Any other delete column is one `MG-0305`; `compare` is not for files.
#[cfg(test)]
fn invalid_deletes() {
    let source =
        |table: &str, value: &str| one(ConfigKind::Source, &format!("{table}deletes = {value}\n"));
    let database = format!("{DATABASE}[tables.sales]\n");
    for value in [
        "\"column\"",
        "\"column:\"",
        "{ column = \"\" }",
        "{ name = \"x\" }",
        "true",
    ] {
        let (code, _, key, message) = source(&database, value);
        assert_eq!(
            (code, key.as_str()),
            ("MG-0305", "tables.sales.deletes"),
            "{value}"
        );
        assert!(message.contains("`{ column = \"<name>\" }`"), "{message}");
    }
    let files = format!("{FILES}[tables.orders]\npath = \"*.csv\"\nformat = \"csv\"\n");
    let (code, _, key, message) = source(&files, "\"compare\"");
    assert_eq!((code, key.as_str()), ("MG-0305", "tables.orders.deletes"));
    assert!(message.contains("in files"), "{message}");
}

/// The deprecated forms are valid, and each is found with its place and its new form.
#[cfg(test)]
fn deprecated_forms() {
    let text = format!(
        "{DATABASE}window = \"22:00-06:30\" # night\noverlap = '2h'\n[tables.sales]\n\
         key = \"id\"\nincremental = \"at\"\ndeletes = \"column:it's \\\"gone\\\"\"\n\
         delete_window = \"1d\"\n[tables.lines]\nkey = \"id\"\ndeletes = \"compare\"\n"
    );
    assert_eq!(problems(ConfigKind::Source, &text), []);
    let found: Vec<(usize, String, String, &str)> =
        deprecated_values(ConfigKind::Source, "file.toml", &text)
            .into_iter()
            .map(|value| (value.line, value.key, value.form, &text[value.span]))
            .collect();
    let of =
        |line, key: &str, form: &str, written| (line, key.to_owned(), form.to_owned(), written);
    assert_eq!(
        found,
        [
            of(
                3,
                "window",
                "{ start = 22:00:00, end = 06:30:00 }",
                "\"22:00-06:30\""
            ),
            of(4, "overlap", "\"2 hours\"", "'2h'"),
            of(
                8,
                "tables.sales.deletes",
                "{ column = \"it's \\\"gone\\\"\" }",
                "\"column:it's \\\"gone\\\"\""
            ),
            of(9, "tables.sales.delete_window", "\"1 day\"", "\"1d\""),
        ]
    );
    let folder = "[orders]\nfresh = \"6h\"\nwall_time = \"045s\"\n[orders.checks]\n\
                  freshness = { day = \"1d\" }\n";
    let forms: Vec<String> = deprecated_values(ConfigKind::Folder, "mergus.toml", folder)
        .into_iter()
        .map(|value| value.form)
        .collect();
    assert_eq!(forms, ["\"6 hours\"", "\"45 seconds\"", "\"1 day\""]);
    for text in ["[orders", "[orders]\nfresh = \"6 hours\"\n"] {
        assert_eq!(deprecated_values(ConfigKind::Folder, "m.toml", text), []);
    }
    // A flag takes the short form alone, up to hours.
    let hours = Duration::from_secs(7_200);
    assert_eq!(parse_wall_time("2h"), Some(hours));
    assert_eq!(parse_wall_time("2 hours"), None);
    assert_eq!(parse_wall_time("2d"), None);
}
