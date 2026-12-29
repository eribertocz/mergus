//! Tests of the checks of the `[pii]` table of a source file (MG-REQ-1031.1, MG-REQ-1031.4,
//! MG-REQ-1031.5).

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{LayoutError, read_configuration};
use mergus_sim::SimFileSystem;
use mergus_source::{Severity, SourceProblem, check_sources};

const ROOT: &str = "/project";

const DATABASE: &str =
    "kind = \"database\"\nengine = \"postgresql\"\nconnection = { secret = \"erp\" }\n";

/// Reads a project whose one source `code/sources/erp.toml` holds `source`, then checks it. A
/// problem of `mergus-project` is returned as its code, any other failure as its message.
fn check(source: &str) -> Result<Vec<SourceProblem>, Vec<String>> {
    let fs = SimFileSystem::new();
    let root = Path::new(ROOT);
    let written = fs
        .create_dir_all(&root.join("code/sources"))
        .and_then(|()| fs.write(&root.join("code/project.toml"), b"name = \"sales\"\n"))
        .and_then(|()| fs.write(&root.join("code/sources/erp.toml"), source.as_bytes()));
    let failed = |message: String| vec![message];
    written.map_err(|error| failed(error.to_string()))?;
    match read_configuration(&fs, root) {
        Ok(configuration) => {
            check_sources(&fs, root, &configuration).map_err(|error| failed(error.to_string()))
        }
        Err(LayoutError::Invalid(problems)) => Err(problems
            .iter()
            .map(|problem| problem.code().to_owned())
            .collect()),
        Err(other) => Err(failed(other.to_string())),
    }
}

