//! The parts of a preview (MG-REQ-0680): the steps of a `.sql` model as models of their own, the
//! pages of a result on the real DuckDB in memory, and the results a preview keeps.

mod kept;
mod page;

use std::collections::BTreeSet;

use arrow::array::AsArray;
use mergus_cycle::{StepModels, as_text, salted};
use mergus_ports::real::RealSqlParser;
use mergus_ports::{Database, DatabaseLocation, ResultColumn, SqlText, sql};
use mergus_project::{ReadModel, SqlSteps, read_sql_steps};

use crate::run_cycle::fixture::{ERP, database, project, read};

/// A model of four steps: `lists` renames its column, and `sums` reads a raw table and a table
/// expression of its own too.
const TOTALS: &str = "\
WITH base AS (
SELECT id FROM numbers
), lists(ids) AS (
SELECT list(id ORDER BY id) FROM base
), sums AS (
WITH mine AS (SELECT max(amount) AS most FROM sales)
SELECT list_sum(ids) AS total FROM LISTS, mine
)
SELECT total, id FROM sums, base
";

/// The model `totals` and its steps.
#[cfg(test)]
fn totals() -> (ReadModel, SqlSteps) {
    let files = project(&[
        ("code/project.toml", "name = \"sales\"\n"),
        ("code/sources/erp.toml", ERP),
        (
            "code/models/numbers.model.yaml",
            "pauta: 1\nname: intermediate.numbers\ncode: {duckdb: numbers.sql}\n\
             columns: {id: int32}\n",
        ),
        ("code/models/numbers.sql", "SELECT 1 AS id"),
        (
            "code/sources/sales.model.yaml",
            "pauta: 1\nname: raw.sales\nexternal: true\ncolumns: {id: int64, amount: int64}\n",
        ),
        (
            "code/models/totals.model.yaml",
            "pauta: 1\nname: intermediate.totals\n\
             inputs: {numbers: intermediate.numbers, sales: raw.sales}\n\
             code: {duckdb: totals.sql}\ncolumns: {total: \"decimal(38,0)\", id: int32}\n",
        ),
        ("code/models/totals.sql", TOTALS),
    ]);
    let mut models = read(&files).models;
    models.retain(|model| model.options.name == "intermediate.totals");
    let steps = read_sql_steps(TOTALS).unwrap();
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
        "CREATE TABLE sales AS SELECT 5 AS amount",
    ] {
        session.execute(&SqlText::external(setup), &[]).unwrap();
    }
    let query = sql!(
        "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM ({query})",
        query = SqlText::external(query)
    );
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
    assert_eq!(split.up_to(2), BTreeSet::from([0, 1, 2]));
    assert_eq!(split.up_to(3), BTreeSet::from([0, 1, 2, 3]));
    assert_eq!(split.at(4, &RealSqlParser::new()).unwrap(), None);

    let found: Vec<(String, Vec<String>)> = (0..4)
        .map(|position| step(&split, position))
        .map(|step| (step.options.name, step.inputs))
        .collect();
    let expected = [
        ("base", vec!["intermediate.numbers"]),
        ("lists", vec!["base"]),
        ("sums", vec!["lists", "raw.sales"]),
        // The last step is the result of the model, and is named as it.
        ("intermediate.totals", vec!["base", "sums"]),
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
    assert!(!base.options.is_published());
    assert_eq!(rows(&step(&split, 1).code), ["[1, 2]"]);
    assert_ne!(base.definition_code, step(&split, 1).definition_code);
}

/// The steps of a `WITH` read as DuckDB reads them: one that repeats reads an input of its name in
/// its first part, a name of its own is not one of outside, and `É` is not `é`.
#[test]
fn mg_req_0680_3_a_step_reads_what_duckdb_reads() {
    let (mut model, _) = totals();
    let sales = model
        .declaration
        .inputs
        .iter()
        .find(|it| it.local == "sales");
    let mut other = sales.unwrap().clone();
    other.local = "é".to_owned();
    model.declaration.inputs.push(other);
    let steps = read_sql_steps(
        "WITH RECURSIVE Numbers AS (\n\
         SELECT id FROM numbers UNION ALL SELECT id + 1 FROM numbers WHERE id < 3\n\
         ), plain AS (\nSELECT id FROM numbers\n\
         ), own AS (\nWITH plain AS (SELECT 1 AS id) SELECT id FROM plain\n\
         ), \"É\" AS (\nSELECT id FROM own\n\
         )\nSELECT id FROM \"é\"",
    )
    .unwrap();
    let split = StepModels::new(&model, &steps, &RealSqlParser::new()).unwrap();
    let inputs: Vec<Vec<String>> = (0..5).map(|at| step(&split, at).inputs).collect();
    assert_eq!(
        inputs,
        [
            vec!["intermediate.numbers"],
            vec!["Numbers"],
            vec![],
            vec!["own"],
            vec!["raw.sales"],
        ]
    );
    let repeated = step(&split, 0).code;
    let whole =
        "WITH numbers AS (SELECT 1 AS id) SELECT * FROM (<step>)".replace("<step>", &repeated);
    assert_eq!(rows(&whole), ["1", "2", "3"]);
    assert_eq!(step(&split, 1).code, "SELECT id FROM numbers");
}

#[test]
fn mg_req_0680_3_a_held_step_is_written_into_its_readers() {
    let (model, steps) = totals();
    let mut split = StepModels::new(&model, &steps, &RealSqlParser::new()).unwrap();
    split.hold(1);
    let sums = step(&split, 2);
    assert_eq!(sums.inputs, ["base", "raw.sales"]);
    assert_eq!(rows(&sums.code), ["3"]);
    // A step that reads no held one stays as it was.
    assert_eq!(step(&split, 0).code, "SELECT id FROM numbers");
    assert_eq!(step(&split, 3).inputs, ["base", "sums"]);

    // Held steps are read through one another.
    split.hold(2);
    let last = step(&split, 3);
    assert_eq!(last.inputs, ["base", "raw.sales"]);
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
    let described = session
        .describe(&SqlText::external(&text.code), &[])
        .unwrap();
    let types: Vec<String> = described.into_iter().map(|found| found.data_type).collect();
    assert_eq!(types, ["INTEGER", "VARCHAR"]);
}
