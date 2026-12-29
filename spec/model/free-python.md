---
id: model-free-python
title: Python models written as free code
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [model-python, model-steps, model-python-environment]
---

# The Python of a model

A Python model is one function that takes its inputs and returns one table (MG-REQ-0610). Inside, and around it in the file, the code is as the person
writes it, with the libraries they have.

```python
# code/models/reports/sales_by_segment.py, of gold.sales_by_segment
import polars as pl

def model(orders, customers):
    orders = pl.DataFrame(orders).lazy().filter(pl.col("amount") > 0)
    return orders.join(pl.DataFrame(customers).lazy(), on="customer_id").group_by("segment").agg(pl.col("amount").sum()).collect()
```

### MG-REQ-0620 · A Python model is free code

- Status: retired
- Reason: a Python model is one function (MG-REQ-0610); what it does inside stays free (MG-REQ-0628) (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0620_python_model_is_free_code`

### MG-REQ-0621 · A Python model reads its tables with DuckDB

- Status: retired
- Reason: a Python model receives its inputs as arguments (MG-REQ-0610) (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0621_python_inputs_are_read_with_duckdb`

### MG-REQ-0622 · The last line is the output

- Status: retired
- Reason: the output of a Python model is what its function returns (MG-REQ-0610) (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0622_last_line_is_the_output`

### MG-REQ-0623 · The output is computed once, and computing early is the author's choice

- Status: retired
- Reason: the columns of a model are declared, so planning knows them, and its result is read once and in batches (MG-REQ-0610.1) (decision 0201).
- Kind: behavior
- Verify: test `mg_req_0623_computing_early_is_accepted_and_never_needed`

### MG-REQ-0624 · Comments and layout of a Python model compute nothing

The `code` of a `.py` model in its fingerprint and its definition hash, and that of each file of its `includes`, MUST be the canonical JSON of its syntax tree without positions, so that comments, blank lines,
line ends and spacing change neither. Any other change of the file computes the whole model, as a change of
a `.sql` model does.

- Kind: behavior
- Verify: test `mg_req_0624_python_layout_changes_no_fingerprint`
- Depends: MG-REQ-0611, MG-REQ-0678, MG-REQ-1204
- Decision: 0176, 0201

### MG-REQ-0625 · A model is one code, and its parts are only looked at

What a person reads, on a screen, in a message or in the documentation, MUST present a model as one code,
SQL or Python, and never as a list of steps:

1. MG-REQ-0625.1: the word for a named piece is "part": in SQL a table of the `WITH`, in Python a
   variable of its function whose value is a table (MG-REQ-0610.1). No model needs one.
2. MG-REQ-0625.2: `mergus preview <model> --part <name>` shows the rows of one, and replaces `--step`. A variable of a function
   shows the value it had when the function returned. A part that can be read only once is not shown, and the answer says why.
3. MG-REQ-0625.3: what `print` writes is kept apart from the rows, at most 100 KB, and only shown to who runs the
   model. It is in no log, no journal, no ops table and no event, because it may hold personal data.
4. MG-REQ-0625.4: names of published contracts, such as `step_started`, keep their words.

- Kind: behavior
- Verify: test `mg_req_0625_parts_of_a_model_are_looked_at`
- Depends: MG-REQ-0680
- Decision: 0176, 0187, 0201

### MG-REQ-0626 · What the model may use is tried with real libraries

In CI, on Linux, macOS and Windows, models MUST train and predict with scikit-learn, XGBoost and
LightGBM, and transform with Polars, pandas, PyArrow, NumPy and DuckDB.

- Kind: process
- Verify: test `mg_req_0626_common_libraries_work`
- Depends: MG-REQ-0610
- Decision: 0187
