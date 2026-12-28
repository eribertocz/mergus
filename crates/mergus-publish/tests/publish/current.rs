//! What `prod` published, read back through the configuration of the project: its gold
//! (MG-REQ-1206.2), its current manifest (MG-REQ-1229), its chain (MG-REQ-1054.3) and what a
//! run still has to test (MG-REQ-0712).

#![cfg(test)]

use std::collections::BTreeSet;
use std::path::Path;

use mergus_cycle::{ReadPorts, plan_project, read_project};
use mergus_plan::PlanRequest;
use mergus_ports::FileSystem;
use mergus_ports::real::RealSqlParser;
use mergus_project::{ReadProject, read_configuration};
use mergus_publish::{
    ManifestChain, ManifestChainError, TestPlan, current_manifest, manifest_chain, prod_gold,
    publication_target, publish, semantic_model,
};
use mergus_sim::{SimFileSystem, SimRandom};

use crate::stage6::fixture::{
    Checks, Files, Gold, Log, catalog, clock, done, levels, stage, written,
};

const ROOT: &str = "/p";

/// The environment `dev` has a gold of its own; that of `prod` is the one of the fixture.
const PROJECT: &str = "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/gold\"\n\
                       [environments.dev]\ngold = { profile = \"local\", location = \"dev\" }\n";

/// The project of one gold model, `orders`, with its Ossie model.
fn project(files: &dyn FileSystem) -> ReadProject {
    for (path, text) in [
        ("/p/project.toml", PROJECT),
        ("/p/models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("/p/ossie/latest", "model.yaml"),
        ("/p/ossie/model.yaml", "name: sales"),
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
    let store = catalog(files);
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
    assert_eq!(prod_gold(&configuration).unwrap().location, "/gold");
    let project = b"name = \"sales\"\n[raw]\nprofile = \"local\"\nlocation = \"raw\"\n";
    files.write(Path::new("/p/project.toml"), project).unwrap();
    let configuration = read_configuration(&files, Path::new(ROOT)).unwrap();
    assert_eq!(prod_gold(&configuration), None);
}

#[test]
fn mg_req_1229_the_current_manifest_and_its_chain_are_read_from_the_declared_gold() {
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
    let manifest = Path::new("/gold/catalog/manifests").join(format!("{first}.json"));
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

    let latest = Path::new("/gold/catalog/envs/prod/latest");
    files.write(latest, b"?").unwrap();
    for error in [current("prod").unwrap_err(), chain("prod").unwrap_err()] {
        assert!(matches!(error, ManifestChainError::Unreadable { .. }));
    }
}

/// The plan skips `orders`, whose result an earlier run left: the run tests it only while the
/// published table holds another one.
#[test]
fn mg_req_0712_a_result_is_tested_until_it_is_published() {
    let files = Files::new(&Log::default());
    let read = project(&files);
    let request = PlanRequest::new("0.8.0", "prod", BTreeSet::from(["orders".to_owned()]));
    let first = plan_project(&read, &request, &BTreeSet::new()).unwrap();
    let fingerprint = first.document().steps[0].fingerprint.clone();
    let available = BTreeSet::from([fingerprint.clone()]);
    let plan = plan_project(&read, &request, &available).unwrap();
    let step = &plan.document().steps[0];
    let target = publication_target(&files, &read).unwrap().unwrap();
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

#[test]
fn mg_req_0719_4_the_ossie_model_is_a_file_beside_the_name_of_the_last_one() {
    let files = SimFileSystem::new();
    project(&files);
    let root = Path::new(ROOT);
    let model = |latest: &str| {
        let path = root.join("ossie/latest");
        files.write(&path, latest.as_bytes()).unwrap();
        semantic_model(&files, root)
    };
    let expected = root.join("ossie/model.yaml");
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
