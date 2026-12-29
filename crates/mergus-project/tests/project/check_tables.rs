//! MG-REQ-0806: the tests of a model as the tables `checks` and `warnings` of a folder
//! `mergus.toml`, and the refusal of a list.

use std::path::Path;

use mergus_ports::FileSystem;
use mergus_project::{
    Effective, LayoutError, ModelOptions, Origin, Setting, read_layout, read_model_options,
};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

const ROOT: &str = "/project";

/// The options of the model `orders`, whose folder file holds `text`.
#[cfg(test)]
fn orders(text: &str) -> Result<ModelOptions, LayoutError> {
    let fs = SimFileSystem::new();
    let models = Path::new(ROOT).join("code/models");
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
    lists();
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
}

/// MG-REQ-1546.1: a list, the form of a former version, is one invalid value whose error shows
/// the table.
#[cfg(test)]
fn lists() {
    for (text, key, line) in [
        (
            "[orders]\nchecks = [\"not_null(id)\", \"unique(id)\"]\n",
            "orders.checks",
            2,
        ),
        ("[orders]\nchecks = []\n", "orders.checks", 2),
        (
            "[orders]\nowner = \"a\"\nwarnings = [\"not_null(id)\"]\n",
            "orders.warnings",
            3,
        ),
        ("all.checks = \"not_null(id)\"\n", "all.checks", 1),
    ] {
        let Err(LayoutError::Invalid(found)) = orders(text) else {
            panic!("{text} is valid");
        };
        assert_eq!(found.len(), 1, "{text}: {found:?}");
        let place = (found[0].code(), found[0].line(), found[0].key());
        assert_eq!(place, ("MG-0305", Some(line), Some(key)), "{text}");
        let message = found[0].to_string();
        for part in [
            "`code/models/mergus.toml`",
            "`[<model>.checks]`",
            "`not_null = [\"id\"]`",
        ] {
            assert!(message.contains(part), "{message}");
        }
    }
}
