//! Storage, backfill and history options: MG-REQ-0389, MG-REQ-0657 and MG-REQ-0661.

#![cfg(test)]

use crate::common;

use common::refresh::{configured, day, periods, plan_of, range, refresh_errors, step_of, texts};
use common::{model, planned, request};
use mergus_contracts::generated::mergus_plan_v1::{StepAction, StepReason, StepRefresh};
use mergus_plan::{
    Backfill, By, Deletes, PlanError, Refresh, RefreshError, Storage, plan, refresh,
};
use serde_json::json;

#[test]
fn mg_req_0389_every_model_is_stored_and_gold_is_published() {
    let mut published = model("fact_sales", &["int_orders"]);
    published.published = true;
    let plan = planned(
        &[published, model("int_orders", &[])],
        &request(&["fact_sales", "int_orders"]),
    );
    assert_eq!(plan.storage("fact_sales"), Some(Storage::Published));
    assert_eq!(plan.storage("int_orders"), Some(Storage::Internal));
    assert_eq!(plan.storage("unknown"), None);
}

#[test]
fn mg_req_0657_backfill_recomputes_range() {
    let weekly = configured(
        "fact_sales",
        &[],
        &[
            ("refresh", json!("incremental")),
            ("partition_by", json!("date_trunc('week', sold_at)")),
        ],
    );
    let mut request = request(&["fact_sales"]);
    request.affected.insert(
        "fact_sales".to_owned(),
        vec![range(day(2026, 6, 1), day(2026, 6, 8))],
    );
    request.backfill.insert(
        "fact_sales".to_owned(),
        Backfill {
            from: day(2026, 3, 4),
            to: day(2026, 3, 18),
        },
    );
    let first = planned(std::slice::from_ref(&weekly), &request);
    let step = step_of(&first, "fact_sales");
    assert_eq!(
        periods(step),
        vec![
            texts("2026-03-02T00:00:00Z", "2026-03-23T00:00:00Z"),
            texts("2026-06-01T00:00:00Z", "2026-06-08T00:00:00Z"),
        ]
    );

    // Whatever the changes: an available result is still recomputed.
    request.affected.clear();
    request.available.insert(step.fingerprint.clone());
    let again = planned(std::slice::from_ref(&weekly), &request);
    let step = step_of(&again, "fact_sales");
    assert_eq!(step.action, StepAction::Compute);
    assert_eq!(step.reason, StepReason::NoResult);
    assert_eq!(
        periods(step),
        vec![texts("2026-03-02T00:00:00Z", "2026-03-23T00:00:00Z")]
    );
}

#[test]
fn mg_req_0657_1_a_backfill_is_of_a_selected_model_and_ends_after_it_starts() {
    let daily = configured(
        "fact_sales",
        &[],
        &[
            ("refresh", json!("incremental")),
            ("partition_by", json!("date_trunc('day', sold_at)")),
        ],
    );
    let of = |model: &str, to| {
        let mut request = request(&["fact_sales"]);
        let from = day(2026, 3, 4);
        request
            .backfill
            .insert(model.to_owned(), Backfill { from, to });
        plan(std::slice::from_ref(&daily), &request)
    };
    // Up to its own start, a backfill holds no instant, and is not inverted.
    for to in [day(2026, 3, 4), day(2026, 3, 5)] {
        assert!(of("fact_sales", to).is_ok());
    }
    assert!(matches!(
        of("fact_sales", day(2026, 3, 3)),
        Err(PlanError::InvertedBackfill(model)) if model == "fact_sales"
    ));
    assert!(matches!(
        of("dim_day", day(2026, 3, 5)),
        Err(PlanError::UnknownBackfill(model)) if model == "dim_day"
    ));
}

#[test]
fn mg_req_0657_model_without_partition_rejected() {
    let mut request = request(&["fact_sales"]);
    request.backfill.insert(
        "fact_sales".to_owned(),
        Backfill {
            from: day(2026, 3, 4),
            to: day(2026, 3, 18),
        },
    );
    let by_key = configured(
        "fact_sales",
        &[],
        &[
            ("refresh", json!("incremental")),
            ("key", json!("order_id")),
        ],
    );
    let errors = refresh_errors(plan(&[by_key], &request).unwrap_err());
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), "MG-0606");
    assert_eq!(
        errors[0].to_string(),
        "model `fact_sales` cannot be backfilled: its declaration has no `parts`, so it has no \
         periods to compute again; run it without a backfill"
    );
}

