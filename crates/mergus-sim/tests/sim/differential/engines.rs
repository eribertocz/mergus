//! A step in DuckDB against the same step in Polars, for steps expressible in both.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use mergus_engine_duckdb::{Boundary, Segment, Table, Transport, run_segment};
use mergus_engine_polars::{Frame, Step, execute_step};
use mergus_ports::real::{RealFileSystem, RealPython};
use mergus_ports::{CancelToken, SqlValue};

use crate::differential::draw::{Draw, orders, orders_schema};
use crate::differential::real::{Real, read_ipc, scratch, write, write_ipc};
use crate::differential::rows::{Rows, same_result};

/// The Polars steps, each the same as one of [`STEPS`].
const MODEL: &str = r#"import polars as pl

def usd(orders):
    return orders.filter(pl.col("amount") > 250.0).select(
        "id", (pl.col("amount") * pl.col("rate")).alias("amount_usd")
    )

def ranked(orders):
    return (
        orders.filter(pl.col("rate").is_not_null())
        .sort(["amount", "id"], descending=[True, False], nulls_last=True)
        .select("id", "amount", "rate")
    )
"#;

/// One step: its name, its DuckDB SQL and parameters, its output columns, and whether its
/// query orders its rows.
struct Sql {
    name: &'static str,
    sql: &'static str,
    params: fn() -> Vec<SqlValue>,
    output: fn() -> SchemaRef,
    ordered: bool,
}

/// The steps, in DuckDB.
const STEPS: [Sql; 2] = [
    Sql {
        name: "usd",
        sql: "SELECT id, amount * rate AS amount_usd FROM orders WHERE amount > ?",
        params: || vec![SqlValue::Double(250.0)],
        output: || {
            Arc::new(Schema::new(vec![
                Field::new("id", DataType::Int64, true),
                Field::new("amount_usd", DataType::Float64, true),
            ]))
        },
        ordered: false,
    },
    Sql {
        name: "ranked",
        sql: "SELECT id, amount, rate FROM orders WHERE rate IS NOT NULL \
              ORDER BY amount DESC NULLS LAST, id",
        params: Vec::new,
        output: orders_schema,
        ordered: true,
    },
];

/// Runs each step on the orders of `seed` in DuckDB and in Polars, and compares the results.
pub fn agree(real: &Real, seed: u64) {
    let root = scratch("engines");
    let work = root.join("work");
    let Some(python) = real.python(&root, &work) else {
        return;
    };
    let module = root.join("models").join("orders.py");
    write(&module, MODEL);
    let input = root.join("orders.arrow");
    let batches = orders(&Draw::new(seed, 1));
    write_ipc(&input, &orders_schema(), &batches);
    let frame = Frame {
        name: "orders".to_owned(),
        schema: orders_schema(),
        batches,
    };
    for step in &STEPS {
        let duckdb = in_duckdb(
            real,
            step,
            &input,
            &root.join(format!("{}.arrow", step.name)),
        );
        let polars = in_polars(&python, &root, &work, step.name, &frame);
        let pair = format!("step `{}` in DuckDB / in Polars", step.name);
        same_result(&pair, seed, step.ordered, duckdb, polars);
    }
}

/// The result of `step` run by DuckDB on the orders at `input`, through `output`.
fn in_duckdb(real: &Real, step: &Sql, input: &Path, output: &Path) -> Rows {
    let segment = Segment {
        sql: step.sql.to_owned(),
        params: (step.params)(),
        macros: Vec::new(),
        catalogs: Vec::new(),
        snapshot: None,
        duckdb_files: Vec::new(),
        postgres: Vec::new(),
        in_place: Vec::new(),
        inputs: vec![shared("orders", orders_schema(), input.to_path_buf())],
        output: shared(step.name, (step.output)(), output.to_path_buf()),
    };
    run_segment(
        &real.database,
        &RealFileSystem,
        &segment,
        &CancelToken::new(),
    )
    .unwrap();
    let (schema, batches) = read_ipc(output);
    Rows::of(&schema, &batches)
}

/// The result of the Polars step `name` of the model, on `frame`.
fn in_polars(python: &RealPython, root: &Path, work: &Path, name: &str, frame: &Frame) -> Rows {
    let step = Step {
        model: "orders".to_owned(),
        step: name.to_owned(),
        module: root.join("models").join("orders.py"),
        lib: root.join("lib"),
    };
    let inputs = [frame.clone()];
    let output = execute_step(
        python,
        &RealFileSystem,
        &step,
        &inputs,
        work,
        &CancelToken::new(),
    )
    .unwrap();
    Rows::of(&output.schema, &output.batches)
}

/// A table at a shared-memory boundary.
pub fn shared(name: &str, schema: SchemaRef, path: PathBuf) -> Table {
    Table {
        name: name.to_owned(),
        schema,
        boundary: Boundary {
            transport: Transport::SharedMemory,
            path,
        },
    }
}
