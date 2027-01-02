//! MG-REQ-0384: durations, windows and delete columns in standard syntax, and the refusal of any
//! other form, in the three kinds of files.

use std::path::Path;
use std::time::Duration;

use mergus_ports::FileSystem;
use mergus_project::{
    ConfigKind, LayoutError, ProjectError, parse_wall_time, read_configuration, read_layout,
    read_model_options,
};
use mergus_sim::SimFileSystem;

/// Reads a project whose file of `kind` holds `text`.
#[cfg(test)]
fn read(kind: ConfigKind, text: &str) -> Result<(), LayoutError> {
    let fs = SimFileSystem::new();
    let root = Path::new("/project");
    fs.create_dir_all(&root.join("code/sources"))?;
    fs.create_dir_all(&root.join("code/models"))?;
    for (path, text) in crate::declared::model("gold.orders").files() {
        fs.write(&root.join(path), text.as_bytes())?;
    }
    fs.write(&root.join("code/project.toml"), b"name = \"sales\"\n")?;
    let path = match kind {
        ConfigKind::Project => "code/project.toml",
        ConfigKind::Source => "code/sources/erp.toml",
        ConfigKind::Folder => "code/models/mergus.toml",
    };
    fs.write(&root.join(path), text.as_bytes())?;
    if kind == ConfigKind::Project {
        let table = "[tables.sales]\nkey = \"id\"\nincremental = \"at\"\n";
        let source = format!("{DATABASE}{table}");
        fs.write(&root.join("code/sources/erp.toml"), source.as_bytes())?;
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
    former_forms();
    flags_keep_the_short_form();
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
                  [orders.warnings]\nfreshness = { day = \"6 hours\" }\n";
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

/// A key written in a form of a former version, the key and the form its error shows.
type Former = (&'static str, &'static str, &'static str);

const DURATION: &str = "`\"6 hours\"`";
const SECONDS: &str = "`\"30 minutes\"`";

const OF_SOURCE: [Former; 4] = [
    ("retention = \"90d\"", "retention", DURATION),
    ("query_timeout = \"5m\"", "query_timeout", DURATION),
    ("overlap = '2h'", "overlap", DURATION),
    (
        "window = \"22:00-06:30\"",
        "window",
        "`{ start = 22:00:00, end = 06:00:00 }`",
    ),
];

const OF_TABLE: [Former; 3] = [
    ("overlap = \"2h\"", "tables.sales.overlap", DURATION),
    (
        "delete_window = \"1d\"",
        "tables.sales.delete_window",
        DURATION,
    ),
    (
        "deletes = \"column:gone\"",
        "tables.sales.deletes",
        "`{ column = \"<name>\" }`",
    ),
];

const OF_MODEL: [Former; 3] = [
    ("fresh = \"6h\"", "orders.fresh", DURATION),
    ("wall_time = \"45s\"", "orders.wall_time", SECONDS),
    (
        "warnings.freshness = { day = \"1d\" }",
        "orders.warnings.freshness.day",
        DURATION,
    ),
];

/// MG-REQ-0384.1, MG-REQ-1546.1: a form of a former version is one more invalid value, whose
/// error names the file, the line and the accepted form.
#[cfg(test)]
fn former_forms() {
    let database = format!("{DATABASE}\n");
    let table = format!("{DATABASE}[tables.sales]\nkey = \"id\"\nincremental = \"at\"\n");
    refused(ConfigKind::Source, "MG-0305", &database, &OF_SOURCE);
    refused(ConfigKind::Source, "MG-0305", &table, &OF_TABLE);
    refused(ConfigKind::Folder, "MG-0305", "[orders]\n", &OF_MODEL);
    let limit = ("wall_time = \"2h\"", "limits.wall_time", SECONDS);
    let limits = "name = \"a\"\n[limits]\n";
    refused(ConfigKind::Project, "MG-0305", limits, &[limit]);
    let every = ("every = \"5m\"", "triggers[0].every", "`5 minutes`");
    let trigger = "name = \"a\"\n[[triggers]]\nname = \"erp\"\nsource = \"erp\"\n";
    refused(ConfigKind::Project, "MG-0712", trigger, &[every]);
}

/// Checks that each of `forms`, after the text `before` of a file of `kind`, is the error `code`.
#[cfg(test)]
fn refused(kind: ConfigKind, code: &str, before: &str, forms: &[Former]) {
    let file = match kind {
        ConfigKind::Project => "`code/project.toml`",
        ConfigKind::Source => "`code/sources/erp.toml`",
        ConfigKind::Folder => "`code/models/mergus.toml`",
    };
    let last = before.matches('\n').count() + 1;
    for (written, key, accepted) in forms {
        let (found, line, at, message) = one(kind, &format!("{before}{written}\n"));
        assert_eq!((found, line, &*at), (code, Some(last), *key), "{written}");
        assert!(
            message.contains(file) && message.contains(accepted),
            "{message}"
        );
    }
}

/// A flag takes the short form alone, up to hours.
#[cfg(test)]
fn flags_keep_the_short_form() {
    let hours = Duration::from_secs(7_200);
    assert_eq!(parse_wall_time("2h"), Some(hours));
    assert_eq!(parse_wall_time("2 hours"), None);
    assert_eq!(parse_wall_time("2d"), None);
}

/// MG-REQ-0391.2: the parameters of a former version, of the project and of an environment.
#[test]
fn mg_req_0391_2_former_parameters_say_what_to_write() {
    for text in [
        "name = \"sales\"\n[parameters]\nlimit = 3\n",
        "name = \"sales\"\n[environments.dev.parameters]\nlimit = 3\n",
    ] {
        let (_, _, _, message) = one(ConfigKind::Project, text);
        assert!(message.contains("there are no parameters"), "{message}");
    }
}
