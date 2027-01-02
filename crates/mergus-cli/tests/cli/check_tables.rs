//! What stops a publication, through the real binary: what the declaration of a model says of its
//! rows, and what a folder file does not say. The test that publishes skips when Menura or the DuckDB extensions are not
//! available and `CI` is unset; in CI it fails instead.

use std::path::Path;

use mergus_catalog::CatalogStore;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_ports::real::RealFileSystem;
use mergus_sim::WrittenModel;

use crate::new_rows_run::{can_publish, in_shop, orders_project, shop_source};
use crate::standard_values::{fingerprints, folder, found, mergus, project, validated};
use crate::support::{declare, published_in, run, write};

/// What a folder file says of the health of a model.
const TABLES: &str = "[orders.warnings]
row_count_change = 50
freshness = { day = \"1 day\" }
";

/// MG-REQ-0391: a folder file says when a table is late or its rows change a lot, which is in no
/// fingerprint, and the tests of a model are what its declaration says.
#[test]
fn mg_req_0391_the_folder_file_has_warnings_and_no_checks() {
    let root = project("check-tables", TABLES);
    let columns = ["id: int32", "amount: int32", "day: date"];
    let orders = "SELECT 1 AS id, 1 AS amount, DATE '2026-01-01' AS day";
    let orders = WrittenModel::sql("intermediate.orders", &[], &columns, orders);
    declare(&root, &[orders]);
    assert_eq!(validated(&root), (Vec::new(), Some(0)));
    let before = fingerprints(&root);
    write(&folder(&root), &TABLES.replace("50", "10"));
    assert_eq!(fingerprints(&root), before);
    write(&folder(&root), "");
    assert_eq!(fingerprints(&root), before);

    for text in [
        "[orders.checks]\nunique = [\"id\"]\n",
        "[orders]\nchecks = [\"not_null(id)\"]\n",
        "orders.checks = [\"warn unique(amount)\"]\n",
    ] {
        write(&folder(&root), text);
        let (events, code) = mergus(&root, &["validate", "--json"]);
        assert_eq!(code, Some(1), "{events:?}");
        let errors = found(&events);
        assert_eq!(errors.len(), 1, "{text}: {errors:?}");
        let (error, file, at, message) = &errors[0];
        assert_eq!(
            (error.as_str(), file.as_str()),
            ("MG-0304", "code/models/mergus.toml")
        );
        assert!((1..=2).contains(at), "{at}");
        assert!(message.contains("`checks`"), "{message}");
    }
}

/// The published manifest of `root`.
#[cfg(test)]
fn manifest(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &published_in(root));
    let id = catalog.latest("prod").unwrap().expect("a manifest");
    serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap()
}

/// MG-REQ-0389, `T206` and `T207`: a result that breaks the `key` or a `required` column of its
/// declaration is not published.
#[test]
fn mg_req_0389_a_result_that_breaks_its_declaration_is_not_published() {
    if !can_publish() {
        return;
    }
    let root = orders_project("blocked-tables");
    shop_source(&root, "");
    let rows = "CREATE TABLE orders AS SELECT * FROM (VALUES (1::BIGINT, 10::BIGINT), (2, 20)) \
                AS t(order_id, amount)";
    in_shop(&root, &[rows]);
    let columns = ["order_id: int64", "amount: {type: int64, required: true}"];
    let sql = "SELECT order_id, amount FROM stg_orders";
    let inputs = ["intermediate.stg_orders"];
    let gold = WrittenModel::sql("gold.sales.orders", &inputs, &columns, sql);
    declare(&root, &[gold.with("key: [order_id]")]);
    let (events, code, stderr) = run(&root, &[]);
    assert_eq!(code, Some(0), "{events:?}\n{stderr}");
    let before = manifest(&root).manifest_id.to_string();
    for (broken, fixed, rule) in [
        (
            "INSERT INTO orders VALUES (3, NULL)",
            "DELETE FROM orders WHERE order_id = 3",
            "T206",
        ),
        (
            "INSERT INTO orders VALUES (2, 21)",
            "DELETE FROM orders WHERE amount = 21",
            "T207",
        ),
    ] {
        in_shop(&root, &[broken]);
        let (events, code, stderr) = run(&root, &[]);
        assert_eq!(code, Some(2), "{events:?}\n{stderr}");
        let errors: Vec<_> = events
            .iter()
            .filter(|event| event["type"] == "diagnostic" && event["severity"] == "error")
            .map(|event| (event["code"].as_str(), event["rule"].as_str()))
            .collect();
        assert_eq!(errors, [(Some("MG-0660"), Some(rule))], "{events:?}");
        assert_eq!(manifest(&root).manifest_id.to_string(), before);
        in_shop(&root, &[fixed]);
    }
}
