//! MG-REQ-0712: gold holds the result of the plan, whichever run computed it.

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{diagnosed, gold_project, manifest, model, passes};
use crate::new_rows_run::can_publish;
use crate::support::{mergus, write};

/// The rows of the table `gold.sales.<name>` the current manifest names.
#[cfg(test)]
fn rows(root: &std::path::Path, name: &str) -> Option<i64> {
    let name = format!("gold.sales.{name}");
    let tables = manifest(root).tables;
    tables.iter().find(|it| it.name == name)?.row_count
}

const ROWS: &str = "SELECT unnest([1, 2, 3]) AS id";

#[test]
fn mg_req_0712_a_result_of_a_run_that_failed_is_published_by_the_next() {
    if !can_publish() {
        return;
    }
    let models = [
        ("feed.sql", "SELECT 1 AS id"),
        ("gold/sales/a.sql", "SELECT id FROM feed"),
        ("gold/sales/b.sql", "SELECT 1 AS id"),
        (
            "gold/sales/mergus.toml",
            "[b]\nchecks = { not_null = [\"id\"] }\n",
        ),
    ];
    let root = gold_project("failed-then-good", &models);
    passes(&root, &["run", "--json"]);
    // The definition of `a` stays: only its result changes.
    write(&model(&root, "feed.sql"), ROWS);
    write(&model(&root, "gold/sales/b.sql"), "SELECT NULL::INT AS id");
    let (events, code, _) = mergus(&root, &["run", "--json"]);
    assert_eq!(code, Some(2), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-0804");
    assert_eq!(rows(&root, "a"), Some(1));
    write(&model(&root, "gold/sales/b.sql"), "SELECT 2 AS id");
    passes(&root, &["run", "--json"]);
    assert_eq!(rows(&root, "a"), Some(3));
}

#[test]
fn mg_req_0712_a_run_after_a_rollback_publishes_the_result_of_its_plan() {
    if !can_publish() {
        return;
    }
    let incremental = "[a]\nrefresh = \"incremental\"\nlookback = 0\n\
                       partition_by = \"date_trunc('day', day)\"\n";
    let period = "SELECT id, day FROM feed WHERE day >= $period_start AND day < $period_end";
    for (name, options, text) in [
        ("whole", "", "SELECT id, day FROM feed"),
        ("by-period", incremental, period),
    ] {
        let feed = "SELECT 1 AS id, DATE '2026-03-01' AS day";
        let models = [
            ("feed.sql", feed),
            ("gold/sales/a.sql", text),
            ("gold/sales/mergus.toml", options),
        ];
        let root = gold_project(&format!("rolled-back-{name}"), &models);
        passes(&root, &["run", "--json"]);
        let more = "SELECT unnest([1, 2, 3]) AS id, DATE '2026-03-01' AS day";
        write(&model(&root, "feed.sql"), more);
        passes(&root, &["run", "--json"]);
        assert_eq!(rows(&root, "a"), Some(3), "{name}");
        passes(&root, &["rollback", "prod", "--yes", "--json"]);
        assert_eq!(rows(&root, "a"), Some(1), "{name}");
        passes(&root, &["run", "--json"]);
        assert_eq!(rows(&root, "a"), Some(3), "{name}");
        // Nothing changed: the table is not written again.
        let before = manifest(&root);
        passes(&root, &["run", "--json"]);
        assert_eq!(manifest(&root).tables, before.tables, "{name}");
    }
}

#[test]
fn mg_req_0712_an_entry_without_a_fingerprint_is_written_once() {
    if !can_publish() {
        return;
    }
    let root = gold_project("no-fingerprint", &[("gold/sales/a.sql", ROWS)]);
    passes(&root, &["run", "--json"]);
    let first = manifest(&root);
    assert!(first.tables[0].fingerprint.is_some());
    // `fingerprint` is an optional member of an entry of the manifest.
    let path = root
        .join("gold")
        .join("catalog")
        .join("manifests")
        .join(format!("{}.json", first.manifest_id));
    let text = String::from_utf8(RealFileSystem.read(&path).unwrap()).unwrap();
    let mut older: serde_json::Value = serde_json::from_str(&text).unwrap();
    older["tables"][0]
        .as_object_mut()
        .unwrap()
        .remove("fingerprint");
    write(&path, &mergus_contracts::canonical_json(&older));
    passes(&root, &["run", "--json"]);
    let second = manifest(&root);
    assert_eq!(second.tables[0].fingerprint, first.tables[0].fingerprint);
    passes(&root, &["run", "--json"]);
    assert_eq!(manifest(&root).tables, second.tables);
}
