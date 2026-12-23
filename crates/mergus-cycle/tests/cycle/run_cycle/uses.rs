//! What the plan and the steps of a read project take from its parameters (MG-REQ-0694,
//! MG-REQ-0696) and macros (MG-REQ-0644).

use std::collections::{BTreeMap, BTreeSet};

use mergus_cycle::{add_uses, plan_project};
use mergus_plan::PlanRequest;
use mergus_ports::real::RealSqlParser;
use mergus_project::{ReadProject, read_sql_step};
use serde_json::json;

use super::fixture::{plan, project, read};

/// `large` reads the parameter `min_id`, `dated` a parameter of the run, and `plain` none.
#[cfg(test)]
fn parameters(min_id: &str) -> ReadProject {
    let toml = format!("name = \"sales\"\n[parameters]\nmin_id = {min_id}\n");
    read(&project(&[
        ("project.toml", &toml),
        ("models/large.sql", "SELECT $min_id AS id"),
        ("models/dated.sql", "SELECT $run_date AS day"),
        ("models/plain.sql", "SELECT 1 AS id"),
    ]))
}

/// The names of the models whose step has another fingerprint in the plan of `after` than in
/// that of `before`.
#[cfg(test)]
fn changed(before: &ReadProject, after: &ReadProject) -> Vec<String> {
    let steps = |project: &ReadProject| -> BTreeMap<String, String> {
        let planned = plan(project, &BTreeSet::new(), 1);
        let steps = planned.document().steps.iter();
        steps
            .map(|step| (step.model.clone(), step.fingerprint.clone()))
            .collect()
    };
    let (before, after) = (steps(before), steps(after));
    assert_eq!(before.len(), after.len());
    let differs = |(name, print): (String, String)| (before[&name] != print).then_some(name);
    after.into_iter().filter_map(differs).collect()
}

#[test]
fn mg_req_0696_the_plan_takes_the_parameters_of_their_readers() {
    let one = parameters("1");
    assert!(changed(&one, &parameters("1")).is_empty());
    assert_eq!(changed(&one, &parameters("2")), ["large"]);

    let mut request = PlanRequest::new("0.9.0", "dev", BTreeSet::new());
    for model in &one.models {
        let reads = (model.parameters.as_slice(), &one.configuration.parameters);
        add_uses(&mut request, &model.options.name, &model.macros, reads);
    }
    let min_id = json!({"type": "BIGINT", "value": 1});
    let large = BTreeMap::from([("min_id".to_owned(), min_id)]);
    // Neither a model that reads none nor one that reads only those of the run is there.
    assert_eq!(
        request.parameters,
        BTreeMap::from([("large".to_owned(), large)])
    );
}

#[test]
fn mg_req_0644_2_the_plan_takes_the_hash_of_each_macro() {
    let using = |hash: &str| {
        let mut project = parameters("1");
        let plain = project.models.iter_mut();
        for model in plain.filter(|model| model.options.name == "plain") {
            model.macros = BTreeMap::from([("macro:net".to_owned(), hash.to_owned())]);
        }
        project
    };
    let one = using("sha256:1");
    assert_eq!(changed(&one, &using("sha256:2")), ["plain"]);
    // Without its hash the plan would stop: an input with no version.
    let request = PlanRequest::new("0.9.0", "dev", BTreeSet::new());
    assert!(plan_project(&one, &request, &BTreeSet::new()).is_ok());
}

#[test]
fn mg_req_0694_a_read_project_knows_what_its_steps_may_name() {
    let known = parameters("1").known();
    assert!(known.resolves("", "", "plain"));
    assert!(!known.resolves("", "", "other"));
    let parser = RealSqlParser::new();
    let text = b"SELECT $min_id AS id FROM plain";
    let step = read_sql_step("models/new.sql", text, &known, &parser).unwrap();
    assert_eq!(step.parameters, ["min_id"]);
}
