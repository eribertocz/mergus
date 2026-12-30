//! What a plan names of its inputs, and how much of the graph it looks at (MG-REQ-1355.1).

use std::collections::{BTreeMap, BTreeSet};

use super::{plan, plan_graph};
use crate::graph::Graph;
use crate::{PlanModel, PlanRequest};

/// `inputs` read by their own names.
fn by_own_name<T: AsRef<str>>(inputs: &[T]) -> BTreeMap<String, String> {
    let names = inputs.iter().map(|input| input.as_ref().to_owned());
    names.map(|name| (name.clone(), name)).collect()
}

/// The fingerprint and step inputs of `fact_margin`, which uses the module `rates` valued `hash`
/// and reads the seed `raw.seed__countries` valued `seed`.
fn fact_margin(hash: &str, seed: &str) -> (String, Vec<String>) {
    let inputs = ["lib:rates", "raw.seed__countries"];
    let model = PlanModel {
        name: "fact_margin".to_owned(),
        model_id: "mdl_aaaaaaaaaaaaaaaa".to_owned(),
        code: "SELECT 1 FROM raw.seed__countries\n".to_owned(),
        config: BTreeMap::new(),
        inputs: by_own_name(&inputs),
        published: false,
        steps: Vec::new(),
    };
    let selected = BTreeSet::from(["fact_margin".to_owned()]);
    let mut request = PlanRequest::new("0.4.0", "dev", selected);
    request
        .versions
        .insert("lib:rates".to_owned(), Some(hash.to_owned()));
    request
        .versions
        .insert("raw.seed__countries".to_owned(), Some(seed.to_owned()));
    let planned = plan(&[model], &request).unwrap();
    let step = &planned.document().steps[0];
    (step.fingerprint.clone(), step.inputs.clone())
}

#[test]
fn mg_req_0618_module_and_seed_entries_enter_the_fingerprint_only() {
    let (base, inputs) = fact_margin("sha256:aa", "sha256:cc");
    assert_eq!(inputs, ["lib:rates", "raw.seed__countries"]);
    assert_eq!(base, fact_margin("sha256:aa", "sha256:cc").0);
    assert_ne!(base, fact_margin("sha256:bb", "sha256:cc").0);
    assert_ne!(base, fact_margin("sha256:aa", "sha256:dd").0);
}

/// The model `name`, which reads `inputs`.
fn reader(name: String, inputs: &[String]) -> PlanModel {
    PlanModel {
        name,
        model_id: "mdl_aaaaaaaaaaaaaaaa".to_owned(),
        code: "SELECT 1\n".to_owned(),
        config: BTreeMap::new(),
        inputs: by_own_name(inputs),
        published: false,
        steps: Vec::new(),
    }
}

/// `count` models, each reading the one before; the first reads a raw table.
fn chain(count: usize) -> Vec<PlanModel> {
    let input = |at: usize| match at.checked_sub(1) {
        Some(before) => format!("m{before:05}"),
        None => "raw.orders".to_owned(),
    };
    (0..count)
        .map(|at| reader(format!("m{at:05}"), &[input(at)]))
        .collect()
}

/// `count` models that read a raw table, and one that reads them all.
fn wide(count: usize) -> Vec<PlanModel> {
    let mut models: Vec<PlanModel> = (0..count)
        .map(|at| reader(format!("m{at:05}"), &["raw.orders".to_owned()]))
        .collect();
    let all: Vec<String> = models.iter().map(|model| model.name.clone()).collect();
    models.push(reader("wide".to_owned(), &all));
    models
}

/// `count` models in layers of 10, each reading two models of the layer before.
fn layered(count: usize) -> Vec<PlanModel> {
    let input = |at: usize, shift: usize| match at.checked_sub(10) {
        Some(above) => format!("m{:05}", above / 10 * 10 + (above + shift) % 10),
        None => ["raw.orders", "raw.lines"][shift].to_owned(),
    };
    (0..count)
        .map(|at| reader(format!("m{at:05}"), &[input(at, 0), input(at, 1)]))
        .collect()
}

/// The models and inputs that planning every second model of `models` looks at.
fn visits(models: &[PlanModel]) -> usize {
    let selected = models.iter().rev().step_by(2);
    let selected = selected.map(|model| model.name.clone()).collect();
    let mut request = PlanRequest::new("0.5.0", "dev", selected);
    for table in ["raw.orders", "raw.lines"] {
        request.versions.insert(table.to_owned(), None);
    }
    let graph = Graph::new(models).unwrap();
    let planned = plan_graph(&graph, &request).unwrap();
    assert!(planned.document().stale_upstream.len() > models.len() / 3);
    graph.visits.get()
}

#[test]
fn mg_req_1355_work_grows_with_the_change_in_a_plan() {
    for shape in [chain, wide, layered] {
        let (small, large) = (visits(&shape(100)), visits(&shape(400)));
        // The last layer of a graph, which nothing reads, is visited less than the others.
        let last = 30;
        assert!(large <= 4 * (small + last), "{small} visits, then {large}");
    }
}
