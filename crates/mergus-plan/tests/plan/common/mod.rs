//! Models and requests shared by the tests.

#![cfg(test)]
#![allow(dead_code, reason = "each test file uses a part of the helpers")]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::path::Path;

pub mod refresh;

use mergus_plan::{Plan, PlanModel, PlanRequest, plan};
use mergus_ports::FileSystem as _;
use mergus_project::{
    Identifier, ModelLanguage, Query, ReadModel, read_layout, read_model_options,
};
use mergus_sim::{SimFileSystem, WrittenModel};
use serde_json::Value;

/// A model `name` that reads `inputs`, whose code names them.
pub fn model(name: &str, inputs: &[&str]) -> PlanModel {
    PlanModel {
        name: name.to_owned(),
        model_id: format!(
            "mdl_{:a<16}",
            name.replace('_', "").get(..10).unwrap_or(name)
        ),
        code: format!("model {name} reads {}\n", inputs.join(", ")),
        config: BTreeMap::from([("refresh".to_owned(), Value::from("full"))]),
        inputs: inputs
            .iter()
            .map(|input| (local(input), (*input).to_owned()))
            .collect(),
        published: false,
        steps: Vec::new(),
    }
}

/// The name that the models of these tests read the table `input` by.
pub fn local(input: &str) -> String {
    input.replace('.', "_")
}

/// The names `names` as a set.
pub fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// A request for `selected` in the environment `dev`, before the first load of the raw table
/// of [`shop`].
pub fn request(selected: &[&str]) -> PlanRequest {
    let mut request = PlanRequest::new("0.1.0", "dev", names(selected));
    request.versions.insert("raw.orders".to_owned(), None);
    // A result in work is enough: the store holds none.
    request.stores = false;
    request
}

/// `request` with `max_parallel` set to `max`.
pub fn with_max(mut request: PlanRequest, max: u32) -> PlanRequest {
    request.max_parallel = NonZeroU32::new(max).unwrap();
    request
}

/// The plan of `models` for `request`.
pub fn planned(models: &[PlanModel], request: &PlanRequest) -> Plan {
    plan(models, request).unwrap()
}

/// The project `raw.orders -> stg_orders -> fact_sales <- dim_customer`.
pub fn shop() -> Vec<PlanModel> {
    vec![
        model("stg_orders", &["raw.orders"]),
        model("dim_customer", &[]),
        model("fact_sales", &["dim_customer", "stg_orders"]),
    ]
}

/// The fingerprint of the step of `name` in `plan`.
pub fn fingerprint_of(plan: &Plan, name: &str) -> String {
    plan.document()
        .steps
        .iter()
        .find(|step| step.model == name)
        .map(|step| step.fingerprint.clone())
        .unwrap()
}

/// The `(model, parallel_group)` of each step of `plan`, in order.
pub fn groups(plan: &Plan) -> Vec<(String, i64)> {
    plan.document()
        .steps
        .iter()
        .map(|step| (step.model.clone(), step.parallel_group))
        .collect()
}

/// A step `name` on `engine` that outputs `columns`, each `<name> <DuckDB type>`, and reads
/// `reads` as `(step, column)`.
pub fn step(
    name: &str,
    engine: mergus_plan::Engine,
    columns: &[&str],
    reads: &[(&str, &str)],
) -> mergus_plan::ModelStep {
    mergus_plan::ModelStep {
        name: name.to_owned(),
        engine,
        columns: columns
            .iter()
            .map(|column| {
                let (name, data_type) = column.split_once(' ').unwrap();
                mergus_plan::OutputColumn {
                    name: name.to_owned(),
                    data_type: data_type.to_owned(),
                }
            })
            .collect(),
        reads: reads
            .iter()
            .map(|(step, column)| mergus_plan::ColumnRead {
                step: (*step).to_owned(),
                column: (*column).to_owned(),
            })
            .collect(),
    }
}

/// The model `name`, with no input, made of `steps`.
pub fn with_steps(name: &str, steps: Vec<mergus_plan::ModelStep>) -> PlanModel {
    let mut made = model(name, &[]);
    made.steps = steps;
    made
}

/// What the project reader gives of the model that `written` says, with the code `definition` and
/// the tests `tests`.
pub fn read(written: &WrittenModel, definition: &str, tests: &[&str]) -> ReadModel {
    let files = SimFileSystem::new();
    let root = Path::new("/project");
    let raw = ["raw.b", "raw.c"].map(|table| WrittenModel::external(table, &["id: int64"]));
    for (path, text) in raw.iter().chain([written]).flat_map(WrittenModel::files) {
        let path = root.join(path);
        files.create_dir_all(path.parent().unwrap()).unwrap();
        files.write(&path, text.as_bytes()).unwrap();
    }
    let layout = read_layout(&files, root).unwrap();
    let options = read_model_options(&files, root, &layout).unwrap();
    let model = layout.models.first().unwrap();
    let query = Query {
        names: BTreeMap::new(),
        shaped_by_data: false,
        tree: Value::Null,
    };
    ReadModel {
        options: options.into_iter().next().unwrap(),
        declaration: model.declaration.clone(),
        identifier: Identifier::parse("mdl_aaaaaaaaaaaaaaaa").unwrap(),
        code: definition.to_owned(),
        query: (model.language == ModelLanguage::Sql).then_some(query),
        definition_code: definition.to_owned(),
        tests: tests.iter().map(|test| (*test).to_owned()).collect(),
        inputs: Vec::new(),
    }
}
