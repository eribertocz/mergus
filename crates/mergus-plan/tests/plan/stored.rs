//! Stored intermediates in the plan (MG-REQ-0526.3, MG-REQ-0526.4).

use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_plan::{Plan, PlanModel, PlanRequest, StoredTable, physical_name};
use serde_json::Value;

use crate::common::{fingerprint_of, planned, request, shop};

/// The shop project whose `stg_orders` has `materialize = true`.
fn stored_shop() -> Vec<PlanModel> {
    let mut models = shop();
    models[0]
        .config
        .insert("materialize".to_owned(), Value::from(true));
    models
}

/// The action and the reason of the step of `stg_orders` in `plan`.
#[cfg(test)]
fn step(plan: &Plan) -> (StepAction, StepReason) {
    let steps = &plan.document().steps;
    let found = steps.iter().find(|step| step.model == "stg_orders");
    found.map(|step| (step.action, step.reason)).unwrap()
}

/// `request` with the row of the table of `stg_orders`, whose fingerprint is `fingerprint`.
#[cfg(test)]
fn with_row(request: &PlanRequest, base: &Plan, fingerprint: &str, kept: bool) -> PlanRequest {
    let table = physical_name("stg_orders", base.definition("stg_orders").unwrap());
    let mut request = request.clone();
    let fingerprint = fingerprint.to_owned();
    let row = StoredTable { fingerprint, kept };
    request.stored.insert(table, row);
    request
}

#[test]
fn mg_req_0526_3_the_row_of_a_stored_intermediate_decides_its_step() {
    let compute = (StepAction::Compute, StepReason::NoResult);
    let skip = (StepAction::Skip, StepReason::ResultAvailable);
    let models = stored_shop();
    let plain = request(&["stg_orders", "fact_sales"]);
    let base = planned(&models, &plain);
    let print = fingerprint_of(&base, "stg_orders");
    assert_eq!(step(&base), compute);

    // The row has the fingerprint of the model, whoever wrote it.
    for kept in [false, true] {
        let request = with_row(&plain, &base, &print, kept);
        assert_eq!(step(&planned(&models, &request)), skip);
    }

    // A result in work is not a stored table: the model is computed and stored, unless the
    // environment never replaces the table (MG-REQ-0526.4).
    let mut in_work = plain.clone();
    in_work.available.insert(print.clone());
    assert_eq!(step(&planned(&models, &in_work)), compute);
    let other = with_row(&in_work, &base, "other", false);
    assert_eq!(step(&planned(&models, &other)), compute);
    let kept = with_row(&in_work, &base, "other", true);
    assert_eq!(step(&planned(&models, &kept)), skip);
    let kept = with_row(&plain, &base, "other", true);
    assert_eq!(step(&planned(&models, &kept)), compute);

    // A model that is not stored takes its result from work, and never from a row.
    let shop = shop();
    let base = planned(&shop, &plain);
    let print = fingerprint_of(&base, "stg_orders");
    let row = with_row(&plain, &base, &print, false);
    assert_eq!(step(&planned(&shop, &row)), compute);
    let mut in_work = plain;
    in_work.available.insert(print);
    assert_eq!(step(&planned(&shop, &in_work)), skip);
}

#[test]
fn mg_req_0526_3_a_stored_intermediate_left_out_is_not_stale() {
    let models = stored_shop();
    let plain = request(&["fact_sales"]);
    let base = planned(&models, &request(&["stg_orders"]));
    let stale = |request: &PlanRequest| -> Vec<String> {
        let plan = planned(&models, request);
        let found = &plan.document().stale_upstream;
        found.iter().map(|stale| stale.model.clone()).collect()
    };
    assert_eq!(stale(&plain), ["dim_customer", "stg_orders"]);
    let print = fingerprint_of(&base, "stg_orders");
    let stored = with_row(&plain, &base, &print, false);
    assert_eq!(stale(&stored), ["dim_customer"]);
}

#[test]
fn mg_req_1203_2_a_model_is_skipped_for_its_own_definition_only() {
    let shop = shop();
    let plain = request(&["stg_orders", "fact_sales"]);
    let base = planned(&shop, &plain);
    let reusing = |definition: &str| {
        let mut request = plain.clone();
        let of = ("stg_orders".to_owned(), definition.to_owned());
        request.reuse.extend([of]);
        planned(&shop, &request)
    };
    let own = reusing(base.definition("stg_orders").unwrap());
    assert_eq!(step(&own), (StepAction::Skip, StepReason::ResultAvailable));
    assert!(own.reused("stg_orders") && !own.reused("fact_sales"));
    let other = reusing("other");
    assert_eq!(step(&other), (StepAction::Compute, StepReason::NoResult));
    assert!(!other.reused("stg_orders"));
}
