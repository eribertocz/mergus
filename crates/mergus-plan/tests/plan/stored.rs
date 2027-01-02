//! Stored results in the plan (MG-REQ-0531.2).

use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason};
use mergus_plan::{PHYSICAL_SUFFIX, Plan, PlanModel, PlanRequest};

use crate::common::{fingerprint_of, model, planned, request, shop};

/// The action and the reason of the step of `model` in `plan`.
#[cfg(test)]
fn step(plan: &Plan, model: &str) -> (StepAction, StepReason) {
    let steps = &plan.document().steps;
    let found = steps.iter().find(|step| step.model == model);
    found.map(|step| (step.action, step.reason)).unwrap()
}

/// `request` with the row of the table of `model`, whose fingerprint is `fingerprint`.
#[cfg(test)]
fn with_row(request: &PlanRequest, base: &Plan, model: &str, fingerprint: &str) -> PlanRequest {
    let mut request = request.clone();
    let table = base.table(model).unwrap();
    request.stored.insert(table, fingerprint.to_owned());
    request
}

#[test]
fn mg_req_0531_stored_result_known_by_its_fingerprint() {
    let compute = (StepAction::Compute, StepReason::NoResult);
    let skip = (StepAction::Skip, StepReason::ResultAvailable);
    let models = shop();
    let plain = request(&["stg_orders", "fact_sales"]);
    let base = planned(&models, &plain);
    let named = |model: &str| {
        let suffix = &base.definition(model).unwrap()[..PHYSICAL_SUFFIX];
        Some(format!("{model}__{suffix}"))
    };
    assert_eq!(base.table("stg_orders"), named("stg_orders"));
    assert_eq!(base.table("fact_sales"), named("fact_sales"));
    for model in ["stg_orders", "fact_sales"] {
        let print = fingerprint_of(&base, model);
        assert_eq!(step(&base, model), compute);
        // The row of its table has its fingerprint, whoever wrote it.
        let own = with_row(&plain, &base, model, &print);
        assert_eq!(step(&planned(&models, &own), model), skip, "{model}");
        // Its table holds the result of other inputs.
        let other = with_row(&plain, &base, model, "other");
        assert_eq!(step(&planned(&models, &other), model), compute, "{model}");
        // Its result was computed by a run that did not publish: it is not computed again.
        let mut in_work = other.clone();
        in_work.available.insert(print.clone());
        assert_eq!(step(&planned(&models, &in_work), model), skip, "{model}");
        // The fingerprint of another table says nothing of this one.
        let mut elsewhere = plain.clone();
        elsewhere.stored.insert("gold.other".to_owned(), print);
        assert_eq!(step(&planned(&models, &elsewhere), model), compute);
    }
}

#[test]
fn mg_req_0531_2_a_stored_result_left_out_is_not_stale() {
    let models = shop();
    let plain = request(&["fact_sales"]);
    let base = planned(&models, &request(&["stg_orders"]));
    let stale = |request: &PlanRequest| -> Vec<String> {
        let plan = planned(&models, request);
        let found = &plan.document().stale_upstream;
        found.iter().map(|stale| stale.model.clone()).collect()
    };
    assert_eq!(stale(&plain), ["dim_customer", "stg_orders"]);
    let print = fingerprint_of(&base, "stg_orders");
    let stored = with_row(&plain, &base, "stg_orders", &print);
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
    assert_eq!(
        step(&own, "stg_orders"),
        (StepAction::Skip, StepReason::ResultAvailable)
    );
    assert!(own.reused("stg_orders") && !own.reused("fact_sales"));
    let other = reusing("other");
    assert_eq!(
        step(&other, "stg_orders"),
        (StepAction::Compute, StepReason::NoResult)
    );
    assert!(!other.reused("stg_orders"));
}

/// The place of every model of the project is known, also of those that the plan leaves out.
#[test]
fn mg_req_0640_2_a_plan_says_where_each_table_is() {
    let gold = PlanModel {
        published: true,
        ..model("gold.sales.a", &["intermediate.c", "b"])
    };
    let models = [model("b", &[]), model("intermediate.c", &["b"]), gold];
    let plan = planned(&models, &request(&["gold.sales.a"]));
    let suffix = &plan.definition("gold.sales.a").unwrap()[..PHYSICAL_SUFFIX];
    let place = |model: &str| plan.place(model).unwrap().rsplit_once("__").unwrap();
    assert_eq!(place("gold.sales.a"), ("gold.sales.a", suffix));
    assert_eq!(place("intermediate.c").0, "intermediate.c");
    assert_eq!(place("b").0, "intermediate.b");
    assert_eq!(plan.place("gold.other"), None);
}
