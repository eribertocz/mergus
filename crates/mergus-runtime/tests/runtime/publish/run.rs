//! MG-REQ-0719: stage 6 of a run, from its project and its plan.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use mergus_ports::CancelToken;
use mergus_ports::real::{RealDatabase, RealSqlParser};
use mergus_runtime::{
    NoRecorder, PublicationStep, PublishError, RunPublication, publication_target, publish_run,
};
use mergus_sim::{SimEnvironment, SimProcess, SimRandom};

use super::fixture::clock;
use crate::run_cycle::fixture::{at, plan, project, read, root};

/// A gold model whose candidate is not in the work zone stops the publication: a run that
/// publishes nothing never looks like one that was cancelled.
#[test]
fn mg_req_0719_a_run_without_its_candidate_fails() {
    let files = project(&[
        (
            "project.toml",
            "name = \"sales\"\n[gold]\nprofile = \"local\"\nlocation = \"/gold\"\n",
        ),
        ("models/gold/sales/orders.sql", "SELECT 1 AS id"),
        ("ossie/latest", "sales.yaml"),
        ("ossie/sales.yaml", ""),
    ]);
    let read = read(&files);
    let plan = plan(&read, &BTreeSet::new(), 1);
    let target = publication_target(&files, &read).unwrap().unwrap();
    let cancel = CancelToken::new();
    let publication = RunPublication {
        files: &files,
        database: &RealDatabase::new(&at("cache")),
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
        every: None,
        source_commit: None,
        mergus_version: "0.0.0",
        scratch: root(),
        witness: None,
        quality: &NoRecorder,
        pii_key: None,
        force_schema: None,
        lease: None,
        breaches: &BTreeMap::new(),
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
