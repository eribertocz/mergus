//! The parts of a preview (MG-REQ-0680): the steps of a `.sql` model as models of their own, the
//! pages of a result on the real DuckDB in memory, and the results a preview keeps.

mod kept;
mod page;

use std::collections::BTreeSet;

use arrow::array::AsArray;
use mergus_ports::real::RealSqlParser;
use mergus_ports::{Database, DatabaseLocation, ResultColumn};
use mergus_project::{Publication, WrittenStep, read_sql_steps};
use mergus_runtime::{ReadModel, StepModels, as_text, salted};

use crate::inputs::world::{ERP, World};
use crate::run_cycle::fixture::database;

/// A model of five steps: `lists` renames its column, `other` reads no step and no model, and
/// `sums` reads a raw table too.
const TOTALS: &str = "\
WITH base AS (
SELECT id FROM numbers
), lists(ids) AS (
SELECT list(id ORDER BY id) FROM base
), other AS (
WITH mine AS (SELECT 2 AS two) SELECT two FROM mine
), sums AS (
SELECT list_sum(ids) AS total FROM LISTS, (SELECT max(amount) AS most FROM raw.erp__sales)
)
SELECT total, id FROM sums, base
";

/// The model `totals` and its steps.
#[cfg(test)]
fn totals() -> (ReadModel, Vec<WrittenStep>) {
    let world = World::new(&[
        ("project.toml", "name = \"sales\"\n"),
        ("sources/erp.toml", ERP),
        ("models/numbers.sql", "SELECT 1 AS id"),
        ("models/totals.sql", TOTALS),
    ]);
    let mut models = world.read().models;
    models.retain(|model| model.options.name == "totals");
    let steps = read_sql_steps("models/totals.sql", TOTALS).unwrap();
    (models.remove(0), steps)
}

/// The step at `position` of `split`, which has it.
#[cfg(test)]
fn step(split: &StepModels<'_>, position: usize) -> ReadModel {
    split.at(position, &RealSqlParser::new()).unwrap().unwrap()
}

/// The rows of `query` as text, on a DuckDB with a table `base` of the ids 1 and 2 and the raw
/// table of [`TOTALS`].
#[cfg(test)]
fn rows(query: &str) -> Vec<String> {
    let mut session = database().connect(&DatabaseLocation::InMemory).unwrap();
    for setup in [
        "CREATE TABLE base AS SELECT unnest([1, 2]) AS id",
        "CREATE SCHEMA raw",
        "CREATE TABLE raw.erp__sales AS SELECT 5 AS amount",
    ] {
        session.execute(setup, &[]).unwrap();
    }
    // sql: `query` is a query of the test
    let query = format!("SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({query})");
    let batches = session.query_arrow(&query, &[]).unwrap();
    let texts = batches.iter().flat_map(|batch| {
        let column = batch.column(0).as_string::<i32>().clone();
        let texts: Vec<String> = column.iter().flatten().map(str::to_owned).collect();
        texts
    });
    texts.collect()
}

#[test]
fn mg_req_0680_3_a_step_is_a_model_of_what_it_reads() {
    let (model, steps) = totals();
    let split = StepModels::new(&model, &steps, &RealSqlParser::new()).unwrap();
    assert_eq!(split.up_to(0), BTreeSet::from([0]));
    assert_eq!(split.up_to(1), BTreeSet::from([0, 1]));
    assert_eq!(split.up_to(2), BTreeSet::from([2]));
    assert_eq!(split.up_to(3), BTreeSet::from([0, 1, 3]));
    assert_eq!(split.up_to(4), BTreeSet::from([0, 1, 3, 4]));
    assert_eq!(split.at(5, &RealSqlParser::new()).unwrap(), None);

    let found: Vec<(String, Vec<String>)> = (0..5)
        .map(|position| step(&split, position))
        .map(|step| (step.options.name, step.inputs))
        .collect();
    let expected = [
        ("base", vec!["numbers"]),
        ("lists", vec!["base"]),
        ("other", vec![]),
        ("sums", vec!["lists", "raw.erp__sales"]),
        // The last step is the result of the model, and is named as it.
        ("totals", vec!["base", "sums"]),
    ];
    let expected = expected.map(|(name, inputs)| {
        let inputs = inputs.into_iter().map(str::to_owned).collect();
        (name.to_owned(), inputs)
    });
    assert_eq!(found, expected);

    // A step without column names is its own text.
    let base = step(&split, 0);
    assert_eq!(base.code, "SELECT id FROM numbers");
    assert_eq!(base.options.path, model.options.path);
    assert_eq!(base.options.publication, Publication::Intermediate);
    assert_eq!(rows(&step(&split, 1).code), ["[1, 2]"]);
    assert_ne!(base.definition_code, step(&split, 1).definition_code);
}

#[test]
fn mg_req_0680_3_a_held_step_is_written_into_its_readers() {
    let (model, steps) = totals();
    let mut split = StepModels::new(&model, &steps, &RealSqlParser::new()).unwrap();
    split.hold(1);
    let sums = step(&split, 3);
    assert_eq!(sums.inputs, ["base", "raw.erp__sales"]);
    assert_eq!(rows(&sums.code), ["3"]);
    // A step that reads no held one stays as it was.
    assert_eq!(step(&split, 0).code, "SELECT id FROM numbers");
    assert_eq!(step(&split, 4).inputs, ["base", "sums"]);

    // Held steps are read through one another.
    split.hold(3);
    let last = step(&split, 4);
    assert_eq!(last.inputs, ["base", "raw.erp__sales"]);
    assert_eq!(rows(&last.code), ["3", "3"]);
}

#[test]
fn mg_req_0680_3_the_salt_is_part_of_the_definition() {
    let (model, _) = totals();
    assert_eq!(salted(model.clone(), &[]), model);
    let one = salted(model.clone(), &["a".to_owned()]);
    let two = salted(model.clone(), &["b".to_owned()]);
    assert_eq!(one.code, model.code);
    assert_ne!(one.definition_code, model.definition_code);
    assert_ne!(one.definition_code, two.definition_code);
}

#[test]
fn mg_req_0680_a_column_no_run_carries_is_read_as_text() {
    let (mut model, _) = totals();
    model.code = "SELECT 1 AS id, [1, 2] AS id".to_owned();
    let column = |data_type: &str| ResultColumn {
        name: "id".to_owned(),
        data_type: data_type.to_owned(),
    };
    let columns = [column("INTEGER"), column("INTEGER[]")];
    let carried = |column: &ResultColumn| !column.data_type.ends_with("[]");
    let text = as_text(&model, &columns, &carried, &RealSqlParser::new()).unwrap();
    assert_ne!(text.definition_code, model.definition_code);
    let mut session = database().connect(&DatabaseLocation::InMemory).unwrap();
    let described = session.describe(&text.code, &[]).unwrap();
    let types: Vec<String> = described.into_iter().map(|found| found.data_type).collect();
    assert_eq!(types, ["INTEGER", "VARCHAR"]);
}
