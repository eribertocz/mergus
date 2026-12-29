//! A step in DuckDB against the same step in Polars, for steps expressible in both.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use arrow::array::RecordBatch;
use arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use mergus_engine_duckdb::{Boundary, Segment, Table, Transport, run_segment};
use mergus_engine_polars::{
    Input, Model, Output, Parameter, Rows as ReadRows, Source, Step, execute_model,
};
use mergus_ports::real::{RealFileSystem, RealPython};
use mergus_ports::{CancelToken, Message, PortError, SqlText, SqlValue};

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
    let module = root.join("code/models").join("orders.py");
    write(&module, MODEL);
    let input = root.join("orders.arrow");
    let batches = orders(&Draw::new(seed, 1));
    write_ipc(&input, &orders_schema(), &batches);
    let frame = Frame {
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
        let polars = in_polars(&python, &root, ("orders", step.name, "orders"), &frame);
        let pair = format!("step `{}` in DuckDB / in Polars", step.name);
        same_result(&pair, seed, step.ordered, duckdb, polars);
    }
}

/// The result of `step` run by DuckDB on the orders at `input`, through `output`.
fn in_duckdb(real: &Real, step: &Sql, input: &Path, output: &Path) -> Rows {
    let segment = Segment {
        sql: SqlText::external(step.sql),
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

/// The result of the Polars step `name` of the file `code/models/<file>.py` of `root`, whose
/// parameter `reads` reads `frame`. Both cross between the processes as streams.
pub fn in_polars(
    python: &RealPython,
    root: &Path,
    (file, name, reads): (&str, &str, &str),
    frame: &Frame,
) -> Rows {
    mergus_sim::allow_confined(python, root).unwrap();
    let model = Model {
        name: file.to_owned(),
        module: root.join("code/models").join(format!("{file}.py")),
        lib: root.join("code/lib"),
        steps: vec![Step {
            name: name.to_owned(),
            parameters: vec![Parameter {
                name: reads.to_owned(),
                source: Source::Input(reads.to_owned()),
            }],
        }],
    };
    let input: Box<dyn Input> = Box::new(frame.clone());
    let inputs = [(reads.to_owned(), input)].into();
    let mut output = Frame {
        schema: Arc::new(Schema::empty()),
        batches: Vec::new(),
    };
    execute_model(
        python,
        &RealFileSystem,
        &model,
        &inputs,
        &mut output,
        &root.join("work"),
        &CancelToken::new(),
    )
    .unwrap();
    Rows::of(&output.schema, &output.batches)
}

/// A table in memory: an input, or the result, of a Polars model.
#[derive(Clone)]
pub struct Frame {
    pub schema: SchemaRef,
    pub batches: Vec<RecordBatch>,
}

impl Input for Frame {
    fn schema(&self) -> SchemaRef {
        self.schema.clone()
    }

    fn read(&self, columns: &[usize]) -> Result<ReadRows<'_>, PortError> {
        let columns = columns.to_vec();
        Ok(Box::new(self.batches.iter().map(move |batch| {
            batch
                .project(&columns)
                .map_err(|error| PortError::Failed(Message::said(error)))
        })))
    }
}

impl Output for Frame {
    fn start(&mut self, schema: &SchemaRef) -> Result<(), PortError> {
        self.schema = schema.clone();
        Ok(())
    }

    fn write(&mut self, batch: &RecordBatch) -> Result<(), PortError> {
        self.batches.push(batch.clone());
        Ok(())
    }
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
