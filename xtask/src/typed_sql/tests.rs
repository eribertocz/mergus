//! The tests of the `typed-sql` check.

use super::{EXTERNAL, PORT, QUOTE, TYPE, TYPED_SQL, findings};
use crate::content::File;
use crate::content::tests::repository_findings;

/// The findings of a file at `path` holding `text`, as `<line>: <message>`.
fn found(path: &str, text: &str) -> Vec<String> {
    let file = File {
        path: path.to_owned(),
        text: Some(text.to_owned()),
    };
    findings(&file)
        .iter()
        .map(|finding| format!("{}: {}", finding.line, finding.message))
        .collect()
}

const OTHER: &str = "crates/mergus-ops/src/other.rs";

/// Checks that `text` in a file of the library has one finding, on `line`, of `rule`.
fn refused(text: &str, line: usize, rule: &str) {
    let found = found(OTHER, text);
    assert_eq!(found.len(), 1, "{text}: {found:?}");
    assert!(found[0].starts_with(&format!("{line}: ")), "{found:?}");
    assert!(found[0].contains(rule), "{found:?}");
}

#[test]
fn mg_req_0151_this_repository_passes() {
    assert_eq!(repository_findings(TYPED_SQL), Vec::<String>::new());
}

#[test]
fn mg_req_0151_only_the_macro_builds_from_constant_text() {
    refused(
        "\nlet a = SqlText::constant(TEXT);",
        2,
        "`SqlText::constant`",
    );
    refused("SqlText::compose(TEXT, &[])", 1, "`SqlText::compose`");
    assert!(found(TYPE, "SqlText::constant(TEXT)").is_empty());
    // Tests too: they show how the code is used.
    let test = "crates/mergus-ops/tests/ops/store.rs";
    assert_eq!(found(test, "SqlText::constant(TEXT)").len(), 1);
    let clean = "let a = SqlText::join(parts, &sql!(\", \")); constant(b); Other::compose(c)";
    assert!(found(OTHER, clean).is_empty());
}

#[test]
fn mg_req_0151_external_text_enters_in_the_listed_files() {
    let text = "fn f() { SqlText::external(text) }";
    refused(text, 1, "MG-REQ-0151.3");
    for (path, _) in EXTERNAL {
        assert!(found(path, text).is_empty(), "{path}");
        let stale = found(path, "fn f() {}");
        assert_eq!(stale.len(), usize::from(path != TYPE), "{path}: {stale:?}");
    }
    for tests in [
        "crates/mergus-ops/tests/ops/store.rs",
        "crates/mergus-ports/src/real/database/tests.rs",
        "crates/mergus-ports/src/real/database/sandbox_tests.rs",
        "crates/mergus-cli/benches/performance.rs",
    ] {
        assert!(found(tests, text).is_empty(), "{tests}");
        // The first token of a file of tests is one of its tests too.
        assert!(
            found(tests, "SqlText::external(text);").is_empty(),
            "{tests}"
        );
    }
    let module = "#[cfg(test)]\nmod tests { fn f() { SqlText::external(text) } }";
    assert!(found(OTHER, module).is_empty());
    let declared = "#[cfg(test)]\nmod tests;\nfn f() { SqlText::external(text) }";
    refused(declared, 3, "MG-REQ-0151.3");
}

#[test]
fn mg_req_0151_the_port_takes_no_statement_as_text() {
    for parameter in ["sql: &str", "sql: String", "script: Option<&str>"] {
        let text = format!("fn run(&self,\n{parameter}, count: usize);");
        let found = found(PORT, &text);
        assert_eq!(found.len(), 1, "{parameter}: {found:?}");
        assert!(found[0].starts_with("2: "), "{found:?}");
        assert!(found[0].contains("MG-REQ-0151.2"), "{found:?}");
    }
    let clean = "fn run(&self, sql: &SqlText, schema: Option<&str>, table: &str) -> String; \
                 enum Value { Text(String) }";
    assert!(found(PORT, clean).is_empty());
    assert!(found(OTHER, "fn run(sql: &str);").is_empty());
}

#[test]
fn mg_req_0151_the_waiver_is_refused() {
    let text = concat!(
        "fn f() {\n    // sql:",
        " identifiers quoted by quote_identifier\n}"
    );
    refused(text, 2, "MG-REQ-0151.3");
    assert!(found(OTHER, "// the sql: identifiers quoted by a function").is_empty());
}

#[test]
fn mg_req_0152_quoting_outside_the_module_fails() {
    for text in [
        "name.replace('\"', \"\\\"\\\"\")",
        "name.replace(\"\\\"\", \"\\\"\\\"\")",
        "name.replace('\"', r#\"\"\"\"#)",
        "name.replace('\\'', \"''\")",
        "format!(\"'{text}'\")",
        "format!(\"'{}'\", text)",
        "sql!(\"SELECT '{text}'\", text)",
        "sql!(\"SELECT '{_text}'\", _text)",
        "sql!(\n\"SELECT 1 AS \\\"{name}\\\"\", name)",
        "sql!(r#\"SELECT 1 AS \"{name}\"\"#, name)",
    ] {
        let line = if text.contains('\n') { 2 } else { 1 };
        refused(text, line, "MG-REQ-0152");
        assert!(found(QUOTE, &["SqlText::external(a);", text].concat()).is_empty());
    }
}

#[test]
fn mg_req_0152_other_text_passes() {
    for text in [
        "name.replace(\"\\\"\\\"\", \"\\\"\")",
        "name.replace('a', \"\")",
        "replace(a, b)",
        "format!(\"the name '{name}' is taken\")",
        "format!(\"'{a}' and '{b}'\")",
        "sql!(\"SELECT {name}, 'x' FROM {table} WHERE a = 'b'\", name, table)",
        "sql!(\"SELECT {{'a': 1}}\")",
        "sql!(\"SELECT '{1}', '{}'\")",
        "other(\"\\\"{name}\\\"\")",
    ] {
        assert_eq!(found(OTHER, text), Vec::<String>::new(), "{text}");
    }
    let toml = File {
        path: "a.toml".to_owned(),
        text: Some("SqlText::constant(TEXT)".to_owned()),
    };
    assert!(findings(&toml).is_empty());
}
