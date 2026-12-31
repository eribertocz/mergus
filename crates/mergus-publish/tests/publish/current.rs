//! What `prod` published, read back through the configuration of the project: its store
//! (MG-REQ-1206.2), its current manifest (MG-REQ-1229), its chain (MG-REQ-1054.3) and what a
//! run still has to test (MG-REQ-0712).

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::Path;

use mergus_catalog::{CatalogStore, DocumentId, DocumentKind, manifest_hash};
use mergus_contracts::canonical_json;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{ReadPorts, plan_project, read_project};
use mergus_plan::PlanRequest;
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{ReadProject, read_configuration};
use mergus_publish::{
    ManifestChain, ManifestChainError, TestPlan, chain_from, current_manifest, lost_by_prod,
    lost_metrics, manifest_chain, prod_warehouse, publication_target, publish, published_columns,
    semantic_model, without_metrics, writable,
};
use mergus_sim::{SimFileSystem, SimRandom};
use serde_json::Value;

use crate::stage6::fixture::{Checks, Files, Gold, Log, clock, done, levels, stage, written};
use crate::stores::own_store;

const ROOT: &str = "/p";

/// The environment `dev` has a store of its own.
const PROJECT: &str = "name = \"sales\"\n[warehouse]\nlocation = \"/gold\"\n\
                       [environments.dev]\nwarehouse = { location = \"/dev\" }\n";

