//! MG-REQ-0679: one child runs every step of a model; its inputs and its result cross as Arrow
//! batches over its pipes, only the columns its plan reads, and no process or file holds them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use arrow::array::{Array, Float64Array, RecordBatch, StringArray};
use arrow::datatypes::SchemaRef;
use mergus_engine_polars::{
    Input, Model, Parameter, Planned, PolarsError, Rows, Source, StepFailure, execute_model,
    model_dir, plan_model,
};
use mergus_ports::real::RealFileSystem;
use mergus_ports::{CancelToken, FileSystem, Message, PortError};

use super::{
    Collected, Kept, Table, batch, column, execute, floats, model, plan, python, reads, scratch,
    write,
};

const MODEL: &str = r#"import os
import polars as pl

def large(orders):
    print("standard output is the model's own")
    os.write(1, b"so is its descriptor")
    return orders.filter(pl.col("amount") >= 10.0).select("id", "amount")

def rated(large, rates):
    return large.join(rates, on="id", how="left")

def sales(rated, large):
    total = large.select(pl.col("amount").sum().alias("total"))
    return rated.join(total, how="cross").sort("id").select("id", "amount", "rate", "total")

def first(joined):
    return joined.head(5)

def kinds(joined):
    return joined.with_columns(
        pl.col("amount").cast(pl.String).cast(pl.Categorical).alias("kind")
    ).select("kind")

def wrong(joined):
    return joined.map_batches(lambda frame: frame.select(pl.lit("a").alias("amount")),
                              schema={"amount": pl.Float64}, projection_pushdown=False)

def exits(joined):
    import sys
    sys.exit(3)

def counts(orders):
    return orders.select(pl.len().cast(pl.Float64).alias("n"))

def counts_some(orders):
    return orders.filter(pl.col("amount") >= 10.0).select(pl.len().cast(pl.Float64).alias("n"))

def ones(orders):
    return orders.with_columns(pl.lit(1.0).alias("n")).select("n")

def one(orders):
    return orders.select(pl.lit(1.0).alias("n"))

def collects_nothing(orders):
    rows = orders.select([]).collect().height
    return orders.select(pl.len().cast(pl.Float64).alias("n") + rows * 0.0)

def numbered(orders):
    # Polars asks the source of the input for no column.
    return orders.with_row_index("i").select(pl.col("i").cast(pl.Float64).alias("n"))

def asks_for_none(orders):
    # What Polars would do if it asked the source of the input for no column.
    import __main__
    read = __main__.sources(orders)[0][0]
    rows = sum(frame.height for frame in read([], None, None, None))
    return pl.LazyFrame({"n": [float(rows)]})

def wanders(joined):
    os.mkdir("inner")
    os.chdir("inner")
    return joined
"#;

/// How many batches of [`ROWS`] rows the input `orders` has.
const BATCHES: u32 = 40;
const ROWS: u32 = 5_000;

/// Orders of four columns, `id` and `amount` from 0 up, in many batches.
#[cfg(test)]
fn orders() -> Table {
    let schema = floats(&["id", "note", "amount", "unused"]);
    let batches = (0..BATCHES)
        .map(|index| {
            let ids: Vec<f64> = (index * ROWS..(index + 1) * ROWS).map(f64::from).collect();
            batch(&schema, &[&ids, &ids, &ids, &ids])
        })
        .collect();
    Table::new(schema, batches)
}

/// The model `sales`, of three steps and two inputs.
#[cfg(test)]
fn sales(root: &Path) -> Model {
    let input = |name: &str| Source::Input(name.to_owned());
    let step = |name: &str| Source::Step(name.to_owned());
    let mut rated = reads("rated", "large", step("large"));
    rated.parameters.push(Parameter {
        name: "rates".to_owned(),
        source: input("rates"),
    });
    let mut sales = reads("sales", "rated", step("rated"));
    sales.parameters.push(Parameter {
        name: "large".to_owned(),
        source: step("large"),
    });
    Model {
        steps: vec![reads("large", "orders", input("orders")), rated, sales],
        ..model(root, "sales", "model", "sales")
    }
}

