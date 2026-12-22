//! MG-REQ-0105: the plan document, whole, is compared with a snapshot. A change of the plan
//! is accepted by reviewing the change of the `.snap` file.

#[cfg(test)]
use crate::common;

use common::{model, planned, request, shop, step, with_steps};
use mergus_plan::{Engine, Plan};

/// The document of `plan`, with the members in the order of its canonical JSON.
#[cfg(test)]
fn shown(plan: &Plan) -> String {
    serde_json::to_string_pretty(plan.valid().value()).unwrap()
}

#[test]
fn mg_req_0105_plan_snapshots() {
    let plan = planned(
        &shop(),
        &request(&["dim_customer", "fact_sales", "stg_orders"]),
    );
    insta::assert_snapshot!("plan_of_shop", shown(&plan));

    let rated = with_steps(
        "rated",
        vec![
            step("orders", Engine::Duckdb, &["id BIGINT", "eur DOUBLE"], &[]),
            step(
                "rated",
                Engine::Polars,
                &["id BIGINT", "usd DOUBLE"],
                &[("orders", "id"), ("orders", "eur")],
            ),
        ],
    );
    let models = [rated, model("totals", &["rated"])];
    let plan = planned(&models, &request(&["rated", "totals"]));
    insta::assert_snapshot!("plan_of_steps", shown(&plan));
}
