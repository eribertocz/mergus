//! MG-REQ-1202.1, MG-REQ-1203.5: an environment with a gold of its own publishes the entries of
//! `prod` it reuses unchanged, each read where it is, in the gold of `prod` at its pin.

use std::path::{Path, PathBuf};

use mergus_catalog::{CatalogStore, DocumentKind, Pending, pinned_tables};
use mergus_contracts::generated::mergus_manifest_v1::{MergusManifest, Table};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{FileSystem, quote_integer, sql};
use serde_json::Value;

use super::{OSSIE, diagnosed, gold_project, manifest, model, passes};
use crate::new_rows_run::{actions, can_publish};
use crate::support::{mergus, write};

const DEV: &[&str] = &["run", "--json", "--env", "dev-ana"];
const PROD: &[&str] = &["run", "--json"];

const TESTS: &str =
    "[a]\nchecks = { not_null = [\"id\"] }\npartition_by = \"date_trunc('day', at)\"\n";

/// The rows of `a`, `id` and a period.
const ONE: &str = "SELECT 1 AS id, DATE '2026-01-01' AS at";
const TWO: &str = "SELECT 2 AS id, DATE '2026-01-02' AS at";

/// The dataset of `b`, each of whose rows names one of `a`.
const B: &str = r#"      - name: b
        source: gold.sales.b
        primary_key: [id]
        fields:
          - name: id
            expression: {dialects: [{dialect: ANSI_SQL, expression: id}]}
          - name: a_id
            expression: {dialects: [{dialect: ANSI_SQL, expression: a_id}]}
        custom_extensions:
          - vendor_name: COMMON
            data: '{"namespace": "menura", "version": 1, "access": {"mode": "roles", "roles": ["analyst"]}}'
    relationships:
      - {name: b_a, from: b, to: a, from_columns: [a_id], to_columns: [id]}
"#;

/// The project `name` with the gold models `a` and `b` and the environment `dev-ana`, whose
/// gold is its own.
#[cfg(test)]
fn project(name: &str) -> PathBuf {
    let files = [
        ("gold/sales/a.sql", ONE),
        ("gold/sales/b.sql", "SELECT 10 AS id, 1 AS a_id"),
        ("gold/sales/mergus.toml", TESTS),
        ("reader.sql", "SELECT id FROM a"),
    ];
    let root = gold_project(name, &files);
    let toml = root.join("project.toml");
    let mut text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    text.push_str("\n[environments.dev-ana]\ngold = { profile = \"local\", location = \"dev\" }\n");
    write(&toml, &text);
    write(&root.join("ossie").join("shop.yaml"), &[OSSIE, B].concat());
    root
}

/// How the check that each row of `b` names one of `a` ended in `events`: whether both tables
/// were read, and which rows of each.
#[cfg(test)]
fn orphans(events: &[Value]) -> (&str, i64) {
    let mut results = events.iter().filter(|it| it["type"] == "quality_result");
    let check = |it: &&Value| it["test"].as_str().unwrap().starts_with("orphan_keys");
    let found = results.find(check);
    let found = found.unwrap_or_else(|| panic!("no such check: {events:#?}"));
    let rows = found["failing_rows"].as_i64().unwrap();
    (found["status"].as_str().unwrap(), rows)
}

/// The current manifest of `dev-ana`, whose tables a reader finds from it alone.
#[cfg(test)]
fn of_dev(root: &Path) -> MergusManifest {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("dev"));
    let id = catalog.latest("dev-ana").unwrap().expect("a manifest");
    let found: MergusManifest =
        serde_json::from_slice(&catalog.read_manifest(&id).unwrap()).unwrap();
    pinned_tables(&found).unwrap();
    found
}

/// The catalog document of `kind` of the current manifest of `dev-ana`.
#[cfg(test)]
fn document(root: &Path, kind: DocumentKind) -> Value {
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("dev"));
    let found = of_dev(root);
    let id = match kind {
        DocumentKind::State => &found.state_document_id,
        _ => &found.schema_document_id,
    };
    serde_json::from_slice(&catalog.read_document(kind, id).unwrap()).unwrap()
}

/// The entry of `gold.sales.<name>` in `manifest`.
#[cfg(test)]
fn entry<'m>(manifest: &'m MergusManifest, name: &str) -> &'m Table {
    let name = ["gold.sales.", name].concat();
    let found = manifest.tables.iter().find(|table| table.name == name);
    found.unwrap_or_else(|| panic!("no `{name}`: {:#?}", manifest.tables))
}

