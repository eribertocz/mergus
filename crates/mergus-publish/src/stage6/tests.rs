//! Which gold tables a publication writes, and how fresh each one is.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Int64Array, RecordBatch};
use arrow::ipc::writer::FileWriter;
use mergus_adapter_ducklake::{SqlCatalog, manifest_location, store_catalog};
use mergus_catalog::{CatalogStore, ManifestId};
use mergus_contracts::generated::mergus_manifest_v1::MergusManifest;
use mergus_cycle::{ReadPorts, plan_project, read_project};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::{RealClock, RealDatabase, RealSqlParser};
use mergus_ports::{CancelToken, FileSystem as _, Timestamp};
use mergus_project::ReadProject;
use mergus_sim::SimFileSystem;
use serde_json::{Value, json};

use super::duckdb_tests::{gold, with_ports};
use super::freshness::members;
use super::pii::labels;
use super::place::ProdGold;
use super::tables::tables;
use super::{
    PublishTarget, ResultPorts, StageTests, Stores, TestPlan, publish_run, published_results,
    written_results,
};
use crate::{PublishError, ResultTests as _, TestedResult};

/// The work folder of the project.
const WORK: &str = "/p-work";

/// The project of two gold models that read `raw.orders` and nothing.
fn project(files: &SimFileSystem) -> ReadProject {
    let write = |path: &str, text: &str| {
        let path = Path::new("/p").join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    };
    let gold = "[environments.dev]\nwarehouse = { location = \"dev\" }\n";
    write("code/project.toml", &["name = \"sales\"\n", gold].concat());
    let source = "kind = \"database\"\nconnection = { secret = \"erp\" }\n[tables.orders]\n";
    write("code/sources/erp.toml", source);
    write(
        "code/sources/orders.model.yaml",
        "pauta: 1\nname: raw.orders\nexternal: true\ncolumns: {id: int64}\n",
    );
    write(
        "code/models/gold/sales/one.model.yaml",
        "pauta: 1\nname: gold.sales.one\ninputs: {orders: raw.orders}\ncode: {duckdb: one.sql}\n\
         columns: {\"n\": {type: int64, required: true}}\n",
    );
    let one = "SELECT count(*) AS n FROM orders";
    write("code/models/gold/sales/one.sql", one);
    write(
        "code/models/gold/sales/two.model.yaml",
        "pauta: 1\nname: gold.sales.two\ncode: {duckdb: two.sql}\ncolumns: {\"n\": int32}\n",
    );
    write("code/models/gold/sales/two.sql", "SELECT 2 AS n");
    let options = "[one]\nfresh = \"6 hours\"\n";
    write("code/models/gold/sales/mergus.toml", options);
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
    let names = ["gold.sales.one", "gold.sales.two"].map(str::to_owned);
    let mut request = PlanRequest::new("0.8.0", "dev", BTreeSet::from(names));
    let orders = ("raw.orders".to_owned(), Some("1".to_owned()));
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
fn entry(plan: &Plan, model: &str) -> Value {
    let definition = plan.definition(model).unwrap();
    json!({
        "name": model, "physical": mergus_plan::physical_name(model, definition),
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
    let skips_one = plan(&read, &["gold.sales.one"], &[]);
    let one = BTreeSet::from([fingerprint(&skips_one, "gold.sales.one")]);
    // Nothing published: `two`, which the run computes, is written too and is no kept result.
    let written = |plan: &Plan, previous: Option<&MergusManifest>| {
        written_results(&read, plan, ((previous, None), false, None))
    };
    assert_eq!(written(&skips_one, None), one);

    // Published with its definition, it is not read again.
    let same = entry(&skips_one, "gold.sales.one");
    let published = manifest(&[same.clone(), entry(&skips_one, "gold.sales.two")]);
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
    let skips = plan(&read, &["gold.sales.one", "gold.sales.two"], &[]);
    let found = tables(
        (&files, Path::new(WORK), &BTreeMap::new()),
        &read,
        &skips,
        ((Some(&published), None), false, None),
    )
    .unwrap();
    let models = found.planned.iter();
    let models: Vec<(&str, bool)> = models
        .map(|table| (table.model.as_str(), table.rows.is_some()))
        .collect();
    assert_eq!(
        models,
        [("gold.sales.one", false), ("gold.sales.two", false)]
    );
}

/// The table of a reused model is the one of `prod`, wherever its rows are.
#[test]
fn mg_req_1201_a_publication_reads_no_result_of_a_reused_model() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let reuses = plan(&read, &["gold.sales.one"], &["gold.sales.one"]);
    let mut other = entry(&reuses, "gold.sales.one");
    other["physical"] = json!("other__1");
    let prod = manifest(&[other]);
    for shares_prod in [false, true] {
        let start = ((None, Some(&prod)), shares_prod, None);
        assert_eq!(written_results(&read, &reuses, start), BTreeSet::new());
    }
}

/// A gold model whose columns cannot be read is not passed unchecked; one of `prod` was checked.
#[test]
fn mg_req_1036_2_a_gold_model_is_checked_by_its_columns() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let none = RealDatabase::new(Path::new("/none"));
    let Some((lake, _)) = gold("stage6-columns") else {
        return;
    };
    let error = |plan: &Plan| {
        let labels = with_ports((&files, &none), &|_| Ok(()), |ports| {
            labels(ports, &read, plan, &lake)
        });
        labels.err().map(|error| error.to_string())
    };
    // No result is there, neither in work nor in the store.
    let kept = error(&plan(
        &read,
        &["gold.sales.one", "gold.sales.two"],
        &["gold.sales.one"],
    ))
    .unwrap();
    assert!(
        kept.contains("two__4de322c5` cannot be described"),
        "{kept}"
    );
    assert_eq!(
        error(&plan(&read, &[], &["gold.sales.one", "gold.sales.two"])),
        None
    );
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
    let computes = plan(&read, &["gold.sales.two"], &[]);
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
            model: "gold.sales.one",
            rows,
            named: &named,
            later: &later,
            last: false,
            cancel: &cancel,
            session: None,
        });
        let blocked = verdict.unwrap().blocked;
        let code = blocked.and_then(|failure| failure.code);
        assert_eq!(code, blocks.then_some("MG-0660"));
    }
}

