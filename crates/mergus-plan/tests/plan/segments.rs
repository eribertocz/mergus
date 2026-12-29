//! Segments and boundaries of a model: MG-REQ-0631, MG-REQ-0632, MG-REQ-0635 and
//! MG-REQ-0747.

use crate::common;

use common::{names, planned, request, step, with_steps};
use std::collections::BTreeMap;

use mergus_plan::{Engine, ModelStep, PlanModel, segment};
use mergus_project::{Identifier, ModelOptions, Publication};
use serde_json::{Value, json};

/// `load` and `clean` on DuckDB, `score` on Polars, `publish` on DuckDB.
fn mixed() -> Vec<ModelStep> {
    let all = ["id INTEGER", "amount DOUBLE", "note VARCHAR", "day DATE"];
    vec![
        step("load", Engine::Duckdb, &all, &[]),
        step(
            "clean",
            Engine::Duckdb,
            &all,
            &[
                ("load", "id"),
                ("load", "amount"),
                ("load", "note"),
                ("load", "day"),
            ],
        ),
        step(
            "score",
            Engine::Polars,
            &["id INTEGER", "score DOUBLE"],
            &[("clean", "day"), ("clean", "id"), ("clean", "amount")],
        ),
        step(
            "publish",
            Engine::Duckdb,
            &["id INTEGER", "day DATE", "score DOUBLE"],
            &[("score", "score"), ("score", "id"), ("clean", "day")],
        ),
    ]
}

/// The plan JSON of the only step of `stg_orders` made of `steps`.
fn planned_step(steps: Vec<ModelStep>) -> Value {
    let request = request(&["stg_orders"]);
    let plan = planned(&[with_steps("stg_orders", steps)], &request);
    plan.valid().value()["steps"][0].clone()
}

/// The names of `names`, owned.
fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn mg_req_0631_consecutive_steps_fused() {
    let found: Vec<(usize, Engine, Vec<String>)> = segment(&mixed())
        .segments
        .into_iter()
        .map(|segment| (segment.index, segment.engine, segment.steps))
        .collect();
    assert_eq!(
        found,
        vec![
            (0, Engine::Duckdb, owned(&["load", "clean"])),
            (1, Engine::Polars, owned(&["score"])),
            (2, Engine::Duckdb, owned(&["publish"])),
        ]
    );
    let step = planned_step(mixed());
    assert_eq!(
        step["segments"][0],
        json!({"index": 0, "engine": "duckdb", "steps": ["load", "clean"]})
    );
    assert_eq!(step["segments"][1]["steps"], json!(["score"]));
    assert_eq!(step["segments"].as_array().map(Vec::len), Some(3));
}

#[test]
fn mg_req_0631_one_engine_is_one_segment() {
    let steps = vec![
        step("a", Engine::Polars, &["x BIGINT"], &[]),
        step("b", Engine::Polars, &["x BIGINT"], &[("a", "x")]),
    ];
    let planned = segment(&steps);
    assert_eq!(planned.segments.len(), 1);
    assert!(planned.boundaries.is_empty());
}

#[test]
fn mg_req_0632_boundary_transfers_used_columns_only() {
    let crossings: Vec<(usize, usize, Vec<String>)> = segment(&mixed())
        .boundaries
        .into_iter()
        .map(|crossing| {
            let names = crossing.columns.into_iter().map(|c| c.name).collect();
            (crossing.from, crossing.to, names)
        })
        .collect();
    assert_eq!(
        crossings,
        vec![
            (0, 1, owned(&["id", "amount", "day"])),
            (0, 2, owned(&["day"])),
            (1, 2, owned(&["id", "score"])),
        ]
    );
    let step = planned_step(mixed());
    assert_eq!(
        step["boundaries"][0],
        json!({"from": 0, "to": 1, "columns": ["id", "amount", "day"], "transport": "arrow"})
    );
}

#[test]
fn mg_req_0679_every_boundary_is_streamed_as_arrow() {
    let step = planned_step(mixed());
    let boundaries = step["boundaries"].as_array().unwrap();
    assert_eq!(boundaries.len(), 3);
    for boundary in boundaries {
        assert_eq!(boundary["transport"], json!("arrow"));
    }
    let polars = &step["segments"][1];
    assert_eq!(polars["engine"], json!("polars"));
    assert_eq!(polars["polars_level"], json!("subprocess"));
}

#[test]
fn mg_req_0635_polars_level_fallback() {
    let step = planned_step(mixed());
    assert_eq!(step["segments"][1]["polars_level"], json!("subprocess"));
    assert_eq!(step["segments"][1]["polars_reason"], json!("not_available"));
}

#[test]
fn mg_req_0631_sql_model_is_one_segment() {
    let options = ModelOptions {
        name: "stg_orders".to_owned(),
        path: "code/models/silver/stg_orders.sql".to_owned(),
        publication: Publication::Intermediate,
        options: BTreeMap::new(),
    };
    let identifier = Identifier::parse("mdl_aaaaaaaaaaaaaaaa").unwrap();
    let sql = PlanModel::from_project(&options, &identifier, "SELECT 1\n", &[]);
    let plan = planned(&[sql], &request(&["stg_orders"]));
    let step = &plan.valid().value()["steps"][0];
    assert_eq!(
        step["segments"],
        json!([{"index": 0, "engine": "duckdb", "steps": ["stg_orders"]}])
    );
    assert_eq!(step["boundaries"], json!([]));
}

#[test]
fn mg_req_0747_polars_fields_only_on_polars_segments() {
    let step = planned_step(mixed());
    for segment in step["segments"].as_array().into_iter().flatten() {
        let polars = segment["engine"] == json!("polars");
        assert_eq!(segment.get("polars_level").is_some(), polars);
        assert_eq!(segment.get("polars_reason").is_some(), polars);
    }
}

#[test]
fn mg_req_0304_only_an_intermediate_model_is_not_published() {
    let identifier = Identifier::parse("mdl_aaaaaaaaaaaaaaaa").unwrap();
    let gold = Publication::Gold {
        schema: "shop".to_owned(),
        table: "a".to_owned(),
    };
    for (path, publication, published, steps) in [
        ("a.sql", Publication::Intermediate, false, 1),
        ("a.sql", gold.clone(), true, 1),
        ("a.py", gold, true, 0),
    ] {
        let options = ModelOptions {
            name: "a".to_owned(),
            path: path.to_owned(),
            publication,
            options: BTreeMap::new(),
        };
        let model = PlanModel::from_project(&options, &identifier, "", &["raw.b".to_owned()]);
        assert_eq!((model.published, model.steps.len()), (published, steps));
        assert_eq!(model.model_id, "mdl_aaaaaaaaaaaaaaaa");
        assert_eq!(model.inputs, names(&["raw.b"]));
    }
}
