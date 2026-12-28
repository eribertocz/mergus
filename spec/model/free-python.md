---
id: model-free-python
title: Python models written as free code
crate: mergus-project
phase: "0.10"
status: draft
depends_on: [model-python, model-steps, model-python-environment]
---

# Python models

A model is written in one of two engines: SQL, or Python. A `.py` model is Python as a person writes it, with the
libraries they have. Mergus adds no syntax and no function of its own. In one sentence: it comes in through DuckDB, is
transformed with anything, and goes out as whatever becomes Arrow.

```python
# models/gold/sales/by_segment.py
import duckdb
import polars as pl

sales = duckdb.sql("FROM raw.shop.orders WHERE amount > 0").pl(lazy=True)
customers = duckdb.sql("FROM intermediate.cleaning.customers").pl(lazy=True)

sales.join(customers, on="customer_id").group_by("segment").agg(pl.col("amount").sum())
```

It reads two tables and delivers one, `gold.sales.by_segment`.

### MG-REQ-0620 · A Python model is free code

From phase 0.10 a `.py` model MUST be plain Python that runs from the top down, with no form that Mergus
imposes:

1. MG-REQ-0620.1: no function is required, and none is special. Functions, classes and variables take any
   name, with or without `_`, and `if`, `for`, `with` and `try` are allowed at the top level.
2. MG-REQ-0620.2: it imports any module that its Python has (MG-REQ-0627) and those of `functions/python/` (MG-REQ-0618). One that is not
   there is the error `MG-0628`, whose fix is the command that installs it in that Python. There is no list of
   libraries, and no version of one is asked for.
3. MG-REQ-0620.3: a file whose last line is a function, as every model of 0.9 and 0.10 is, gets the error of
   MG-REQ-0622.3, whose message shows the same code without the function. There is one form, and no
   setting brings the old one back.
4. MG-REQ-0620.4: `mergus new model --py`, and "New model" in the UI, write code that runs: `import duckdb` and one line
   that reads the table it was made from, or a small table when there is none. Mergus never changes the text of a
   model by itself.

- Kind: behavior
- Verify: test `mg_req_0620_python_model_is_free_code`
- Depends: MG-REQ-0627, MG-REQ-1304
- Decision: 0176, 0187

### MG-REQ-0621 · A Python model reads its tables with DuckDB

When its first line runs, the default connection of `duckdb` MUST hold, ready and read only, the tables that the text
of the model names, by the names of MG-REQ-0388, and no others:

1. MG-REQ-0621.1: Mergus finds them in the syntax tree, without running the model: the base tables of each SQL text
   given to a method of `duckdb` or of a connection, written there or in a variable that is given one text alone,
   and the name given to `table`. In an f-string the name of the table is text, and only the rest may be a value.
2. MG-REQ-0621.2: those names are the references of the model for the map, the order of a run, the cycles (MG-REQ-0375) and the
   fingerprint, each with its line. A name built while the code runs is not found, so its table is not there: the
   error says to write the name in the text. No table is ever read that the map does not show.
3. MG-REQ-0621.3: a name that is no table of the project and no variable of the code is a validation error with the next free
   `MG-06xx` code and exit code 1. It names the file, the line and the closest name. As in DuckDB, a
   table goes before a variable of the same name; a warning says so when the code has both.
4. MG-REQ-0621.4: every table is that of one manifest and one version of raw for the whole run, and may be read as
   many times as the code wants.
5. MG-REQ-0621.5: `duckdb.connect(":default:")` is that same connection. `duckdb.connect()` and `duckdb.connect(":memory:")` are
   new and empty, for the author's own work. The model is given no address and no key of a store (MG-REQ-0688), so
   no connection reaches one, and the error of trying says which connections there are.
6. MG-REQ-0621.6: the parameters of `model/parameters.md` are variables of the default connection, read with
   `getvariable('<name>')`, which is DuckDB's.
7. MG-REQ-0621.7: a lazy table of Polars that comes from a connection cannot be read again by that same connection. DuckDB's
   error is told with its two ways out: `.collect()` before, or `duckdb.connect()` for the second query.
8. MG-REQ-0621.8: a module of `functions/python/` reads no table by name; it receives tables from the model that calls it.
9. MG-REQ-0621.9: those tables are read only. `UPDATE`, `DELETE`, `INSERT`, `DROP` or `CREATE OR REPLACE` on one fails, with DuckDB's error. The author may create any table in a
   connection of their own, and it ends with the model: only Mergus creates and changes tables of the stores, and what the model delivers is its last line.

