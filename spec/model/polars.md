---
id: model-polars
title: Polars models written as free code
crate: mergus-project
phase: "0.11"
status: draft
depends_on: [model-python, model-steps]
---

# Polars models

A `.py` model is Polars code as a person writes it: from the top down, with variables, functions and
classes of any name, or none. It names a table to read it, as SQL does, and its last line is the model.
Nothing else is asked of who writes it.

```python
# models/work/sales/sales_by_segment.py
import polars as pl

def in_usd(sales):
    rated = sales.join(erp__exchange_rates, on="date")
    return rated.with_columns((pl.col("amount") * pl.col("rate")).alias("amount_usd"))

sales = in_usd(erp__sales.filter(pl.col("amount") > 0))
sales.join(clean_customers, on="customer_id").group_by("segment").agg(pl.col("amount_usd").sum())
```

It reads `erp__sales`, `erp__exchange_rates` and the model `clean_customers`.

### MG-REQ-0620 · A Polars model is free code

From phase 0.11 a `.py` model MUST be plain Python that runs from the top down, with no form that Mergus
imposes:

1. MG-REQ-0620.1: no function is required, and none is special. Functions, classes and variables take any
   name, with or without `_`, and `if`, `for`, `with` and `try` are allowed at the top level.
2. MG-REQ-0620.2: what it may import is what MG-REQ-0687.2 says, and nothing else is refused for its style.
3. MG-REQ-0620.3: a file whose last line is a function, as every model of 0.9 and 0.10 is, gets the error of
   MG-REQ-0622.3, whose message shows the same code without the function. There is one form, and no
   setting brings the old one back.
4. MG-REQ-0620.4: `mergus new model --py`, and "New model" in the UI, write `import polars as pl` and one line
   that reads the table it was made from, or a small `pl.LazyFrame` when there is none. Mergus never
   changes the text of a model by itself.

- Kind: behavior
- Verify: test `mg_req_0620_polars_model_is_free_code`
- Depends: MG-REQ-0687, MG-REQ-1304
- Decision: 0176

### MG-REQ-0621 · The tables a Polars model reads are the names it did not make

Mergus MUST find what a `.py` model reads from its syntax tree, without running it, and give the model those
tables and no others:

1. MG-REQ-0621.1: a name read where the code has not surely given it a value yet is a parameter, a model, a
   raw table or a seed, in that order, by the names of MG-REQ-0676.1 without a schema. The scopes are
   Python's: a parameter of a function, a variable of a comprehension and a member of a class are never tables.
2. MG-REQ-0621.2: in `customers = customers.filter(…)` the first reading is the model `customers`; from there
   on the name is the variable. A table read inside a function, a class, a `lambda` or a branch counts.
   A name in a comment or a text does not.
3. MG-REQ-0621.3: a name that is none of these and that the file never makes is a validation error with the
   next free `MG-06xx` code and exit code 1. It names the file, the line, the column and the closest name.
4. MG-REQ-0621.4: a name of Python itself, such as `max`, is always Python's. When the project has a model of
   that name, a warning says that a `.py` model cannot read it by that name.
5. MG-REQ-0621.5: the references of a model, for the map, the order of a run, the cycles (MG-REQ-0375) and
   the fingerprint, are these names, each with its line. A name built while the code runs is not found, so
   the model does not receive it: it fails with an error that says to write the name of the table. No
   table is ever read that the map does not show.
6. MG-REQ-0621.6: a `lib` module reads no table by name; it receives tables from the model that calls it.

- Kind: behavior
- Verify: test `mg_req_0621_polars_inputs_are_free_names`
- Depends: MG-REQ-0611, MG-REQ-0676, MG-REQ-0375
- Decision: 0176

### MG-REQ-0622 · The last line is the output

The output of a `.py` model MUST be the value of its last top-level statement, comments and blank lines
aside, and Mergus MUST NOT guess another:

1. MG-REQ-0622.1: the statement is an expression, such as `summary` or `sales.group_by(…).agg(…)`, or an
   assignment to one name, such as `summary = sales.group_by(…)`.
2. MG-REQ-0622.2: its value is a `LazyFrame` or a `DataFrame` of Polars. Both are accepted alike.
3. MG-REQ-0622.3: any other last statement is a validation error with the next free `MG-06xx` code and exit
   code 1, which says what the last line is, its number, and which variable was the last one to be a table
   as far as the code shows. An expression that gives another type is the error `MG-0627` when it runs, and
   names the type.
4. MG-REQ-0622.4: with either error no row is shown and nothing can be published.

- Kind: behavior
- Verify: test `mg_req_0622_last_line_is_the_output`
- Depends: MG-REQ-0679
- Decision: 0176

### MG-REQ-0623 · The output is computed once, and collect is the author's choice

Mergus MUST compute the output of a `.py` model when it is a `LazyFrame`, in batches (MG-REQ-0679.3), and take
it as it is when it is a `DataFrame`:

1. MG-REQ-0623.1: `.collect()` and every other call that computes at once are accepted anywhere, with no
   warning. Mergus adds none to the text, removes none and computes nothing twice.
2. MG-REQ-0623.2: planning runs the file on empty tables (MG-REQ-0679.2). When the file computes before its
   last line and planning fails, or the columns differ when it runs on the data, that is no error of the
   model: its columns are the ones it gives on the data. `plan` and `validate` say that its columns, and
   those of what reads it, are known when it runs.
3. MG-REQ-0623.3: a table that the code computes before its last line receives every column that the code
   may use. The result is the same as with no column left out (MG-REQ-0632).
4. MG-REQ-0623.4: a model that runs out of memory after such a call is the error of today, whose fix names
   the line of the first one and says that without it the table is computed in batches. What is
   published does not change.

- Kind: behavior
- Verify: test `mg_req_0623_collect_is_accepted_and_never_needed`
- Depends: MG-REQ-0679, MG-REQ-0632
- Decision: 0176

### MG-REQ-0624 · Comments and layout of a Polars model compute nothing

The `code` of a `.py` model in its fingerprint and its definition hash, and the value of each `lib` module it
imports, MUST be the canonical JSON of its syntax tree without positions, so that comments, blank lines,
line ends and spacing change neither. Any other change of the file computes the whole model, as a change of
a `.sql` model does.

- Kind: behavior
- Verify: test `mg_req_0624_python_layout_changes_no_fingerprint`
- Depends: MG-REQ-0611, MG-REQ-0678, MG-REQ-1204
- Decision: 0176

### MG-REQ-0625 · A model is one code, and its parts are only looked at

What a person reads, on a screen, in a message or in the documentation, MUST present a model as one code,
SQL or Polars, and never as a list of steps:

1. MG-REQ-0625.1: the word for a named piece is "part": in SQL a table of the `WITH`, in Polars a top-level
   assignment whose value is a table. No model needs one.
2. MG-REQ-0625.2: `mergus preview <model> --part <name>` shows the rows of one, and replaces `--step`. A
   variable assigned more than once shows its last value; `--line <n>` shows the one of that line.
3. MG-REQ-0625.3: what `print` writes is kept apart from the rows, at most 100 KB, and only shown to who runs the
   model. It is in no log, no journal, no ops table and no event, because it may hold personal data.
4. MG-REQ-0625.4: names of published contracts, such as `step_started`, keep their words.

- Kind: behavior
- Verify: test `mg_req_0625_parts_of_a_model_are_looked_at`
- Depends: MG-REQ-0680
- Decision: 0176