/// The manifest of `dev-ana` holds the entries `names` of `prod`, unchanged, and its catalogs
/// say where the data of `prod` is as the manifest of `prod` does.
#[cfg(test)]
fn copies(root: &Path, names: &[&str]) {
    let (dev, prod) = (of_dev(root), manifest(root));
    for name in names {
        assert_eq!(entry(&dev, name), entry(&prod, name));
    }
    assert!(prod.catalogs[0].data_path.is_some());
    assert!(dev.catalogs.contains(&prod.catalogs[0]), "{dev:#?}");
}

/// The periods of `gold.sales.a` in the `catalog_state` of `dev-ana`.
#[cfg(test)]
fn periods(root: &Path) -> Vec<String> {
    let state = document(root, DocumentKind::State);
    let relations = state["relations"].as_array().unwrap();
    let found = relations.iter().find(|it| it["source"] == "gold.sales.a");
    let versions = found.unwrap()["partitions"]["versions"].as_array().unwrap();
    let period = |it: &Value| it["period"].as_str().unwrap().to_owned();
    versions.iter().map(period).collect()
}

/// The columns of `gold.sales.a` in the `catalog_schema` of `dev-ana` that are never null.
#[cfg(test)]
fn never_null(root: &Path) -> Vec<String> {
    let schema = document(root, DocumentKind::Schema);
    let relations = schema["relations"].as_array().unwrap();
    let found = relations.iter().find(|it| it["source"] == "gold.sales.a");
    let columns = found.unwrap()["columns"].as_array().unwrap();
    let columns = columns.iter().filter(|it| it["nullable"] == false);
    columns
        .map(|it| it["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The first run of `dev-ana`, one with nothing changed, and one after `prod` advanced.
#[test]
fn mg_req_1202_1_a_gold_of_its_own_publishes_the_tables_of_prod() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold");
    passes(&root, PROD);
    for _ in 0..2 {
        let events = passes(&root, DEV);
        assert_eq!(orphans(&events), ("passed", 0));
        assert!(actions(&events).iter().all(|(_, action)| action == "skip"));
        copies(&root, &["a", "b"]);
        assert_eq!(periods(&root), ["2026-01-01"]);
        assert_eq!(never_null(&root), ["id"]);
    }
    let before = entry(&of_dev(&root), "a").clone();
    write(&model(&root, "gold/sales/a.sql"), TWO);
    passes(&root, PROD);
    assert_eq!(orphans(&passes(&root, DEV)), ("failed", 1));
    copies(&root, &["a", "b"]);
    assert_ne!(entry(&of_dev(&root), "a").physical, before.physical);
    assert_eq!(periods(&root), ["2026-01-02"]);
}

/// The model a run leaves out is the one of `prod` too, never an older copy that the snapshot of
/// `prod` in the manifest does not hold (MG-REQ-0258.4).
#[test]
fn mg_req_1202_1_a_copied_table_left_out_follows_prod() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold-left-out");
    passes(&root, PROD);
    passes(&root, DEV);
    write(&model(&root, "gold/sales/a.sql"), TWO);
    passes(&root, PROD);
    passes(&root, &[DEV, &["b"]].concat());
    copies(&root, &["a", "b"]);
    assert_eq!(periods(&root), ["2026-01-02"]);

    // `prod` no longer has the model that a run of `dev-ana` leaves out.
    let options = model(&root, "gold/sales/mergus.toml");
    RealFileSystem
        .remove_file(&model(&root, "gold/sales/a.sql"))
        .unwrap();
    RealFileSystem
        .remove_file(&model(&root, "reader.sql"))
        .unwrap();
    write(&options, "");
    write(
        &root.join("ossie").join("shop.yaml"),
        &OSSIE.replace("sales.a", "sales.b"),
    );
    passes(&root, PROD);
    write(&options, TESTS);
    write(&model(&root, "gold/sales/a.sql"), TWO);
    passes(&root, &[DEV, &["b"]].concat());
    copies(&root, &["b"]);
    assert_eq!(of_dev(&root).tables.len(), 1);
}

/// The encryption of the gold of `prod` is not the one of `dev-ana`, which reads it.
#[test]
fn mg_req_1202_1_an_encrypted_gold_of_prod_is_read() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold-encrypted");
    let toml = root.join("project.toml");
    let text = String::from_utf8(RealFileSystem.read(&toml).unwrap()).unwrap();
    let gold = "location = \"gold\"\n";
    write(
        &toml,
        &text.replacen(gold, &[gold, "encrypted = true\n"].concat(), 1),
    );
    passes(&root, PROD);
    assert!(manifest(&root).tables.iter().all(|table| table.encrypted));
    passes(&root, DEV);
    copies(&root, &["a", "b"]);
}

