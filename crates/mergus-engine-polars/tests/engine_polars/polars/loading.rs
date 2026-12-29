//! MG-REQ-0679 and MG-REQ-0619.1: the child calls a step exactly once and computes it exactly
//! once, and a model never shadows another module, whatever its file is named.

use mergus_ports::FileSystem;
use mergus_ports::real::RealFileSystem;

use super::{Kept, Table, column, execute, model, plan, python, read, scratch, write};

const COUNTED: &str = r#"import polars as pl

def counted(joined):
    with open("calls", "a", newline="\n") as file:
        file.write("call\n")

    def mark(series):
        with open("collects", "a", newline="\n") as file:
            file.write("collect\n")
        return series

    return joined.with_columns(pl.col("amount").map_batches(mark, return_dtype=pl.Float64))
"#;

/// A model named like a module of the standard library, which imports that module.
const DATETIME: &str = r#"from datetime import date

def datetime(joined):
    assert date(2026, 1, 1).year == 2026
    return joined
"#;

/// A model named like a module of `lib`, which imports that module.
const HELPERS: &str = r#"from helpers import usd

def helpers(joined):
    return joined.with_columns(usd)
"#;

#[test]
fn mg_req_0679_a_step_is_called_once_and_computed_once() {
    let root = scratch("counted");
    write(&root.join("code/models").join("counted.py"), COUNTED);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let files = Kept::new(&root);
    let counted = model(&root, "counted", "counted", "counted");
    plan(&python, &files, &counted, &work).unwrap();
    let planned = files.last();
    assert_eq!(read(&planned.join("calls")), "call\n");
    assert!(!RealFileSystem.exists(&planned.join("collects")).unwrap());
    execute(
        &python,
        &files,
        &counted,
        &[("joined", &Table::joined())],
        &work,
    )
    .unwrap();
    let executed = files.last();
    assert_ne!(executed, planned);
    assert_eq!(read(&executed.join("calls")), "call\n");
    assert_eq!(read(&executed.join("collects")), "collect\n");
}

#[test]
fn mg_req_0619_model_never_shadows_a_module() {
    let root = scratch("shadowing");
    write(&root.join("code/models").join("datetime.py"), DATETIME);
    write(&root.join("code/models").join("helpers.py"), HELPERS);
    write(
        &root.join("code/lib").join("helpers.py"),
        "import polars as pl\nusd = (pl.col('amount') * pl.col('rate')).alias('amount_usd')\n",
    );
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let joined = Table::joined();
    let run = |file: &str| {
        let model = model(&root, file, file, file);
        let inputs = [("joined", &joined)];
        execute(&python, &RealFileSystem, &model, &inputs, &work).unwrap()
    };
    assert_eq!(column(&run("datetime").batches, "amount"), [10.0, 2.0]);
    assert_eq!(column(&run("helpers").batches, "amount_usd"), [20.0, 1.0]);
}