#[test]
fn mg_req_0679_polars_model_streamed_through_child() {
    let root = scratch("streaming");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let files = Kept::new(&root);
    let model = sales(&root);
    let orders = orders();
    let schema = floats(&["id", "rate"]);
    let rows = batch(&schema, &[&[10.0, 11.0], &[1.5, 2.5]]);
    let rates = Table::new(schema, vec![rows]);
    let schemas = BTreeMap::from([
        ("orders".to_owned(), orders.schema()),
        ("rates".to_owned(), rates.schema()),
    ]);

    // One child plans the three steps and reads no row.
    let cancel = CancelToken::new();
    let planned = plan_model(&python, &files, &model, &schemas, &work, &cancel).unwrap();
    names_what_it_reads(&planned);
    assert!(orders.readings().is_empty());
    one_directory_with_the_copies_alone(&root, 1);

    // One child runs them: each reading has only the columns of the plan.
    let inputs = [("orders", &orders), ("rates", &rates)];
    let output = execute(&python, &files, &model, &inputs, &work).unwrap();
    let asked = |table: &Table| -> BTreeSet<usize> {
        let readings = table.readings();
        readings.concat().into_iter().collect()
    };
    assert_eq!(asked(&orders), BTreeSet::from([0, 2]));
    assert_eq!(asked(&rates), BTreeSet::from([0, 1]));
    assert_eq!(output.schema, Some(planned.schema));
    is_the_right_result(&output.batches);
    one_directory_with_the_copies_alone(&root, 2);
    let dir = model_dir(&work, "sales").unwrap();
    assert!(!RealFileSystem.exists(&dir).unwrap());
}

/// A plan names the columns of each input that its optimized plan reads.
#[cfg(test)]
fn names_what_it_reads(planned: &Planned) {
    let schema = floats(&["id", "amount", "rate", "total"]);
    assert_eq!(*planned.schema, *schema);
    let columns = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let expected = BTreeMap::from([
        ("orders".to_owned(), columns(&["id", "amount"])),
        ("rates".to_owned(), columns(&["id", "rate"])),
    ]);
    assert_eq!(planned.columns, expected);
}

/// The result is right, and comes in batches.
#[cfg(test)]
fn is_the_right_result(batches: &[RecordBatch]) {
    let expected: Vec<f64> = (10..BATCHES * ROWS).map(f64::from).collect();
    assert_eq!(column(batches, "id"), expected);
    assert_eq!(column(batches, "amount"), expected);
    let total: f64 = expected.iter().sum();
    assert_eq!(column(batches, "total"), vec![total; expected.len()]);
    assert!(batches.len() > 1);
    assert!(batches.iter().all(|batch| batch.num_rows() <= 65_536));
}

/// So far `children` children ran, one for each call, and none wrote a row to a file: the
/// directory of each has the copies alone.
#[cfg(test)]
fn one_directory_with_the_copies_alone(root: &Path, children: usize) {
    let kept = RealFileSystem.list_dir(&root.join("kept")).unwrap();
    assert_eq!(kept.len(), children);
    for child in kept {
        let left = RealFileSystem.list_dir(&child).unwrap();
        let names: Vec<_> = left.iter().filter_map(|path| path.file_name()).collect();
        assert_eq!(names, ["lib", "model.py"]);
    }
}

/// An input with no last row.
struct Endless(SchemaRef);

impl Input for Endless {
    fn schema(&self) -> SchemaRef {
        self.0.clone()
    }

    fn read(&self, columns: &[usize]) -> Result<Rows<'_>, PortError> {
        let schema = self
            .0
            .project(columns)
            .map_err(|error| PortError::Failed(Message::said(error)))?;
        let values = Arc::new(Float64Array::from(vec![1.0; 200_000])) as Arc<dyn Array>;
        let batch = RecordBatch::try_new(Arc::new(schema), vec![values; columns.len()])
            .map_err(|error| PortError::Failed(Message::said(error)))?;
        Ok(Box::new(std::iter::repeat_with(move || Ok(batch.clone()))))
    }
}

