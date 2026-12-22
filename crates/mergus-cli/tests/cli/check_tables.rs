//! MG-REQ-0806 through the real binary: the tests of a model as TOML tables, the errors and the
//! warning of the deprecated list, and `migrate --project`, which rewrites it.

use crate::new_rows_run::{can_publish, in_shop};
use crate::standard_values::{
    fingerprints, folder, found, manifest, mergus, project, published, read, validated,
};
use crate::support::run;

const LIST: &str = "[orders] # sales
owner = \"team\"
checks = [
  \"not_null(id)\", # the key
  \"unique(id)\",
  # money
  \"range(amount, min=0, max=10)\",
  \"warn expr('amount > 1')\",
] # tests
tags = [\"daily\"] # last

# next
[all]
checks = [\"freshness(day, max=1d)\", \"freshness(day, max=2d)\"]
";

const TABLES: &str = "[orders] # sales
owner = \"team\"
tags = [\"daily\"] # last

[orders.checks]
# the key
# money
# tests
not_null = [\"id\"]
unique = [\"id\"]
expect = [\"amount IS NULL OR amount BETWEEN 0 AND 10\"]

[orders.warnings]
expect = [\"amount > 1\"]

# next
[all]
checks = [\"freshness(day, max=1d)\", \"freshness(day, max=2d)\"]
";

#[test]
fn mg_req_0806_checks_as_tables() {
    errors_are_reported_when_the_project_is_validated();
    let root = project("check-tables", LIST);
    let before = fingerprints(&root);
    let (events, code) = mergus(&root, &["validate", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    let warned = found(&events);
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert_eq!((warned[0].0.as_str(), warned[0].2), ("MG-0807", 3));
    assert!(
        warned[0]
            .3
            .contains("`[orders.checks]` with `not_null = [\"id\"]; unique = [\"id\"]"),
        "{}",
        warned[0].3
    );
    // A list the tables cannot hold stays as it is, and `migrate` names its entries.
    let (events, code) = mergus(&root, &["migrate", "--project", "--json"]);
    assert_eq!(code, Some(0), "{events:?}");
    assert_eq!(
        events[0]["changed"],
        serde_json::json!(["models/mergus.toml"])
    );
    assert_eq!(events.len(), 1, "{events:?}");
    let left = events[0]["left"].as_array().unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    let left = left[0].as_str().unwrap();
    assert!(left.contains("`freshness(day, max=1d)`"), "{left}");
    assert_eq!(read(&folder(&root)), TABLES);
    let (events, code) = mergus(&root, &["validate", "--json"]);
    let warned = found(&events);
    assert_eq!((warned.len(), code), (1, Some(0)), "{warned:?}");
    assert!(
        warned[0]
            .3
            .contains("`freshness(day, max=1d)`, `freshness(day, max=2d)`"),
        "{}",
        warned[0].3
    );
    // MG-REQ-0806.8: both forms give the same fingerprint.
    assert_eq!(fingerprints(&root), before);
    lists_out_of_a_header();
}

/// A list in an inline table, with dotted keys, or in a file that ends with it.
#[cfg(test)]
fn lists_out_of_a_header() {
    for (list, tables) in [
        (
            "orders = { checks = [\"unique(id)\", \"warn unique(amount)\"], owner = \"a\" }\n",
            "orders = { checks = { unique = [\"id\"] }, warnings = { unique = [\"amount\"] }, \
             owner = \"a\" }\n",
        ),
        (
            "orders.checks = [\"unique(id)\", \"warn unique(amount)\"] # why\norders.owner = \"a\"\n",
            "orders.checks = { unique = [\"id\"] } # why\n\
             orders.warnings = { unique = [\"amount\"] }\norders.owner = \"a\"\n",
        ),
        (
            "[orders]\r\nchecks = [\"unique(id)\"]",
            "[orders]\r\n\r\n[orders.checks]\r\nunique = [\"id\"]\r\n",
        ),
        ("[orders]\nchecks = []\n", "[orders]\n"),
    ] {
        let root = project("check-lists", list);
        let before = fingerprints(&root);
        let (events, code) = mergus(&root, &["migrate", "--project", "--json"]);
        assert_eq!(code, Some(0), "{events:?}");
        assert_eq!(read(&folder(&root)), tables);
        assert_eq!(validated(&root), (Vec::new(), Some(0)), "{tables}");
        assert_eq!(fingerprints(&root), before, "{tables}");
    }
}

/// MG-REQ-0806.7: the errors of the tests, in both forms, are those of `validate`, and stop a
/// `plan`.
#[cfg(test)]
fn errors_are_reported_when_the_project_is_validated() {
    let list = "[orders]\nchecks = [\n\"not_nul(id)\",\n\"range(amount)\",\n\
                \"expr('now() > day')\",\n\"expr('id IN (SELECT 1)')\",\n]\n";
    let tables = "[orders.checks]\nunique = [\"Order Id\"]\nexpect = [\n\"now() > day\",\n\
                  \"id IN (SELECT 1)\",\n]\n";
    let expected = |found: &[(&str, u64)]| -> Vec<(String, u64)> {
        found
            .iter()
            .map(|(code, line)| ((*code).to_owned(), *line))
            .collect()
    };
    let in_list = expected(&[
        ("MG-0801", 2),
        ("MG-0802", 2),
        ("MG-0803", 2),
        ("MG-0806", 2),
    ]);
    let in_tables = expected(&[("MG-0802", 2), ("MG-0803", 4), ("MG-0806", 5)]);
    for (text, errors) in [(list, in_list), (tables, in_tables)] {
        let root = project("check-errors", text);
        for command in ["validate", "plan", "run"] {
            let (events, code) = mergus(&root, &[command, "--json"]);
            assert_eq!(code, Some(1), "{command}: {events:?}");
            let places = found(&events).into_iter();
            let places: Vec<(String, u64)> = places
                .filter(|(code, ..)| code != "MG-0807")
                .map(|(code, _, line, _)| (code, line))
                .collect();
            assert_eq!(places, errors, "{command}");
        }
    }
}

/// MG-REQ-0806.6: both forms block and publish the same data.
#[test]
fn mg_req_0806_both_forms_block_the_same_data() {
    if !can_publish() {
        return;
    }
    for (name, text) in [
        (
            "blocked-list",
            "[orders]\nchecks = [\"range(amount, min=0)\", \"warn unique(amount)\"]\n",
        ),
        (
            "blocked-tables",
            "[orders.checks]\nexpect = [\"amount IS NULL OR amount >= 0\"]\n\
             [orders.warnings]\nunique = [\"amount\"]\n",
        ),
    ] {
        let root = published(
            name,
            "INSERT INTO orders VALUES (1, 10), (2, NULL), (3, 10)",
            text,
        );
        let (events, code, stderr) = run(&root, &[]);
        assert_eq!(code, Some(0), "{name}: {events:?}\n{stderr}");
        let before = manifest(&root).manifest_id.to_string();
        in_shop(&root, &["UPDATE orders SET amount = -1 WHERE order_id = 2"]);
        let (events, code, stderr) = run(&root, &[]);
        assert_eq!(code, Some(2), "{name}: {events:?}\n{stderr}");
        let codes: Vec<String> = found(&events).into_iter().map(|(code, ..)| code).collect();
        assert!(codes.contains(&"MG-0804".to_owned()), "{name}: {codes:?}");
        assert_eq!(manifest(&root).manifest_id.to_string(), before, "{name}");
    }
}
