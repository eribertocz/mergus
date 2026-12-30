//! MG-REQ-0806 through the real binary: the tests of a model as TOML tables and the errors of
//! what is none. The test that publishes skips when Menura or the DuckDB extensions are not
//! available and `CI` is unset; in CI it fails instead.

use std::path::{Path, PathBuf};

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::RealFileSystem;

use crate::new_rows_run::{can_publish, in_shop, orders_project, shop_source};
use crate::standard_values::{fingerprints, folder, found, mergus, project, validated};
use crate::support::{published_in, run, write};

/// Every test of a model that needs no other model, in both tables.
const TABLES: &str = "[orders.checks]
not_null = [\"*_id\", \"amount\"]
unique = [\"id\", [\"id\", \"amount\"]]
accepted_values = { amount = [1, 2] }
relationship = { id = \"orders.id\" }
expect = [\"amount BETWEEN 0 AND 10\"]

[orders.warnings]
row_count_change = 50
freshness = { day = \"1 day\" }
";

#[test]
fn mg_req_0806_checks_as_tables() {
    errors_are_reported_when_the_project_is_validated();
    let root = project("check-tables", TABLES);
    assert_eq!(validated(&root), (Vec::new(), Some(0)));
    let before = fingerprints(&root);
    // MG-REQ-0806.8: the order and the spacing of the items change no fingerprint.
    let spaced = TABLES.replace(
        "[\"id\", [\"id\", \"amount\"]]",
        "[[ \"id\", \"amount\" ],\n  \"id\"]",
    );
    write(&folder(&root), &spaced);
    assert_eq!(fingerprints(&root), before);

    // MG-REQ-1546.1: the list of texts of former versions is an error at its line, with the
    // tables to write.
    for (text, line) in [
        ("[orders]\nchecks = [\"not_null(id)\"]\n", 2),
        ("[orders]\nchecks = []\n", 2),
        ("orders.checks = [\"warn unique(amount)\"]\n", 1),
    ] {
        write(&folder(&root), text);
        let (events, code) = mergus(&root, &["validate", "--json"]);
        assert_eq!(code, Some(1), "{events:?}");
        let errors = found(&events);
        assert_eq!(errors.len(), 1, "{text}: {errors:?}");
        let (error, file, at, message) = &errors[0];
        assert_eq!(
            (error.as_str(), file.as_str(), *at),
            ("MG-0305", "code/models/mergus.toml", line)
        );
        assert!(message.contains("not_null = ["), "{message}");
    }
}

/// MG-REQ-0806.7: the errors of the tests are those of `validate`, and stop a `plan`.
#[cfg(test)]
fn errors_are_reported_when_the_project_is_validated() {
    let tables = "[orders.checks]\nunique = [\"Order Id\"]\nexpect = [\n\"now() > day\",\n\
                  \"id IN (SELECT 1)\",\n]\n";
    let expected = [("MG-0802", 2), ("MG-0803", 4), ("MG-0806", 5)];
    let expected = expected.map(|(code, line)| (code.to_owned(), line));
    let root = project("check-errors", tables);
    for command in ["validate", "plan", "run"] {
        let (events, code) = mergus(&root, &[command, "--json"]);
        assert_eq!(code, Some(1), "{command}: {events:?}");
        let places = found(&events).into_iter();
        let places: Vec<(String, u64)> = places.map(|(code, _, line, _)| (code, line)).collect();
        assert_eq!(places, expected, "{command}");
    }
}

/// The published manifest of `root`.
#[cfg(test)]
fn manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// A project that publishes `gold.sales.orders`, from the source rows `insert` adds, and `text`
/// in the folder file of the model.
#[cfg(test)]
fn published(name: &str, insert: &str, text: &str) -> PathBuf {
    let root = orders_project(name);
    shop_source(&root, "key = \"order_id\"\n");
    in_shop(
        &root,
        &[
            "CREATE TABLE orders (order_id BIGINT, amount BIGINT)",
            insert,
        ],
    );
    let file = root
        .join("code/models")
        .join("gold")
        .join("sales")
        .join("mergus.toml");
    write(&file, text);
    root
}

/// MG-REQ-0806.1: a test of `checks` that fails blocks the publication, and one of `warnings`
/// does not.
#[test]
fn mg_req_0806_1_the_tests_of_checks_block() {
    if !can_publish() {
        return;
    }
    let root = published(
        "blocked-tables",
        "INSERT INTO orders VALUES (1, 10), (2, NULL), (3, 10)",
        "[orders.checks]\nexpect = [\"amount IS NULL OR amount >= 0\"]\n\
         [orders.warnings]\nunique = [\"amount\"]\n",
    );
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let before = manifest(&root).manifest_id.to_string();
    in_shop(&root, &["UPDATE orders SET amount = -1 WHERE order_id = 2"]);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(2), "{events:?}\n{stderr}");
    let codes: Vec<String> = found(&events).into_iter().map(|(code, ..)| code).collect();
    assert!(codes.contains(&"MG-0804".to_owned()), "{codes:?}");
    assert_eq!(manifest(&root).manifest_id.to_string(), before);
}
