//! A model's steps executed as the plan segments them, consecutive DuckDB steps fused into
//! one session and only the columns the plan lets cross a boundary, against its steps
//! executed one by one, each in its own session, every column of each step passed on.
//!
//! `mergus-plan` decides which steps fuse and which columns cross (MG-REQ-0631, MG-REQ-0632).
//! The DuckDB engine runs one SQL per session, so the fused session runs the segment's steps
//! as common table expressions of one query, each named after its step.

use std::path::Path;
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use mergus_engine_duckdb::{Segment, run_segment};
use mergus_engine_polars::{Frame, Step, execute_step};
use mergus_plan::{ColumnRead, Crossing, Engine, ModelStep, OutputColumn, segment};
use mergus_ports::CancelToken;
use mergus_ports::real::{RealFileSystem, RealPython};

use crate::differential::draw::{Draw, orders, orders_schema};
use crate::differential::engines::shared;
use crate::differential::real::{Real, read_ipc, scratch, write, write_ipc};
use crate::differential::rows::{Rows, same_result};

/// The Polars step `score`, which reads the step `twice`.
const MODEL: &str = r#"import polars as pl

def score(twice):
    return twice.with_columns((pl.col("twice") + pl.col("id")).alias("score")).select(
        "id", "score"
    )
"#;

/// Columns, each as its name and its DuckDB type.
type Columns = &'static [(&'static str, &'static str)];

/// The DuckDB steps, in order: name, SQL, output columns. The first reads the model
/// `orders`, each other the step before it.
const SQL: [(&str, &str, Columns); 2] = [
    (
        "usd",
        "SELECT id, amount, rate, amount * rate AS usd FROM orders",
        &[
            ("id", "BIGINT"),
            ("amount", "DOUBLE"),
            ("rate", "DOUBLE"),
            ("usd", "DOUBLE"),
        ],
    ),
    (
        "twice",
        "SELECT id, usd, usd * 2 AS twice FROM usd WHERE usd IS NOT NULL",
        &[("id", "BIGINT"), ("usd", "DOUBLE"), ("twice", "DOUBLE")],
    ),
];

/// Runs the model on the orders of `seed` both ways and compares the results of `score`.
pub fn agree(real: &Real, seed: u64) {
    let root = scratch("fused");
    let work = root.join("work");
    let Some(python) = real.python(&root, &work) else {
        return;
    };
    write(&root.join("models").join("model.py"), MODEL);
    let input = root.join("orders.arrow");
    write_ipc(&input, &orders_schema(), &orders(&Draw::new(seed, 2)));
    let planned = segment(&steps());
    assert_eq!(planned.segments.len(), 2, "{planned:?}");
    let [crossing] = planned.boundaries.as_slice() else {
        panic!("one crossing expected: {planned:?}");
    };
    // Column pruning: of the columns of `twice`, only those `score` reads cross.
    let crossed: Vec<(&str, &str)> = crossing
        .columns
        .iter()
        .map(|column| (column.step.as_str(), column.name.as_str()))
        .collect();
    assert_eq!(
        crossed,
        [("twice", "id"), ("twice", "twice")],
        "{planned:?}"
    );

    let one_by_one = one_by_one(real, &python, &root, &input);
    let fused = fused(real, &python, &root, &input, crossing);
    same_result(
        "fused and pruned / one by one",
        seed,
        false,
        fused,
        one_by_one,
    );
}

/// The steps of the model as the planner reads them.
fn steps() -> Vec<ModelStep> {
    let columns = |columns: &[(&str, &str)]| {
        columns
            .iter()
            .map(|(name, data_type)| OutputColumn {
                name: (*name).to_owned(),
                data_type: (*data_type).to_owned(),
            })
            .collect()
    };
    let reads = |step: &str, names: &[&str]| {
        names
            .iter()
            .map(|column| ColumnRead {
                step: step.to_owned(),
                column: (*column).to_owned(),
            })
            .collect()
    };
    vec![
        ModelStep {
            name: SQL[0].0.to_owned(),
            engine: Engine::Duckdb,
            columns: columns(SQL[0].2),
            reads: Vec::new(),
            detected: Vec::new(),
        },
        ModelStep {
            name: SQL[1].0.to_owned(),
            engine: Engine::Duckdb,
            columns: columns(SQL[1].2),
            reads: reads("usd", &["id", "usd"]),
            detected: Vec::new(),
        },
        ModelStep {
            name: "score".to_owned(),
            engine: Engine::Polars,
            columns: columns(&[("id", "BIGINT"), ("score", "DOUBLE")]),
            reads: reads("twice", &["id", "twice"]),
            detected: Vec::new(),
        },
    ]
}

