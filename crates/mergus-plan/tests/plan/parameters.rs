//! MG-REQ-0696: the project parameters a model reads enter its fingerprint, and only its own.

use std::collections::BTreeMap;

use mergus_contracts::hash::sha256_hex;
use mergus_plan::{
    FingerprintInputs, Instant, PlanModel, PlanRequest, fingerprint, parameter_entry,
};
use serde_json::{Value, json};

use crate::common::{fingerprint_of, planned, request, shop};

/// The models of [`shop`].
const MODELS: [&str; 3] = ["dim_customer", "fact_sales", "stg_orders"];

/// The fingerprint of each of [`MODELS`] when `reader` reads the parameter `min`, of the type
/// `data_type` and the value `value`.
fn prints(reader: &str, data_type: &str, value: &Value) -> [String; 3] {
    let mut request = request(&MODELS);
    let read = BTreeMap::from([("min".to_owned(), parameter_entry(data_type, value))]);
    request.parameters.insert(reader.to_owned(), read);
    let plan = planned(&shop(), &request);
    MODELS.map(|model| fingerprint_of(&plan, model))
}

#[test]
fn mg_req_0696_parameter_changes_refingerprint_readers_only() {
    // `stg_orders` reads it: `fact_sales` reads `stg_orders`, and `dim_customer` does not.
    let [customer, sales, orders] = prints("stg_orders", "BIGINT", &json!(1));
    let [same, changed_sales, changed_orders] = prints("stg_orders", "BIGINT", &json!(2));
    assert_eq!(customer, same);
    assert_ne!(sales, changed_sales);
    assert_ne!(orders, changed_orders);
    // The last model reads it: nothing before it changes.
    let [customer, sales, orders] = prints("fact_sales", "BIGINT", &json!(1));
    let [same_customer, changed, same_orders] = prints("fact_sales", "BIGINT", &json!(2));
    assert_eq!([customer, orders], [same_customer, same_orders]);
    assert_ne!(sales, changed);
}

/// The definition hash of each of [`MODELS`] when `edit` changed the models and the request.
#[cfg(test)]
fn definitions(edit: impl Fn(&mut Vec<PlanModel>, &mut PlanRequest)) -> [String; 3] {
    let (mut models, mut request) = (shop(), request(&MODELS));
    edit(&mut models, &mut request);
    let plan = planned(&models, &request);
    MODELS.map(|model| plan.definition(model).unwrap().to_owned())
}

#[test]
fn mg_req_1201_1_parameters_and_macros_enter_the_definition_of_their_users() {
    let base = definitions(|_, _| {});
    let parameter = |value: i64| {
        definitions(|_, request| {
            let read =
                BTreeMap::from([("min".to_owned(), parameter_entry("BIGINT", &json!(value)))]);
            request.parameters.insert("stg_orders".to_owned(), read);
        })
    };
    let called = |hash: &str| {
        definitions(|models, request| {
            let input = "macro:net".to_owned();
            let orders = models.iter_mut().find(|model| model.name == "stg_orders");
            orders.unwrap().inputs.insert(input.clone());
            request.versions.insert(input, Some(hash.to_owned()));
        })
    };
    let found = [
        base,
        parameter(1),
        parameter(2),
        called("sha256:aa"),
        called("sha256:bb"),
    ];
    for (at, one) in found.iter().enumerate() {
        for other in &found[..at] {
            // `dim_customer` uses neither: it keeps its hash. `fact_sales` reads `stg_orders`.
            assert_eq!(one[0], other[0]);
            assert_ne!(one[1], other[1]);
            assert_ne!(one[2], other[2]);
        }
    }
}

#[test]
fn mg_req_0696_the_type_tells_values_that_json_does_not() {
    let day = json!("2026-04-01");
    let of = |data_type: &str, value: &Value| prints("fact_sales", data_type, value)[1].clone();
    assert_ne!(of("DATE", &day), of("VARCHAR", &day));
    assert_ne!(of("BIGINT", &json!(1)), of("DOUBLE", &json!(1.0)));
}

#[test]
fn mg_req_0696_the_member_parameters_holds_the_type_and_the_value() {
    let parameters = BTreeMap::from([(
        "since".to_owned(),
        parameter_entry("DATE", &json!("2026-04-01")),
    )]);
    let print = fingerprint(&FingerprintInputs {
        code: "SELECT 1\n",
        config: &BTreeMap::new(),
        inputs: &BTreeMap::new(),
        parameters: &parameters,
        engines: &BTreeMap::new(),
        output_contract: None,
    });
    let object = r#"{"code":"SELECT 1\n","config":{},"engines":{},"inputs":{},"output_contract":null,"parameters":{"since":{"type":"DATE","value":"2026-04-01"}}}"#;
    assert_eq!(print, sha256_hex(object.as_bytes()));
}

/// MG-REQ-0603: `$run_time` is the start of the run in microseconds, and `$run_date` its day,
/// also before 1970.
#[test]
fn mg_req_0603_the_run_parameters_are_the_start_of_the_run() {
    let at = |seconds| {
        let mut request = request(&MODELS);
        request.run_start = Some(Instant::from_unix_seconds(seconds).unwrap());
        (request.run_time(), request.run_date())
    };
    assert_eq!(at(2 * 86_400 + 5), (172_805_000_000, 2));
    assert_eq!(at(-1), (-1_000_000, -1));
    let request = request(&MODELS);
    assert_eq!((request.run_time(), request.run_date()), (0, 0));
}
