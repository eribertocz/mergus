//! MG-REQ-0806: the tests of a model as the tables `checks` and `warnings` of a folder
//! `mergus.toml`, and where the deprecated list is written.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{
    Effective, LayoutError, ModelOptions, Origin, Section, Setting, check_lists, read_layout,
    read_model_options,
};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

const ROOT: &str = "/project";

/// The options of the model `orders`, whose folder file holds `text`.
#[cfg(test)]
fn orders(text: &str) -> Result<ModelOptions, LayoutError> {
    let fs = SimFileSystem::new();
    let models = Path::new(ROOT).join("models");
    fs.create_dir_all(&models)?;
    fs.write(&models.join("orders.sql"), b"")?;
    fs.write(&models.join("mergus.toml"), text.as_bytes())?;
    let layout = read_layout(&fs, Path::new(ROOT))?;
    Ok(read_model_options(&fs, Path::new(ROOT), &layout)?.remove(0))
}

/// Each item of `option`, and its line.
#[cfg(test)]
fn items(model: &ModelOptions, option: &str) -> Vec<(Value, usize)> {
    let settings: &[Setting] = match model.options.get(option) {
        Some(Effective::List(settings)) => settings,
        _ => &[],
    };
    settings
        .iter()
        .map(|setting| match &setting.origin {
            Origin::File { line, .. } => (setting.value.clone(), *line),
            _ => (setting.value.clone(), 0),
        })
        .collect()
}

const TABLES: &str = "[all.checks]
not_null = [\"*_id\"]
[orders.checks]
not_null = [
  \"*_id\",
  \"day\",
]
unique = [\"id\", [\"country\", \"day\"]]
accepted_values = { status = [\"paid\", 1, true] }
relationship.customer_id = [\"customers.id\", \"people.id\"]
row_count_change = 20
[orders.warnings]
expect = [\"amount >= 0\"]
freshness = { day = \"6 hours\" }
";

#[test]
fn mg_req_0806_checks_as_tables() {
    let model = orders(TABLES).unwrap();
    let mut checks = items(&model, "checks");
    checks.sort_by_key(|(value, line)| (*line, value.to_string()));
    assert_eq!(
        checks,
        [
            // One test, though two levels write it: the most specific one gives its place.
            (json!({ "not_null": "*_id" }), 5),
            (json!({ "not_null": "day" }), 6),
            (json!({ "unique": "id" }), 8),
            (json!({ "unique": ["country", "day"] }), 8),
            (
                json!({ "accepted_values": { "status": ["paid", 1, true] } }),
                9
            ),
            (
                json!({ "relationship": { "customer_id": "customers.id" } }),
                10
            ),
            (
                json!({ "relationship": { "customer_id": "people.id" } }),
                10
            ),
            (json!({ "row_count_change": 20 }), 11),
        ]
    );
    let mut warnings = items(&model, "warnings");
    warnings.sort_by_key(|(_, line)| *line);
    assert_eq!(
        warnings,
        [
            (json!({ "expect": "amount >= 0" }), 13),
            (json!({ "freshness": { "day": "6 hours" } }), 14),
        ]
    );
    // MG-REQ-0806.1: `warnings` has no default, so a model without tests stays as it was.
    let none = orders("[orders]\nowner = \"team\"\n").unwrap();
    assert_eq!(items(&none, "checks"), []);
    assert!(!none.options.contains_key("warnings"));
    wrong_tables();
}

/// Wrong lines of `[orders.checks]`: the code and the key of the error, and the key it suggests.
const WRONG: [(&str, &str, &str, Option<&str>); 9] = [
    (
        "not_nul = [\"id\"]",
        "MG-0304",
        "orders.checks.not_nul",
        Some("not_null"),
    ),
    ("range = [\"id\"]", "MG-0304", "orders.checks.range", None),
    (
        "not_null = \"id\"",
        "MG-0305",
        "orders.checks.not_null",
        None,
    ),
    (
        "not_null = [\"\"]",
        "MG-0305",
        "orders.checks.not_null[0]",
        None,
    ),
    ("unique = [1]", "MG-0305", "orders.checks.unique[0]", None),
    (
        "accepted_values = { a = \"x\" }",
        "MG-0305",
        "orders.checks.accepted_values.a",
        None,
    ),
    (
        "relationship = { a = 1 }",
        "MG-0305",
        "orders.checks.relationship.a",
        None,
    ),
    (
        "row_count_change = -1",
        "MG-0305",
        "orders.checks.row_count_change",
        None,
    ),
    (
        "row_count_change = \"5%\"",
        "MG-0305",
        "orders.checks.row_count_change",
        None,
    ),
];

#[cfg(test)]
fn wrong_tables() {
    for (text, code, key, suggestion) in WRONG {
        let Err(LayoutError::Invalid(found)) = orders(&format!("[orders.checks]\n{text}\n")) else {
            panic!("{text} is valid");
        };
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        assert_eq!(
            (found[0].code(), found[0].key()),
            (code, Some(key)),
            "{text}"
        );
        assert_eq!(found[0].line(), Some(2), "{text}");
        if let Some(suggestion) = suggestion {
            let message = found[0].to_string();
            assert!(message.contains(&format!("`{suggestion}`")), "{message}");
        }
    }
    let warnings = orders("[orders]\nwarnings = [\"not_null(id)\"]\n");
    assert!(matches!(warnings, Err(LayoutError::Invalid(found)) if found[0].code() == "MG-0305"));
}

#[test]
fn mg_req_0806_6_lists_are_found() {
    let text = "[orders]\nchecks = [\n  \"not_null(id)\", # why\n  'unique(id)',\n]\ntags = [\"b\"]\nowner = \"a\"\n\
                [orders.pii]\nx = { none = true, reason = \"r\" }\n[orders.warnings]\n\
                expect = [\"a\"]\n[all]\nchecks = []\n";
    let found = check_lists("m.toml", text);
    assert_eq!(found.len(), 2, "{found:?}");
    let list = &found[0];
    assert_eq!(
        (list.model.as_str(), list.line, list.has_warnings),
        ("orders", 2, true)
    );
    assert_eq!(list.entries, ["not_null(id)", "unique(id)"]);
    let spans: Vec<&str> = list
        .entry_spans
        .iter()
        .map(|span| &text[span.clone()])
        .collect();
    assert_eq!(spans, ["\"not_null(id)\"", "'unique(id)'"]);
    assert!(text[list.span.clone()].starts_with("[\n") && text[list.span.clone()].ends_with(']'));
    let Section::Header(end) = list.section else {
        panic!("{:?}", list.section);
    };
    assert!(text[..end].ends_with("owner = \"a\""), "{}", &text[..end]);
    assert_eq!((found[1].model.as_str(), found[1].line), ("all", 13));
    assert!(!found[1].has_warnings);

    let inline = check_lists("m.toml", "orders = { checks = [\"unique(id)\"] }\n");
    assert_eq!(inline[0].section, Section::Inline);
    let dotted = check_lists("m.toml", "orders.checks = [\"unique(id)\"]\n");
    assert_eq!(dotted[0].section, Section::Dotted);
    assert_eq!(check_lists("m.toml", TABLES), []);
    assert_eq!(check_lists("m.toml", "[orders"), []);
}