/// The Arrow schema of DuckDB columns, `BIGINT` or `DOUBLE`.
fn schema(columns: &[(&str, &str)]) -> SchemaRef {
    let fields: Vec<Field> = columns
        .iter()
        .map(|(name, data_type)| {
            let data_type = match *data_type {
                "BIGINT" => DataType::Int64,
                _ => DataType::Float64,
            };
            Field::new(*name, data_type, true)
        })
        .collect();
    Arc::new(Schema::new(fields))
}

/// Every step in its own session, each reading every column of the step before it.
fn one_by_one(real: &Real, python: &RealPython, root: &Path, input: &Path) -> Rows {
    let mut read = ("orders", orders_schema(), input.to_path_buf());
    for (name, sql, columns) in SQL {
        let output = root.join(format!("{name}.arrow"));
        let segment = duckdb(sql, read.clone(), (name, schema(columns), output.clone()));
        run_segment(
            &real.database,
            &RealFileSystem,
            &segment,
            &CancelToken::new(),
        )
        .unwrap();
        read = (name, schema(columns), output);
    }
    let (schema, batches) = read_ipc(&read.2);
    polars(python, root, &schema, batches)
}

/// The DuckDB steps fused into one session, which writes only the columns of `crossing`.
fn fused(real: &Real, python: &RealPython, root: &Path, input: &Path, crossing: &Crossing) -> Rows {
    let ctes: Vec<String> = SQL
        .iter()
        .map(|(name, sql, _)| {
            [
                quote(name),
                " AS (".to_owned(),
                (*sql).to_owned(),
                ")".to_owned(),
            ]
            .concat()
        })
        .collect();
    let crossed: Vec<(&str, &str)> = crossing
        .columns
        .iter()
        .map(|column| (column.name.as_str(), column.data_type.as_str()))
        .collect();
    let names: Vec<String> = crossed.iter().map(|(name, _)| quote(name)).collect();
    let last = SQL[SQL.len() - 1].0;
    let sql = format!(
        // sql: identifiers quoted by quote
        "WITH {} SELECT {} FROM {}",
        ctes.join(", "),
        names.join(", "),
        quote(last)
    );
    let output = root.join("fused.arrow");
    let read = ("orders", orders_schema(), input.to_path_buf());
    let segment = duckdb(&sql, read, (last, schema(&crossed), output.clone()));
    run_segment(
        &real.database,
        &RealFileSystem,
        &segment,
        &CancelToken::new(),
    )
    .unwrap();
    let (schema, batches) = read_ipc(&output);
    polars(python, root, &schema, batches)
}

/// `name` as a DuckDB identifier, in double quotes, each inner quote doubled.
fn quote(name: &str) -> String {
    ["\"", &name.replace('"', "\"\""), "\""].concat()
}

/// A DuckDB segment that runs `sql` on `input`, and writes `output`, each as its name,
/// schema and Arrow IPC file.
fn duckdb(
    sql: &str,
    input: (&str, SchemaRef, std::path::PathBuf),
    output: (&str, SchemaRef, std::path::PathBuf),
) -> Segment {
    Segment {
        sql: sql.to_owned(),
        params: Vec::new(),
        macros: Vec::new(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
        inputs: vec![shared(input.0, input.1, input.2)],
        output: shared(output.0, output.1, output.2),
    }
}

/// The result of the Polars step `score` on the rows of `twice`.
fn polars(
    python: &RealPython,
    root: &Path,
    schema: &SchemaRef,
    batches: Vec<arrow::array::RecordBatch>,
) -> Rows {
    let step = Step {
        model: "model".to_owned(),
        step: "score".to_owned(),
        module: root.join("models").join("model.py"),
        lib: root.join("lib"),
    };
    let inputs = [Frame {
        name: "twice".to_owned(),
        schema: Arc::clone(schema),
        batches,
    }];
    let work = root.join("work");
    let output = execute_step(
        python,
        &RealFileSystem,
        &step,
        &inputs,
        &work,
        &CancelToken::new(),
    )
    .unwrap();
    Rows::of(&output.schema, &output.batches)
}