- Kind: behavior
- Verify: test `mg_req_0621_python_inputs_are_read_with_duckdb`
- Depends: MG-REQ-0388, MG-REQ-0611, MG-REQ-0375
- Decision: 0176, 0187

### MG-REQ-0622 · The last line is the output

The output of a `.py` model MUST be the value of its last top-level statement, comments and blank lines
aside, and Mergus MUST NOT guess another:

1. MG-REQ-0622.1: the statement is an expression, such as `summary` or `sales.group_by(…).agg(…)`, or an
   assignment to one name, such as `summary = sales.group_by(…)`.
2. MG-REQ-0622.2: its value is any object that becomes Arrow, given at once or in batches: one with the stream interface of
   Arrow (`__arrow_c_stream__`), as the tables of PyArrow, Polars, pandas and DuckDB and a `RecordBatchReader` have,
   or a `LazyFrame` of Polars. There is no list of libraries.
3. MG-REQ-0622.3: any other last statement is a validation error with the next free `MG-06xx` code and exit
   code 1, which says what the last line is, its number, and which variable was the last one to be a table
   as far as the code shows. An expression that gives another type is the error `MG-0627` when it runs. It names
   the type and the way to make a table of it: an array needs the names of its columns, and a generator of batches
   needs its schema.
4. MG-REQ-0622.4: with either error, and when a batch fails, no row is shown and nothing can be published.
5. MG-REQ-0622.5: when a column that was `DECIMAL` in a table it reads goes out with the same name as a floating
   number, as pandas makes it, a warning names the column and says that its amounts are no longer exact.

- Kind: behavior
- Verify: test `mg_req_0622_last_line_is_the_output`
- Depends: MG-REQ-0679
- Decision: 0176, 0187

### MG-REQ-0623 · The output is computed once, and computing early is the author's choice

Mergus MUST read the output of a `.py` model once, in batches (MG-REQ-0679.3), and compute it when it is lazy:

1. MG-REQ-0623.1: `.collect()`, `.df()` and every other call that computes at once are accepted anywhere, with no
   warning. Mergus adds none to the text, removes none and computes nothing twice.
2. MG-REQ-0623.2: planning runs the file on empty tables (MG-REQ-0679.2). When planning fails, as training on no rows does, or
   the columns differ when it runs on the data, that is no error of the
   model: its columns are the ones it gives on the data. `plan` and `validate` say that its columns, and
   those of what reads it, are known when it runs.
3. MG-REQ-0623.3: each table brings the columns that the queries of the model name, and all of them where a query does not
   say. The result is the same as with no column left out (MG-REQ-0632).
4. MG-REQ-0623.4: a model that runs out of memory after computing early is the error of today, whose fix names
   the line of the first such call and says that without it the table is computed in batches. What is
   published does not change.

- Kind: behavior
- Verify: test `mg_req_0623_computing_early_is_accepted_and_never_needed`
- Depends: MG-REQ-0679, MG-REQ-0632
- Decision: 0176, 0187

### MG-REQ-0624 · Comments and layout of a Python model compute nothing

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
SQL or Python, and never as a list of steps:

1. MG-REQ-0625.1: the word for a named piece is "part": in SQL a table of the `WITH`, in Python a top-level
   assignment whose value is an output of MG-REQ-0622.2. No model needs one.
2. MG-REQ-0625.2: `mergus preview <model> --part <name>` shows the rows of one, and replaces `--step`. A
   variable assigned more than once shows its last value; `--line <n>` shows the one of that line. A part that can be
   read only once is shown in a run of its own.
3. MG-REQ-0625.3: what `print` writes is kept apart from the rows, at most 100 KB, and only shown to who runs the
   model. It is in no log, no journal, no ops table and no event, because it may hold personal data.
4. MG-REQ-0625.4: names of published contracts, such as `step_started`, keep their words.

- Kind: behavior
- Verify: test `mg_req_0625_parts_of_a_model_are_looked_at`
- Depends: MG-REQ-0680
- Decision: 0176, 0187

### MG-REQ-0626 · What the model may use is tried with real libraries

In CI, on Linux, macOS and Windows, models confined as MG-REQ-0688 says MUST train and predict with scikit-learn, XGBoost and
LightGBM, and transform with Polars, pandas, PyArrow, NumPy and DuckDB. A library that needs what the confinement denies,
such as another process, is named in the documentation with its way out.

- Kind: process
- Verify: test `mg_req_0626_common_libraries_work_confined`
- Depends: MG-REQ-0620, MG-REQ-0688
- Decision: 0187