/// Neither process holds an input: a model that needs five rows of one with no end gets them.
#[test]
fn mg_req_0679_an_input_is_read_only_as_far_as_the_model_needs() {
    let root = scratch("endless");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let input: Box<dyn Input> = Box::new(Endless(floats(&["amount", "rate"])));
    let inputs = BTreeMap::from([("joined".to_owned(), input)]);
    let mut output = Collected::default();
    execute_model(
        &python,
        &RealFileSystem,
        &model(&root, "first", "model", "first"),
        &inputs,
        &mut output,
        &work,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(column(&output.batches, "amount"), [1.0; 5]);
}

/// Each batch of a categorical column has its own dictionary: the result has its values.
#[test]
fn mg_req_0679_a_categorical_result_arrives_as_text() {
    let root = scratch("categorical");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let kinds = model(&root, "kinds", "model", "kinds");
    let planned = plan(&python, &RealFileSystem, &kinds, &work).unwrap();
    let joined = Table::joined();
    let inputs = [("joined", &joined)];
    let output = execute(&python, &RealFileSystem, &kinds, &inputs, &work).unwrap();
    assert_eq!(output.schema.unwrap(), planned.schema);
    let texts: Vec<&StringArray> = output
        .batches
        .iter()
        .filter_map(|batch| batch.column(0).as_any().downcast_ref())
        .collect();
    let texts: Vec<&str> = texts
        .iter()
        .flat_map(|array| array.iter().flatten())
        .collect();
    assert_eq!(texts, ["10.0", "2.0"]);
}

#[test]
fn mg_req_0679_what_a_step_does_to_its_process_keeps_the_report() {
    let root = scratch("restless");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let exits = model(&root, "restless", "model", "exits");
    let error = plan(&python, &RealFileSystem, &exits, &work).unwrap_err();
    assert!(
        matches!(&error, PolarsError::StepFailed { failure: StepFailure::Exception { kind, .. }, .. }
            if kind == "SystemExit"),
        "{error:?}"
    );
    let joined = Table::joined();
    let inputs = [("joined", &joined)];
    let wanders = model(&root, "restless", "model", "wanders");
    let output = execute(&python, &RealFileSystem, &wanders, &inputs, &work).unwrap();
    assert_eq!(column(&output.batches, "amount"), [10.0, 2.0]);
    // A function that does not return what it says fails its step.
    let wrong = model(&root, "restless", "model", "wrong");
    let error = execute(&python, &RealFileSystem, &wrong, &inputs, &work).unwrap_err();
    assert_eq!(error.code(), Some("MG-0627"), "{error:?}");
}

/// A plan that needs no column of an input still sees each of its rows: a batch with no column
/// could lose their number on the way.
#[test]
fn mg_req_0679_a_plan_that_reads_no_column_counts_every_row() {
    let root = scratch("counting");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let rows = BATCHES * ROWS;
    for (step, expected) in [
        ("counts", vec![f64::from(rows)]),
        ("counts_some", vec![f64::from(rows - 10)]),
        ("ones", vec![1.0; rows as usize]),
        ("one", vec![1.0]),
        ("collects_nothing", vec![f64::from(rows)]),
        ("asks_for_none", vec![f64::from(rows)]),
        ("numbered", (0..rows).map(f64::from).collect()),
    ] {
        let orders = orders();
        let mut counting = model(&root, "counting", "model", step);
        counting.steps = vec![reads(step, "orders", Source::Input("orders".to_owned()))];
        let inputs = [("orders", &orders)];
        let output = execute(&python, &RealFileSystem, &counting, &inputs, &work).unwrap();
        let seen = column(&output.batches, "n");
        assert_eq!(seen, expected, "{step}");
    }

    // One batch longer than a frame, sent in parts.
    let all: Vec<f64> = (0..rows).map(f64::from).collect();
    let schema = floats(&["id", "amount"]);
    let long = Table::new(schema.clone(), vec![batch(&schema, &[&all, &all])]);
    let mut numbered = model(&root, "counting", "model", "numbered");
    numbered.steps = vec![reads(
        "numbered",
        "orders",
        Source::Input("orders".to_owned()),
    )];
    let inputs = [("orders", &long)];
    let output = execute(&python, &RealFileSystem, &numbered, &inputs, &work).unwrap();
    assert!(column(&output.batches, "n") == all, "a row is lost");
}
