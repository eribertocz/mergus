//! MG-REQ-0619: a step is a plain function. A Python test imports it without Mergus, calls it
//! with a LazyFrame built by hand, and gets what Mergus gets on the same data.

use mergus_ports::real::RealFileSystem;

use super::{
    Table, batch, column, execute, floats, model, python, read_ipc, run_script, scratch, write,
};

const MODEL: &str = r#"import polars as pl

def in_usd(joined):
    return joined.with_columns((pl.col("amount") * pl.col("rate")).alias("amount_usd"))
"#;

/// A plain Python test of the step, in the style of pytest, run without Mergus.
const TEST: &str = r#"import site
site.main()
import importlib.util
import sys

import polars as pl


def test_in_usd():
    spec = importlib.util.spec_from_file_location("model", sys.argv[1] if len(sys.argv) > 1 else "../models/model.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    assert "mergus" not in sys.modules
    assert sorted(name for name in vars(module) if not name.startswith("__")) == ["in_usd", "pl"]
    joined = pl.LazyFrame({"amount": [10.0, 2.0, 7.0], "rate": [2.0, 0.5, 1.0]})
    result = module.in_usd(joined)
    assert isinstance(result, pl.LazyFrame)
    result.collect().write_ipc("by_hand.arrow", compression="uncompressed")


test_in_usd()
"#;

#[test]
fn mg_req_0619_step_callable_in_pytest() {
    let root = scratch("plain");
    write(&root.join("code/models").join("model.py"), MODEL);
    let work = root.join("work");
    let Some(python) = python(&root, &work) else {
        return;
    };
    let tests = root.join("code/tests");
    write(&tests.join("test_model.py"), TEST);
    run_script(&python, TEST, &tests);
    let by_hand = read_ipc(&tests.join("by_hand.arrow"));

    let schema = floats(&["amount", "rate"]);
    let rows = batch(&schema, &[&[10.0, 2.0, 7.0], &[2.0, 0.5, 1.0]]);
    let joined = Table::new(schema, vec![rows]);
    let in_usd = model(&root, "sales", "model", "in_usd");
    let inputs = [("joined", &joined)];
    let output = execute(&python, &RealFileSystem, &in_usd, &inputs, &work).unwrap();
    assert_eq!(*output.schema.unwrap(), *by_hand[0].schema());
    for name in ["amount", "rate", "amount_usd"] {
        assert_eq!(
            column(&output.batches, name),
            column(&by_hand, name),
            "{name}"
        );
    }
    assert_eq!(column(&output.batches, "amount_usd"), [20.0, 1.0, 7.0]);
}