type Found = (&'static str, Severity, usize, String);

/// The `(code, severity, line, key)` of each problem of `source`; a failure to check it
/// gives one `(MG-0000, ...)` entry with its messages, which no assertion expects.
fn found(source: &str) -> Vec<Found> {
    match check(source) {
        Ok(problems) => problems
            .iter()
            .map(|p| (p.code(), p.severity(), p.line(), p.key()))
            .collect(),
        Err(messages) => vec![("MG-0000", Severity::Error, 0, messages.join("; "))],
    }
}

/// The message of the first problem of `source`, if any.
fn first_message(source: &str) -> Option<String> {
    check(source).ok()?.first().map(ToString::to_string)
}

#[test]
fn mg_req_1031_pii_keys_name_declared_tables() {
    let decided = format!(
        "{DATABASE}\n[tables.customers]\nkey = \"id\"\n\n[pii]\n\
         \"customers.email\" = \"pseudonymize\"\n\
         \"customers.phone\" = \"block\"\n\
         \"customers.notes\" = {{ allow = true, reason = \"support notes\" }}\n\
         \"customers.tax_id\" = {{ pseudonymize = \"digits\" }}\n\
         \"customers.city\" = {{ none = true, reason = \"not a person\" }}\n"
    );
    assert_eq!(found(&decided), Vec::new());
    // MG-REQ-0305.1: the column is written exactly as the table gives it.
    let free = format!(
        "{DATABASE}\n[tables.customers]\nkey = \"id\"\n\n[pii]\n\"customers.Nombre Cliente\" = \"block\"\n\
         \"customers.e.mail\" = \"block\"\n"
    );
    assert_eq!(found(&free), Vec::new());
    // MG-REQ-1031.1: a key that names no declared table is an error before any source is
    // read, with its own code.
    let unknown = format!(
        "{DATABASE}\n[tables.customers]\nkey = \"id\"\n\n[pii]\n\"orders.email\" = \"block\"\n"
    );
    assert_eq!(
        found(&unknown),
        [(
            "MG-1004",
            Severity::Error,
            9,
            "pii.\"orders.email\"".to_owned()
        )]
    );
    let message = first_message(&unknown).unwrap();
    assert!(
        message.contains("orders.email") && message.contains("`orders`"),
        "{message}"
    );
    // A decision is one of the four, `allow` and `none` with a reason; a key is
    // `<table>.<column>`.
    for wrong in [
        "\"customers.email\" = \"hide\"",
        "\"customers.email\" = { allow = true }",
        "\"customers.email\" = { none = true, reason = \"\" }",
        "\"customers.email\" = { pseudonymize = \"hash\" }",
        "\"customers\" = \"block\"",
    ] {
        let source = format!("{DATABASE}\n[tables.customers]\nkey = \"id\"\n\n[pii]\n{wrong}\n");
        assert!(check(&source).is_err(), "{wrong}");
    }
}

#[test]
fn mg_req_1031_pii_keeps_the_columns_mergus_needs() {
    // MG-REQ-1031.4: `block` or `pseudonymize` on the key, incremental or delete column is
    // an error before any source is read, naming the table, the column and its use.
    let table = format!(
        "{DATABASE}\n[tables.sales]\nkey = \"id\"\nincremental = \"updated_at\"\n\
         deletes = {{ column = \"removed\" }}\n\n[pii]\n"
    );
    for (decision, role) in [
        ("\"sales.id\" = \"block\"", "the key"),
        (
            "\"sales.updated_at\" = \"pseudonymize\"",
            "the incremental column",
        ),
        (
            "\"sales.removed\" = { pseudonymize = \"text\" }",
            "the delete column",
        ),
    ] {
        let source = format!("{table}{decision}\n");
        let problems = found(&source);
        assert_eq!(problems.len(), 1, "{decision}: {problems:?}");
        assert_eq!(problems[0].0, "MG-1006", "{decision}");
        assert_eq!(problems[0].1, Severity::Error);
        let message = first_message(&source).unwrap();
        assert!(
            message.contains(role) && message.contains("`sales`"),
            "{message}"
        );
    }
    // `allow` and `none` keep the real values.
    let kept = format!(
        "{table}\"sales.id\" = {{ none = true, reason = \"an id\" }}\n\
         \"sales.updated_at\" = {{ allow = true, reason = \"a date\" }}\n"
    );
    assert_eq!(found(&kept), Vec::new());
}

#[test]
fn mg_req_1031_pii_needs_a_copied_source() {
    // MG-REQ-1031.5: `block` or `pseudonymize` on a source not copied into raw is an error,
    // with the fix to copy it.
    let decided = "\n[tables.customers]\nkey = \"id\"\n\n[pii]\n\"customers.email\" = \"block\"\n";
    for setting in ["raw = false\n", "mode = \"connect\"\n", "mode = \"live\"\n"] {
        let source = format!("{DATABASE}{setting}{decided}");
        // A `connect` or `live` source may also refuse its engine (MG-REQ-0409).
        let problems = check(&source).unwrap();
        let pii: Vec<&SourceProblem> = problems
            .iter()
            .filter(|problem| problem.key().starts_with("pii."))
            .collect();
        assert_eq!(pii.len(), 1, "{setting}: {problems:?}");
        assert_eq!(pii[0].code(), "MG-1007", "{setting}");
        let message = pii[0].to_string();
        assert!(
            message.contains("mode = \"copy\"") && message.contains("raw = true"),
            "{message}"
        );
    }
    let allowed = format!(
        "{DATABASE}raw = false\n\n[tables.customers]\nkey = \"id\"\n\n[pii]\n\
         \"customers.email\" = {{ allow = true, reason = \"support\" }}\n"
    );
    assert_eq!(found(&allowed), Vec::new());
}

/// A copied files source.
const FILES: &str = "kind = \"files\"\nlocation = \"data\"\n";

#[test]
fn mg_req_1031_pii_keys_name_declared_tables_of_files() {
    // A files source takes `[pii]` with the same keys and decisions as a database source.
    let table = format!(
        "{FILES}\n[tables.customers]\npath = \"customers/*.csv\"\nformat = \"csv\"\nkey = \"id\"\n\n[pii]\n"
    );
    let decided = format!(
        "{table}\"customers.email\" = \"pseudonymize\"\n\
         \"customers.phone\" = \"block\"\n\
         \"customers.notes\" = {{ allow = true, reason = \"support notes\" }}\n\
         \"customers.tax_id\" = {{ pseudonymize = \"digits\" }}\n\
         \"customers.city\" = {{ none = true, reason = \"not a person\" }}\n"
    );
    assert_eq!(found(&decided), Vec::new());
    // MG-REQ-1031.1: a key that names no declared table is `MG-1004`.
    let unknown = format!("{table}\"orders.email\" = \"block\"\n");
    assert_eq!(
        found(&unknown),
        [(
            "MG-1004",
            Severity::Error,
            10,
            "pii.\"orders.email\"".to_owned()
        )]
    );
    // MG-REQ-1031.4: the key keeps its real values.
    let key = format!("{table}\"customers.id\" = \"block\"\n");
    assert_eq!(found(&key)[0].0, "MG-1006");
}