/// The project of one gold model, `orders`, with its Ossie model.
fn project(files: &dyn FileSystem) -> ReadProject {
    for (path, text) in [
        ("/p/code/project.toml", PROJECT),
        (
            "/p/code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\ncolumns: {id: int32}\n",
        ),
        ("/p/code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("/p/code/ossie/latest", "model.yaml"),
        ("/p/code/ossie/model.yaml", "name: sales"),
    ] {
        let path = Path::new(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(path, text.as_bytes()).unwrap();
    }
    let ports = ReadPorts {
        files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    read_project(&ports, Path::new(ROOT)).unwrap()
}

/// Publishes `orders` in `prod`, as the result `fingerprint`, and returns the manifest's name.
fn publish_orders(files: &Files, random: &SimRandom, fingerprint: &str) -> String {
    let store = CatalogStore::local(files, Path::new("/p/mergus/published"));
    let (clock, levels, log) = (clock(), levels(&["orders"]), Log::default());
    let stage6 = stage(&store, &levels, &clock, random);
    let mut orders = written("orders");
    orders.entry.name = "gold.sales.orders".to_owned();
    orders.entry.fingerprint = Some(fingerprint.to_owned());
    let mut gold = Gold::new(&log);
    let published = publish(&stage6, &mut gold, vec![orders], &mut Checks::new(&log));
    done(published).unwrap().manifest_id.as_str().to_owned()
}

#[test]
fn mg_req_1206_2_the_gold_of_prod_does_not_depend_on_the_environment() {
    let files = SimFileSystem::new();
    let configuration = project(&files).configuration;
    let root = Path::new(ROOT);
    let prod = configuration.warehouse(root);
    assert_eq!(prod.location, Path::new("/gold"));
    assert_eq!(prod_warehouse(&configuration, root), prod);
    let dev = configuration.for_environment("dev").unwrap();
    assert_eq!(dev.warehouse(root).location, Path::new("/dev"));
    assert_eq!(prod_warehouse(&dev, root), prod);
}

#[test]
fn mg_req_1229_the_current_manifest_and_its_chain_are_read_from_the_declared_store() {
    let files = Files::new(&Log::default());
    let configuration = project(&files).configuration;
    let current = |environment: &str| {
        let root = Path::new(ROOT);
        let manifest = current_manifest(&files, root, &configuration, environment);
        manifest.map(|manifest| manifest.map(|manifest| manifest.manifest_id))
    };
    let chain = |environment| manifest_chain(&files, Path::new(ROOT), &configuration, environment);
    assert_eq!(current("prod").unwrap(), None);
    assert_eq!(chain("prod").unwrap(), ManifestChain::default());

    let random = SimRandom::new(7);
    let first = publish_orders(&files, &random, "sha256:1");
    let last = publish_orders(&files, &random, "sha256:2");
    assert_eq!(current("prod").unwrap(), Some(last));
    let walked = chain("prod").unwrap();
    assert_eq!((walked.length, walked.broken), (2, Vec::new()));

    // A manifest that changed, then one that is not there.
    let manifest = Path::new("/p/mergus/published/catalog/manifests").join(format!("{first}.json"));
    let mut bytes = files.read(&manifest).unwrap();
    bytes.push(b' ');
    files.write(&manifest, &bytes).unwrap();
    for length in [2, 1] {
        let walked = chain("prod").unwrap();
        let broken: Vec<&str> = walked
            .broken
            .iter()
            .map(|broken| broken.manifest_id.as_str())
            .collect();
        assert_eq!((walked.length, broken), (length, vec![first.as_str()]));
        let _ = files.remove_file(&manifest);
    }

    let latest = Path::new("/p/mergus/published/catalog/envs/prod/latest");
    files.write(latest, b"?").unwrap();
    for error in [current("prod").unwrap_err(), chain("prod").unwrap_err()] {
        assert!(matches!(error, ManifestChainError::Unreadable { .. }));
    }
}

/// A manifest that says another content, one whose hash was written again, and one that is not
/// there: each is found from the pointer back.
#[test]
fn mg_req_0250_changed_or_missing_manifest_is_detected() {
    let files = Files::new(&Log::default());
    project(&files);
    let random = SimRandom::new(7);
    let [first, second, third] =
        ["sha256:1", "sha256:2", "sha256:3"].map(|it| publish_orders(&files, &random, it));
    let store = CatalogStore::local(&files, Path::new("/p/mergus/published"));
    let broken = || {
        let walked = chain_from(&store, store.latest("prod").unwrap()).unwrap();
        let broken = walked.broken.into_iter();
        broken
            .map(|broken| (broken.manifest_id, broken.reason.to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(broken(), []);
    let path =
        |id: &str| Path::new("/p/mergus/published/catalog/manifests").join(format!("{id}.json"));
    let whole = files.read(&path(&second)).unwrap();

    let mut changed: Value = serde_json::from_slice(&whole).unwrap();
    changed["environment"] = Value::from("dev");
    let write = |value: &Value| {
        let text = canonical_json(value);
        files.write(&path(&second), text.as_bytes()).unwrap();
    };
    write(&changed);
    let found = broken();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, second);
    assert!(found[0].1.contains("was changed"), "{found:?}");

    // Its successor no longer names its hash.
    changed["hash"] = Value::from(manifest_hash(&changed).unwrap());
    write(&changed);
    let found = broken();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, third);
    assert!(found[0].1.contains("`previous_hash`"), "{found:?}");

    files.write(&path(&second), &whole).unwrap();
    files.remove_file(&path(&first)).unwrap();
    let found = broken();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, first);
    assert!(found[0].1.contains("is missing"), "{found:?}");
}

/// The plan skips `orders`, whose result an earlier run left: the run tests it only while the
/// published table holds another one.
#[test]
fn mg_req_0712_a_result_is_tested_until_it_is_published() {
    let files = Files::new(&Log::default());
    let read = project(&files);
    let request = PlanRequest::new(
        "0.8.0",
        "prod",
        BTreeSet::from(["gold.sales.orders".to_owned()]),
    );
    let first = plan_project(&read, &request, &BTreeSet::new()).unwrap();
    let fingerprint = first.document().steps[0].fingerprint.clone();
    let available = BTreeSet::from([fingerprint.clone()]);
    let plan = plan_project(&read, &request, &available).unwrap();
    let step = &plan.document().steps[0];
    let target = publication_target(&files, &read, own_store(&read)).unwrap();
    let target = target.unwrap();
    let tested = || {
        let tests = TestPlan::read(&files, &read, Some(&target), "prod").unwrap();
        tests.tests(&plan, step)
    };
    let random = SimRandom::new(7);
    assert!(tested());
    publish_orders(&files, &random, "sha256:1");
    assert!(tested());
    publish_orders(&files, &random, &fingerprint);
    assert!(!tested());
}

/// MG-REQ-0751.4: a project that lost its semantic model says so while what is published has one.
#[test]
fn mg_req_0751_4_the_model_that_the_published_tables_had_is_lost() {
    let files = Files::new(&Log::default());
    let configuration = project(&files).configuration;
    let root = Path::new(ROOT);
    let lost = || {
        let found = lost_metrics(&files, root, &configuration, "prod");
        assert_eq!(lost_by_prod(&files, root, &configuration), found);
        found.map(|lost| (lost.code, lost.message.to_string()))
    };
    let set_up = |there: bool| {
        for (path, text) in [("latest", "model.yaml"), ("model.yaml", "name: sales")] {
            let path = root.join("code/ossie").join(path);
            if there {
                files.write(&path, text.as_bytes()).unwrap();
            } else {
                files.remove_file(&path).unwrap();
            }
        }
        assert_eq!(without_metrics(&files, root), !there);
    };
    set_up(false);
    assert_eq!(lost(), None);
    set_up(true);
    let manifest = publish_orders(&files, &SimRandom::new(7), "sha256:1");
    assert_eq!(lost(), None);
    set_up(false);
    let (code, message) = lost().unwrap();
    assert_eq!(code, "MG-0721");
    assert!(message.contains(&manifest) && message.contains("prod"));
}

/// MG-REQ-1122.1: the columns of a published table are those of its document.
#[test]
fn mg_req_1122_1_the_columns_of_a_published_table() {
    let files = Files::new(&Log::default());
    let configuration = project(&files).configuration;
    publish_orders(&files, &SimRandom::new(7), "sha256:1");
    let root = Path::new(ROOT);
    let current = current_manifest(&files, root, &configuration, "prod");
    let mut manifest = current.unwrap().unwrap();
    let warehouse = prod_warehouse(&configuration, root);
    let columns = |manifest: &MergusManifest, table: &str| {
        published_columns(&files, &warehouse, manifest, table)
    };
    assert_eq!(columns(&manifest, "orders").unwrap(), Vec::<String>::new());

    let store = CatalogStore::local(&files, Path::new("/p/mergus/published"));
    let mut write = |snapshot: &str, bytes: &[u8]| {
        manifest.schema_document_id.snapshot = snapshot.to_owned();
        let id = DocumentId {
            origin: manifest.schema_document_id.origin.clone(),
            snapshot: snapshot.to_owned(),
        };
        store
            .write_document(DocumentKind::Schema, &id, bytes)
            .unwrap();
        manifest.clone()
    };
    let whole = write(
        "70",
        br#"{"relations": [
            {"source": "items", "columns": [{"name": "code"}]},
            {"source": "orders", "columns": [{"name": "id"}, {"name": "day"}]}
        ]}"#,
    );
    assert_eq!(columns(&whole, "orders").unwrap(), ["id", "day"]);
    let mut absent = whole.clone();
    absent.schema_document_id.snapshot = "72".to_owned();
    for unreadable in [write("71", b"?"), absent] {
        let told = columns(&unreadable, "orders").unwrap_err();
        assert!(!told.to_string().is_empty());
    }
}

#[test]
fn mg_req_0719_4_the_ossie_model_is_a_file_beside_the_name_of_the_last_one() {
    let files = SimFileSystem::new();
    project(&files);
    let root = Path::new(ROOT);
    let model = |latest: &str| {
        let path = root.join("code/ossie/latest");
        files.write(&path, latest.as_bytes()).unwrap();
        semantic_model(&files, root)
    };
    let expected = root.join("code/ossie/model.yaml");
    assert_eq!(model(" model.yaml\n").unwrap(), Some(expected));
    for latest in [
        "",
        " \n",
        "../project.toml",
        "model.yaml\nother.yaml",
        "latest",
    ] {
        let refused = model(latest).unwrap_err().to_string();
        assert!(refused.contains("names no file of `ossie/`"), "{refused}");
    }
}

/// MG-REQ-0538.6: data in an object store is refused by its code, and named.
#[test]
fn mg_req_0538_6_data_in_an_object_store_is_not_written() {
    let files = SimFileSystem::new();
    let root = Path::new(ROOT);
    let configuration = project(&files).configuration;
    assert_eq!(
        writable(&configuration, root).unwrap(),
        configuration.warehouse(root)
    );
    let far = "name = \"sales\"\n[warehouse]\ndata = \"s3://company/sales\"\n";
    files
        .write(&root.join("code/project.toml"), far.as_bytes())
        .unwrap();
    let configuration = read_configuration(&files, root).unwrap();
    let error = writable(&configuration, root).unwrap_err();
    assert_eq!(error.code(), Some("MG-0711"));
    assert!(error.to_string().contains("s3://company/sales"), "{error}");
}