#[test]
fn mg_req_0657_full_and_history_backfilled_whole() {
    let mut request = request(&["fact_sales"]);
    request.backfill.insert(
        "fact_sales".to_owned(),
        Backfill {
            from: day(2026, 3, 4),
            to: day(2026, 3, 18),
        },
    );
    let full = configured(
        "fact_sales",
        &[],
        &[("partition_by", json!("date_trunc('month', sold_at)"))],
    );
    let first = planned(std::slice::from_ref(&full), &request);
    request
        .available
        .insert(step_of(&first, "fact_sales").fingerprint.clone());
    let backfilled = planned(std::slice::from_ref(&full), &request);
    let step = step_of(&backfilled, "fact_sales");
    assert_eq!(step.action, StepAction::Compute);
    assert_eq!(step.reason, StepReason::NoResult);
    assert_eq!(step.refresh, StepRefresh::Full);
    assert_eq!(step.periods, None);

    let history = configured(
        "fact_sales",
        &[],
        &[
            ("refresh", json!("history")),
            ("key", json!("order_id")),
            ("by", json!("updated_at")),
            ("partition_by", json!("date_trunc('month', sold_at)")),
        ],
    );
    let errors = refresh_errors(plan(std::slice::from_ref(&history), &request).unwrap_err());
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code(), "MG-0606");
    assert_eq!(
        errors[0].to_string(),
        "history model `fact_sales` cannot be backfilled without confirming the rebuild of its \
         history; a backfill rebuilds every version it holds"
    );
    request.history_rebuild_confirmed = true;
    let rebuilt = planned(&[history], &request);
    let step = step_of(&rebuilt, "fact_sales");
    assert_eq!(step.action, StepAction::Compute);
    assert_eq!(step.reason, StepReason::NoResult);
    assert_eq!(step.periods, None);
}

#[test]
fn mg_req_0661_history_requires_key_and_by() {
    let full = configured(
        "dim_customer",
        &[],
        &[
            ("refresh", json!("history")),
            ("key", json!("customer_id")),
            ("by", json!(["segment", "city"])),
        ],
    );
    assert_eq!(
        refresh(&full).unwrap(),
        Refresh::History {
            key: vec!["customer_id".to_owned()],
            by: By::Columns(vec!["segment".to_owned(), "city".to_owned()]),
            deletes: Deletes::Ignore,
        }
    );
    let mut closing = full.clone();
    closing.config.insert("by".to_owned(), json!("updated_at"));
    closing.config.insert("deletes".to_owned(), json!("close"));
    assert_eq!(
        refresh(&closing).unwrap(),
        Refresh::History {
            key: vec!["customer_id".to_owned()],
            by: By::Column("updated_at".to_owned()),
            deletes: Deletes::Close,
        }
    );
    let plan = planned(&[full], &request(&["dim_customer"]));
    assert_eq!(step_of(&plan, "dim_customer").refresh, StepRefresh::Full);
    assert_eq!(step_of(&plan, "dim_customer").incremental, None);

    let bare = configured("dim_customer", &[], &[("refresh", json!("history"))]);
    let error = refresh_errors(refresh(&bare).unwrap_err()).remove(0);
    assert_eq!(error.code(), "MG-0605");
    assert_eq!(
        error.to_string(),
        "history model `dim_customer` does not declare `key` and `by`; declare the business \
         key and the column or columns that detect a change"
    );
    let errors = refresh_errors(plan_of(&[
        bare,
        configured("fact_sales", &[], &[("refresh", json!("incremental"))]),
    ]));
    let codes: Vec<&str> = errors.iter().map(RefreshError::code).collect();
    assert_eq!(codes, ["MG-0605", "MG-0604"]);
}

#[test]
fn mg_req_0661_history_missing_one_option() {
    let without_by = configured(
        "dim_customer",
        &[],
        &[("refresh", json!("history")), ("key", json!("customer_id"))],
    );
    let error = refresh_errors(refresh(&without_by).unwrap_err()).remove(0);
    assert_eq!(error.code(), "MG-0605");
    assert_eq!(
        error.to_string(),
        "history model `dim_customer` does not declare `by`; declare the business key and the \
         column or columns that detect a change"
    );
    let without_key = configured(
        "dim_customer",
        &[],
        &[("refresh", json!("history")), ("by", json!(["segment"]))],
    );
    let error = refresh_errors(refresh(&without_key).unwrap_err()).remove(0);
    assert_eq!(error.code(), "MG-0605");
    assert_eq!(
        error.to_string(),
        "history model `dim_customer` does not declare `key`; declare the business key and the \
         column or columns that detect a change"
    );
}
