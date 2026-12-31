//! Tests of the rejection of tables that depend on themselves (MG-REQ-0375).

use mergus_project::ProjectError;
use mergus_sim::WrittenModel;

use crate::declared::{layout, model, problems};

/// The model `name` that reads `inputs`.
fn reads(name: &str, inputs: &[&str]) -> WrittenModel {
    WrittenModel::sql(name, inputs, &["id: int32"], "SELECT id FROM a")
}

/// The code, the path and the line of each problem of the project of `models`.
fn found(models: &[WrittenModel]) -> Vec<(&'static str, String, Option<usize>)> {
    let problems = problems(layout(models, &[]));
    let shown = problems.iter();
    shown
        .map(|it| (it.code(), it.path().to_owned(), it.line()))
        .collect()
}

#[test]
fn mg_req_0375_model_cycle_rejected() {
    let at = |table: &str| {
        (
            "MG-0659",
            format!("code/models/{table}.model.yaml"),
            Some(3),
        )
    };
    // Two that read each other, one of them of another language, and one that only reads them.
    let python = WrittenModel::python("gold.b", &["gold.a"], &["id: int32"], ("b", "x = 1"));
    let two = [
        reads("gold.a", &["gold.b"]),
        python,
        reads("gold.c", &["gold.a"]),
    ];
    assert_eq!(found(&two), [at("a"), at("b"), at("c")]);
    // One that reads itself, whatever its capitals; a model of raw with its name is another.
    assert_eq!(found(&[reads("gold.a", &["Gold.A"])])[0], at("a"));
    let raw = WrittenModel::external("raw.a", &["id: int32"]);
    let namesake = [reads("gold.a", &["raw.a"]), raw];
    assert!(layout(&namesake, &[]).is_ok());
    let message = problems(layout(&two, &[]))[0].to_string();
    assert_eq!(
        message,
        "`code/models/a.model.yaml` line 3: the table depends on itself, directly or through other \
         tables (Pauta T102)"
    );
}

#[test]
fn mg_req_0375_cycle_reported_with_other_problems() {
    let models = [
        reads("gold.p", &["gold.q"]),
        reads("gold.q", &["gold.p", "gold.nowhere"]),
        model("main.other"),
    ];
    let problems = problems(layout(&models, &[]));
    let codes: Vec<&str> = problems.iter().map(ProjectError::code).collect();
    assert_eq!(codes, ["MG-0659", "MG-0659", "MG-0659", "MG-0318"]);
}