/// Where the run of `read` publishes in `environment`.
fn target(read: &ReadProject, environment: &str) -> PublishTarget {
    let store = |environment: &str| {
        let selected = read.configuration.for_environment(environment).unwrap();
        let warehouse = selected.warehouse(&read.root);
        let catalog = SqlCatalog {
            catalog: store_catalog(&warehouse, None).unwrap(),
            name: warehouse.catalog.name(),
            snapshot: None,
        };
        (warehouse, catalog)
    };
    let ((warehouse, own), (prod_warehouse, prod)) = (store(environment), store("prod"));
    PublishTarget {
        stores: Stores {
            prod: (warehouse != prod_warehouse).then_some(prod),
            own,
            prod_warehouse,
        },
        warehouse,
        model: Some(Path::new("/p/ossie/sales.yaml").to_path_buf()),
        menura: "menura".to_owned(),
    }
}

/// The location of the gold of `environment` in a manifest.
fn located(read: &ReadProject, environment: &str) -> String {
    manifest_location(&target(read, environment).stores.own.catalog)
}

/// A table copied from another gold than the one published to is written there, once its result
/// is no longer reused.
#[test]
fn mg_req_1201_a_publication_reads_the_result_of_a_table_of_another_gold() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let skips = plan(&read, &["gold.sales.one", "gold.sales.two"], &[]);
    let id = ManifestId::parse(&"1".repeat(32)).unwrap();
    let pointer = Path::new("/p/mergus/published/catalog/envs/dev/latest");
    files.create_dir_all(pointer.parent().unwrap()).unwrap();
    let named = json!({"manifest_id": id.as_str(), "moved_at": "2026-01-01T00:00:00.000Z"});
    let named = named.to_string();
    files.write(pointer, named.as_bytes()).unwrap();
    let prod = manifest(&[]);
    let two = entry(&skips, "gold.sales.two");
    let one = BTreeSet::from([fingerprint(&skips, "gold.sales.one")]);
    for (environment, prod, expected) in [
        ("dev", Some(&prod), BTreeSet::new()),
        ("prod", Some(&prod), one),
        // Without a manifest of `prod`, nothing was copied from it.
        ("prod", None, BTreeSet::new()),
    ] {
        let mut copied = entry(&skips, "gold.sales.one");
        copied["location"] = json!(located(&read, environment));
        let current = serde_json::to_vec(&manifest(&[copied, two.clone()])).unwrap();
        let catalog = CatalogStore::local(&files, Path::new("/p/mergus/published"));
        catalog.write_manifest(&id, &current).unwrap();
        let start = (prod, false);
        let of = (&read, &skips);
        let found = published_results(&files, of, &target(&read, "dev"), "dev", start);
        assert_eq!(found, expected, "{environment}");
        files
            .remove_dir_all(Path::new("/p/mergus/published/catalog/manifests"))
            .unwrap();
    }
}

/// MG-REQ-1202.1: an entry copied from `prod` is read in its gold, when it is another one.
#[test]
fn mg_req_1202_1_only_a_table_copied_from_another_gold_is_read_elsewhere() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let skips = plan(
        &read,
        &["gold.sales.one", "gold.sales.two"],
        &["gold.sales.one"],
    );
    let prod = manifest(&[entry(&skips, "gold.sales.one")]);
    let other = ProdGold::of(Some(&prod), &target(&read, "dev").stores);
    assert!(other.is_some());
    let published = manifest(&[entry(&skips, "gold.sales.two")]);
    for (gold, shares_prod, expected) in [
        (other.as_ref(), false, [true, false]),
        (other.as_ref(), true, [false, false]),
        (None, false, [false, false]),
    ] {
        let start = ((Some(&published), Some(&prod)), shares_prod, gold);
        let found = tables(
            (&files, Path::new(WORK), &BTreeMap::new()),
            &read,
            &skips,
            start,
        )
        .unwrap()
        .planned;
        let elsewhere: Vec<bool> = found.iter().map(|table| table.elsewhere).collect();
        assert_eq!(elsewhere, expected, "{shares_prod}");
    }
}

/// MG-REQ-0719: a result the plan names and that is not in work stops the publication.
#[test]
fn mg_req_0719_a_publication_without_a_result_fails() {
    let files = SimFileSystem::new();
    let read = project(&files);
    let database = RealDatabase::new(Path::new("/none"));
    let ended = with_ports((&files, &database), &|_| Ok(()), |ports| {
        let plan = plan(&read, &["gold.sales.one"], &[]);
        publish_run(ports, &read, &plan, &target(&read, "dev"))
    });
    let Err(PublishError::Check { failure, .. }) = ended else {
        panic!("{:?}", ended.err());
    };
    assert_eq!(failure.name, "candidates");
}
