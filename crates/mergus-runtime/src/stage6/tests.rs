//! Which gold tables a publication writes, and how fresh each one is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::RealSqlParser;
use mergus_ports::{FileSystem as _, Timestamp};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::freshness::members;
use super::pii::labels;
use super::tables::{tables, written_results};
use crate::{ReadPorts, ReadProject, plan_project, read_project};

/// The project of two gold models that read `raw.erp__orders` and nothing.
fn project(files: &SimFileSystem) -> ReadProject {
    let write = |path: &str, text: &str| {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    write("project.toml", "name = \"sales\"\n");
    let source = "kind = \"database\"\nconnection = \"secret:erp\"\n[tables.orders]\n";
    write("sources/erp.toml", source);
    let one = "SELECT count(*) AS n FROM raw.erp__orders";
    write("models/gold/sales/one.sql", one);
    write("models/gold/sales/two.sql", "SELECT 2 AS n");
    let options = "[one]\nfresh = \"6h\"\n";
    write("models/gold/sales/mergus.toml", options);
    let parser = RealSqlParser::new();
    let ports = ReadPorts {
        files,
        parser: &parser,
        python: None,
        database: None,
    };
    read_project(&ports, Path::new("/p")).unwrap()
}

/// The plan of `read` when the results of `kept` are there and `prod` has the definitions of
/// `reused`.
fn plan(read: &ReadProject, kept: &[&str], reused: &[&str]) -> Plan {
    let names = ["one", "two"].map(str::to_owned);
    let mut request = PlanRequest::new("0.8.0", "dev", BTreeSet::from(names));
    let orders = ("raw.erp__orders".to_owned(), Some("1".to_owned()));
    request.versions = BTreeMap::from([orders]);
    let first = plan_project(read, &request, &BTreeSet::new()).unwrap();
    let definition = |model: &&str| first.definition(model).unwrap().to_owned();
    let reused = reused
        .iter()
        .map(|model| ((*model).to_owned(), definition(model)));
    request.reuse = reused.collect();
    let available = kept.iter().map(|model| fingerprint(&first, model));
    plan_project(read, &request, &available.collect()).unwrap()
}

/// The fingerprint of the step of `model`.
fn fingerprint(plan: &Plan, model: &str) -> String {
    let mut steps = plan.document().steps.iter();
    let step = steps.find(|step| step.model == model).unwrap();
    step.fingerprint.clone()
}

/// The entry of `model` as `plan` publishes it.
fn entry(read: &ReadProject, plan: &Plan, model: &str) -> Value {
    let definition = plan.definition(model).unwrap();
    let mut layout = read.layout.models.iter();
    let found = layout.find(|found| found.name == model).unwrap();
    let name = found.published_name().unwrap();
    json!({
        "name": name, "physical": mergus_plan::physical_name(&name, definition),
        "definition": definition, "fingerprint": fingerprint(plan, model), "level": "A", "engine": "ducklake", "location": "/gold",
        "encrypted": false, "live": false, "freshness": {}, "pin": {"kind": "live"},
        "quality": {"status": "passed", "passed": 0, "warned": 0, "failed": 0},
        "health": {"status": "healthy"},
    })
}

/// A manifest of the entries `tables`.
fn manifest(tables: &[Value]) -> MergusManifest {
    let id = json!({"origin": "ducklake:dev", "snapshot": "1"});
    serde_json::from_value(json!({
        "contract": "mergus-manifest", "contract_version": 1, "manifest_id": "1",
        "environment": "dev", "schema_document_id": id, "state_document_id": id,
        "published_at": "", "readable_until": "", "catalogs": [], "tables": tables,
        "model_hash": "", "run_id": "1", "mergus_version": "0.8.0", "hash": "",
    }))
    .unwrap()
}

#[test]
fn mg_req_1201_a_publication_reads_the_kept_results_it_writes() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let skips_one = plan(&read, &["one"], &[]);
    let one = BTreeSet::from([fingerprint(&skips_one, "one")]);
    // Nothing published: `two`, which the run computes, is written too and is no kept result.
    let written = |plan: &Plan, previous: Option<&MergusManifest>| {
        written_results(&read, plan, ((previous, None), false))
    };
    assert_eq!(written(&skips_one, None), one);

    // Published with its definition, it is not read again.
    let same = entry(&read, &skips_one, "one");
    let published = manifest(&[same.clone(), entry(&read, &skips_one, "two")]);
    assert_eq!(written(&skips_one, Some(&published)), BTreeSet::new());
    for (field, other) in [
        ("physical", "other__1"),
        ("definition", "other"),
        ("fingerprint", "other"),
    ] {
        let mut changed = same.clone();
        changed[field] = json!(other);
        let previous = manifest(&[changed]);
        assert_eq!(written(&skips_one, Some(&previous)), one, "{field}");
    }

    // Both are kept and published: both are in the publication, and neither has rows.
    let skips = plan(&read, &["one", "two"], &[]);
    let found = tables(&files, &read, &skips, ((Some(&published), None), false)).unwrap();
    let models = found.planned.iter();
    let models: Vec<(&str, bool)> = models
        .map(|table| (table.model.as_str(), table.rows.is_some()))
        .collect();
    assert_eq!(models, [("one", false), ("two", false)]);
}

/// The table of a reused model is the one of `prod`, wherever its rows are.
#[test]
fn mg_req_1201_a_publication_reads_no_result_of_a_reused_model() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let reuses = plan(&read, &["one"], &["one"]);
    let mut other = entry(&read, &reuses, "one");
    other["physical"] = json!("other__1");
    let prod = manifest(&[other]);
    for shares_prod in [false, true] {
        let start = ((None, Some(&prod)), shares_prod);
        assert_eq!(written_results(&read, &reuses, start), BTreeSet::new());
    }
}

/// A gold model whose columns cannot be read is not passed unchecked; one of `prod` was checked.
#[test]
fn mg_req_1036_2_a_gold_model_is_checked_by_its_columns() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let parser = RealSqlParser::new();
    let error = |plan: &Plan| {
        let labels = labels(&files, &parser, &read, plan);
        labels.err().map(|error| error.to_string())
    };
    // No result is there.
    let kept = error(&plan(&read, &["one", "two"], &["one"])).unwrap();
    assert!(kept.contains("result.arrow` was not found"), "{kept}");
    assert_eq!(error(&plan(&read, &[], &["one", "two"])), None);
}

#[test]
fn mg_req_0259_the_freshness_of_each_gold_table() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let at = Timestamp::from_unix_nanos(0);
    let orders = ("erp".to_owned(), "orders".to_owned());
    let found = members(&read, &BTreeMap::from([(orders, at)]), at).unwrap();
    let found: Vec<(Option<&str>, Option<&str>)> = found
        .values()
        .map(|found| (found.data_as_of.as_deref(), found.fresh.as_deref()))
        .collect();
    assert_eq!(
        found,
        [(Some("1970-01-01T00:00:00.000Z"), Some("6h")), (None, None)]
    );
}
