//! MG-REQ-0245, MG-REQ-0216, MG-REQ-0211: a run never writes a stored document again, and a
//! table it does not compute keeps what its document says.

use std::collections::BTreeMap;

use mergus_sim::WrittenModel;

use super::{code_of, delete, documents, gold_project, manifest, nullable, passes};
use crate::new_rows_run::can_publish;
use crate::support::write;

/// The gold model `gold.sales.<name>` whose column `id` is never null.
#[cfg(test)]
fn gold(name: &str) -> WrittenModel {
    let columns = ["id: {type: int32, required: true}", "x: int32"];
    let name = format!("gold.sales.{name}");
    WrittenModel::sql(&name, &[], &columns, "SELECT 1 AS id, NULL::INT AS x")
}

/// What the `catalog_schema` of `names`, models as [`gold`] writes them, says of each column.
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
    let root = gold_project("repeated-run", &[gold("a")]);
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
    let root = gold_project("selected-run", &[gold("a"), gold("b")]);
    passes(&root, &["run", "--json"]);
    let first = documents(&root);
    for selected in ["gold.sales.b", "gold.sales.a"] {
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
    let root = gold_project("kept-nullability", &[gold("a"), gold("b")]);
    passes(&root, &["run", "--json"]);
    write(&code_of(&root, "b"), "SELECT 2 AS id, NULL::INT AS x");
    passes(&root, &["run", "--json"]);
    assert_eq!(nullable(&root), declared(&["a", "b"]));
    write(&code_of(&root, "b"), "SELECT 3 AS id, NULL::INT AS x");
    passes(&root, &["run", "--json", "gold.sales.b"]);
    assert_eq!(nullable(&root), declared(&["a", "b"]));
}

#[test]
fn mg_req_0245_a_deleted_model_leaves_the_schema_in_a_new_document() {
    if !can_publish() {
        return;
    }
    let root = gold_project("deleted-model", &[gold("a"), gold("b")]);
    passes(&root, &["run", "--json"]);
    let (first, before) = (documents(&root), manifest(&root));
    delete(&root, "b");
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
