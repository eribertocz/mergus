//! Column names DuckDB cannot tell apart are numbered: MG-REQ-0639.

use crate::common;

use common::{planned, request, step, with_steps};

use mergus_plan::{Engine, ModelStep, numbered, renumbered, stored_names};

/// The stored names of `names`, as `&str`s compared easily.
fn stored(names: &[&str]) -> Vec<String> {
    stored_names(names)
}

/// The lines of `numbered`, as the plan and the run report write them.
fn lines(numbered: &[mergus_plan::Numbered]) -> Vec<String> {
    numbered.iter().map(ToString::to_string).collect()
}

#[test]
fn mg_req_0639_clashing_column_names_numbered() {
    assert_eq!(stored(&["nombre", "Nombre"]), ["nombre", "Nombre_1"]);
    assert_eq!(stored(&["Nombre", "nombre"]), ["Nombre", "nombre_1"]);
    assert_eq!(stored(&["id", "id"]), ["id", "id_1"]);
    assert_eq!(
        stored(&["nombre", "Nombre", "NOMBRE"]),
        ["nombre", "Nombre_1", "NOMBRE_2"]
    );
    assert_eq!(stored(&["a", "A", "a_1"]), ["a", "A_2", "a_1"]);
    // No other name changes, and nothing is dropped.
    assert_eq!(stored(&["id", "amount", "Day"]), ["id", "amount", "Day"]);
    assert!(stored(&[]).is_empty());
}

#[test]
fn mg_req_0639_a_numbered_name_is_never_one_an_earlier_number_took() {
    assert_eq!(
        stored(&["x", "X", "x_1", "X_1"]),
        ["x", "X_2", "x_1", "X_1_1"]
    );
    assert_eq!(stored(&["b_1", "b", "B"]), ["b_1", "b", "B_2"]);
}

#[test]
fn mg_req_0639_the_line_names_the_model_the_step_and_the_first_name() {
    let found = renumbered("customers", "customers", &["nombre", "Nombre", "NOMBRE"]);
    assert_eq!(
        lines(&found),
        [
            "customers, step customers: Nombre is stored as Nombre_1, because nombre exists",
            "customers, step customers: NOMBRE is stored as NOMBRE_2, because nombre exists",
        ]
    );
    assert!(renumbered("customers", "customers", &["id", "name"]).is_empty());
}

/// `load` on DuckDB, `prepare` on Polars read only by Polars, `score` on Polars read by
/// DuckDB, `publish` on DuckDB, `result` on Polars: the model's result.
fn mixed() -> Vec<ModelStep> {
    let clash = ["a INTEGER", "A INTEGER"];
    vec![
        step("load", Engine::Duckdb, &clash, &[]),
        step("prepare", Engine::Polars, &clash, &[("load", "a")]),
        step("score", Engine::Polars, &clash, &[("prepare", "a")]),
        step("publish", Engine::Duckdb, &clash, &[("score", "A")]),
        step("result", Engine::Polars, &clash, &[("publish", "a")]),
    ]
}

#[test]
fn mg_req_0639_a_polars_step_read_only_by_polars_keeps_its_names() {
    let model = with_steps("orders", mixed());
    let line = |step: &str| format!("orders, step {step}: A is stored as A_1, because a exists");
    let expected = [line("load"), line("score"), line("publish"), line("result")];
    assert_eq!(lines(&numbered(std::slice::from_ref(&model))), expected);

    // The plan carries the same lines, the same in every plan.
    let plan = planned(std::slice::from_ref(&model), &request(&["orders"]));
    assert_eq!(lines(plan.numbered()), expected);
    let again = planned(&[model], &request(&["orders"]));
    assert_eq!(plan.numbered(), again.numbered());
}