/// The rows of a table of `dev-ana` alone are checked against the table of `prod` they name
/// (MG-REQ-0234.3).
#[test]
fn mg_req_0234_3_an_own_table_is_checked_against_a_copied_one() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold-own");
    passes(&root, PROD);
    for (parent, found) in [(5, ("failed", 1)), (1, ("passed", 0))] {
        let child = sql!(
            "SELECT 11 AS id, {parent} AS a_id",
            parent = quote_integer(parent)
        );
        write(&model(&root, "gold/sales/b.sql"), child.as_str());
        // The run that computes `b` publishes nothing yet (`MG-1205`); the next one, its result.
        let events = passes(&root, DEV);
        assert!(
            diagnosed(&events, "warning")
                .iter()
                .any(|it| it.0 == "MG-1205")
        );
        for _ in 0..2 {
            assert_eq!(orphans(&passes(&root, DEV)), found);
            copies(&root, &["a"]);
            let (dev, prod) = (of_dev(&root), manifest(&root));
            assert_ne!(entry(&dev, "b").location, entry(&prod, "b").location);
        }
    }
}

/// The copy of a table `prod` no longer has, whose result is in work, becomes a table of the
/// gold of `dev-ana`.
#[test]
fn mg_req_1202_1_an_older_copy_becomes_its_own_table() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold-older");
    passes(&root, PROD);
    passes(&root, DEV);
    write(&model(&root, "gold/sales/a.sql"), TWO);
    passes(&root, PROD);
    write(&model(&root, "gold/sales/a.sql"), ONE);
    // A run that failed after it wrote the table left its record: the gold of `dev-ana` holds no
    // version of it to restore (MG-REQ-0902.3).
    let older = entry(&of_dev(&root), "a").physical.clone();
    let failed = Pending::new(&"a".repeat(32), None, [older]);
    let catalog = CatalogStore::local(&RealFileSystem, &root.join("dev"));
    catalog.write_pending("dev-ana", &failed).unwrap();
    for _ in 0..2 {
        let events = passes(&root, DEV);
        assert!(actions(&events).iter().all(|(_, action)| action == "skip"));
        copies(&root, &["b"]);
        let dev = of_dev(&root);
        assert_ne!(entry(&dev, "a").location, entry(&dev, "b").location);
        assert_eq!(dev.catalogs.len(), 2);
        assert_eq!(periods(&root), ["2026-01-01"]);
        assert_eq!(never_null(&root), ["id"]);
        // `a` of `dev-ana` with `b` of `prod`.
        assert_eq!(orphans(&events), ("passed", 0));
    }
    // A run that leaves one of the two out keeps where it is.
    let own = entry(&of_dev(&root), "a").clone();
    for selected in ["a", "b"] {
        passes(&root, &[DEV, &[selected]].concat());
        copies(&root, &["b"]);
        let left = entry(&of_dev(&root), "a").clone();
        assert_eq!(
            (left.location, left.physical),
            (own.location.clone(), own.physical.clone())
        );
    }
    // It goes back to the table of `prod`.
    write(&model(&root, "gold/sales/a.sql"), TWO);
    passes(&root, DEV);
    copies(&root, &["a", "b"]);
}

/// The gold of `prod` that cannot be read is said as such (MG-REQ-1203.3).
#[test]
fn mg_req_1203_3_a_prod_gold_that_cannot_be_read_stops_the_run() {
    if !can_publish() {
        return;
    }
    let root = project("dev-gold-unreadable");
    passes(&root, PROD);
    let gold = root.join("gold");
    let files = RealFileSystem.list_dir(&gold).unwrap();
    let lake = files.iter().find(|path| RealFileSystem.read(path).is_ok());
    write(lake.unwrap(), "not a catalog");
    let (events, code, _) = mergus(&root, DEV);
    assert_eq!(code, Some(3), "{events:#?}");
    assert_eq!(diagnosed(&events, "error")[0].0, "MG-1203", "{events:#?}");
    let finished = events.iter().find(|it| it["type"] == "run_finished");
    assert_eq!(finished.unwrap()["retryable"], true);
}
