//! MG-REQ-0245, MG-REQ-0216, MG-REQ-0211: a run never writes a stored document again, and a
//! table it does not compute keeps what its document says.

use std::collections::BTreeMap;

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{documents, gold_project, manifest, model, nullable, passes};
use crate::new_rows_run::can_publish;
use crate::support::write;

/// A gold model whose column `id` a blocking test keeps from null.
const ID: &str = "SELECT 1 AS id, NULL::INT AS x";

/// The `mergus.toml` of the folder of `a` and `b`.
const CHECKS: &str =
    "[a]\nchecks = { not_null = [\"id\"] }\n\n[b]\nchecks = { not_null = [\"id\"] }\n";

/// What the `catalog_schema` of `names`, models as [`ID`], says of each column.
#[cfg(test)]
fn declared(names: &[&str]) -> BTreeMap<String, bool> {
    names
        .iter()
        .flat_map(|name| {
            [
                (format!("gold.sales.{name}.id"), false),
                (format!("gold.sales.{name}.x"), true),
            ]
        })
        .collect()
}

#[test]
fn mg_req_0245_a_repeated_run_changes_no_document() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/a.sql", ID),
        (
            "gold/sales/mergus.toml",
            "[a]\nchecks = { not_null = [\"id\"] }\n",
        ),
    ];
    let root = gold_project("repeated-run", &models);
    passes(&root, &["run", "--json"]);
    let first = documents(&root);
    assert_eq!(nullable(&root), declared(&["a"]));
    passes(&root, &["run", "--json"]);
    assert_eq!(documents(&root), first);
    assert_eq!(nullable(&root), declared(&["a"]));
}

#[test]
fn mg_req_0245_a_selected_run_changes_no_document() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/a.sql", ID),
        ("gold/sales/b.sql", ID),
        ("gold/sales/mergus.toml", CHECKS),
    ];
    let root = gold_project("selected-run", &models);
    passes(&root, &["run", "--json"]);
    let first = documents(&root);
    for selected in ["b", "a"] {
        passes(&root, &["run", "--json", selected]);
        assert_eq!(documents(&root), first, "run {selected}");
        assert_eq!(nullable(&root), declared(&["a", "b"]), "run {selected}");
    }
}

#[test]
fn mg_req_0216_a_table_not_written_again_keeps_its_nullability() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/a.sql", ID),
        ("gold/sales/b.sql", ID),
        ("gold/sales/mergus.toml", CHECKS),
    ];
    let root = gold_project("kept-nullability", &models);
    passes(&root, &["run", "--json"]);
    write(
        &model(&root, "gold/sales/b.sql"),
        "SELECT 2 AS id, NULL::INT AS x",
    );
    passes(&root, &["run", "--json"]);
    assert_eq!(nullable(&root), declared(&["a", "b"]));
    write(
        &model(&root, "gold/sales/b.sql"),
        "SELECT 3 AS id, NULL::INT AS x",
    );
    passes(&root, &["run", "--json", "b"]);
    assert_eq!(nullable(&root), declared(&["a", "b"]));
}

#[test]
fn mg_req_0245_a_deleted_model_leaves_the_schema_in_a_new_document() {
    if !can_publish() {
        return;
    }
    let models = [
        ("gold/sales/a.sql", ID),
        ("gold/sales/b.sql", ID),
        ("gold/sales/mergus.toml", CHECKS),
    ];
    let root = gold_project("deleted-model", &models);
    passes(&root, &["run", "--json"]);
    let (first, before) = (documents(&root), manifest(&root));
    RealFileSystem
        .remove_file(&model(&root, "gold/sales/b.sql"))
        .unwrap();
    write(
        &model(&root, "gold/sales/mergus.toml"),
        "[a]\nchecks = { not_null = [\"id\"] }\n",
    );
    passes(&root, &["run", "--json"]);
    let (second, after) = (documents(&root), manifest(&root));
    assert_eq!(nullable(&root), declared(&["a"]));
    let names: Vec<&str> = after.tables.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(names, ["gold.sales.a"]);
    assert_ne!(after.schema_document_id, before.schema_document_id);
    assert_ne!(after.state_document_id, before.state_document_id);
    // Every table is pinned at the snapshot its documents name, and `a` keeps its rows' token.
    let table = &after.tables[0];
    assert_eq!(
        table.data_version.as_ref(),
        Some(&after.state_document_id.snapshot)
    );
    assert_eq!(table.pin.snapshot_id, table.data_version);
    assert_eq!(table.data_token, before.tables[0].data_token);
    for (path, bytes) in &first {
        assert_eq!(second.get(path), Some(bytes), "{}", path.display());
    }
    passes(&root, &["run", "--json"]);
    assert_eq!(documents(&root), second);
    passes(&root, &["rollback", "prod", "--yes", "--json"]);
    // The run above published one more manifest of the same tables.
    passes(&root, &["rollback", "prod", "--yes", "--json"]);
    let back = manifest(&root);
    assert_eq!(back.manifest_id, before.manifest_id);
    assert_eq!(nullable(&root), declared(&["a", "b"]));
}
