//! Which gold tables a publication writes, and how fresh each one is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch};
use arrow::ipc::writer::FileWriter;
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::{RealClock, RealDatabase, RealSqlParser};
use mergus_ports::{FileSystem as _, Timestamp};
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::freshness::members;
use super::tables::tables;
use super::{ResultPorts, StageTests, TestPlan, written_results};
use crate::{
    CancelToken, ReadPorts, ReadProject, ResultTests as _, TestedResult, plan_project, read_project,
};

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
    let options = "[one]\nfresh = \"6h\"\nchecks = { not_null = [\"n\"] }\n";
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
        written_results(&read, plan, ((previous, None), false, None))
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
    let found = tables(
        &files,
        &read,
        &skips,
        ((Some(&published), None), false, None),
    )
    .unwrap();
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
        let start = ((None, Some(&prod)), shares_prod, None);
        assert_eq!(written_results(&read, &reuses, start), BTreeSet::new());
    }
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

/// MG-REQ-0803.3: the rows stage 5 computed decide whether a blocking test of them passes.
#[test]
fn mg_req_0803_3_a_result_of_stage_5_is_tested_on_its_rows() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let (database, parser) = (RealDatabase::new(Path::new("/none")), RealSqlParser::new());
    let clock = RealClock::new();
    let ports = ResultPorts {
        files: &files,
        database: &database,
        parser: &parser,
        clock: &clock,
        pii_key: None,
    };
    let computes = plan(&read, &["two"], &[]);
    let tests = StageTests::new(ports, &read, &computes, &TestPlan::default()).unwrap();
    let rows = Path::new("/p/rows.arrow");
    let (named, later, cancel) = (BTreeMap::new(), BTreeSet::new(), CancelToken::new());
    for (last, blocks) in [(Some(2), false), (None, true)] {
        let numbers = Arc::new(Int64Array::from(vec![Some(1), last]));
        let batch = RecordBatch::try_from_iter([("n", numbers as _)]).unwrap();
        let mut writer = FileWriter::try_new(files.create(rows).unwrap(), &batch.schema()).unwrap();
        writer.write(&batch).unwrap();
        writer.finish().unwrap();
        drop(writer);
        let verdict = tests.run(&TestedResult {
            model: "one",
            rows,
            named: &named,
            later: &later,
            last: false,
            cancel: &cancel,
            session: None,
        });
        let blocked = verdict.unwrap().blocked;
        let code = blocked.and_then(|failure| failure.code);
        assert_eq!(code, blocks.then_some("MG-0804"));
    }
}
