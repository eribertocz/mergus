//! MG-REQ-0719: stage 6 of a run, from its project and its plan.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use mergus_cycle::{ReadPorts, plan_project, read_project};
use mergus_plan::{Plan, PlanRequest};
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_ports::{CancelToken, FileSystem};
use mergus_project::ReadProject;
use mergus_publish::{
    NoRecorder, PublicationStep, PublishError, RunPublication, publication_target, publish_run,
};
use mergus_sim::{SimEnvironment, SimFileSystem, SimProcess, SimRandom};

use super::fixture::clock;
use crate::stores::own_store;

const ROOT: &str = "/p";

/// A project of the files `texts`.
#[cfg(test)]
fn project(texts: &[(&str, &str)]) -> SimFileSystem {
    let files = SimFileSystem::new();
    for (path, text) in texts {
        let path = Path::new(ROOT).join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    files
}

#[cfg(test)]
fn read(files: &SimFileSystem) -> ReadProject {
    let ports = ReadPorts {
        files,
        parser: &RealSqlParser::new(),
        python: None,
        database: None,
    };
    read_project(&ports, Path::new(ROOT)).unwrap()
}

/// The plan of `orders`, the model of `project`.
#[cfg(test)]
fn plan(project: &ReadProject) -> Plan {
    let request = PlanRequest::new(
        "0.0.0",
        "prod",
        BTreeSet::from(["gold.sales.orders".to_owned()]),
    );
    plan_project(project, &request, &BTreeSet::new()).unwrap()
}

// size: one run: its project, its plan and its ports, without the candidate
/// A gold model whose candidate is not in the work zone stops the publication: a run that
/// publishes nothing never looks like one that was cancelled.
#[test]
fn mg_req_0719_a_run_without_its_candidate_fails() {
    let files = project(&[
        (
            "code/project.toml",
            "name = \"sales\"\n[warehouse]\nlocation = \"/gold\"\n",
        ),
        (
            "code/models/gold/sales/orders.model.yaml",
            "pauta: 1\nname: gold.sales.orders\ncode: {duckdb: orders.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("code/ossie/latest", "sales.yaml"),
        ("code/ossie/sales.yaml", ""),
    ]);
    let read = read(&files);
    let plan = plan(&read);
    let target = publication_target(&files, &read, own_store(&read))
        .unwrap()
        .unwrap();
    let cancel = CancelToken::new();
    let publication = RunPublication {
        files: &files,
        database: &RealDatabase::new(&Path::new(ROOT).join("cache")),
        parser: &RealSqlParser::new(),
        process: &SimProcess::new(),
        environment_variables: &SimEnvironment::default(),
        clock: &clock(),
        adapter_clock: Arc::new(clock()),
        random: &SimRandom::new(3),
        cancel: &cancel,
        run_id: "run",
        environment: "prod",
        prod: None,
        shares_prod: false,
        source_commit: None,
        mergus_version: "0.0.0",
        work: Path::new("/work"),
        scratch: Path::new(ROOT),
        witness: None,
        quality: &NoRecorder,
        pii_key: None,
        force_schema: None,
        lease: None,
        breaches: &BTreeMap::new(),
        older: &BTreeMap::new(),
        accepted: &std::collections::BTreeSet::new(),
        extracted: &BTreeMap::new(),
        named: &BTreeMap::new(),
        judge: &|_| Ok(()),
    };
    let Err(PublishError::Check { step, failure }) =
        publish_run(&publication, &read, &plan, &target)
    else {
        panic!("the publication did not fail in a check");
    };
    assert_eq!(step, PublicationStep::Tests);
    assert_eq!(failure.code, Some("MG-0704"));
}
