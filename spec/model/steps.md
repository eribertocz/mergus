---
id: model-steps
title: Model steps, one dialect each, in one file
crate: mergus-project
phase: "0.9"
status: draft
depends_on: [project-layout, model-sql]
---

# Model steps

A model is a list of steps. Each step is one transformation in one dialect, DuckDB SQL or
Polars, and starts from the step before it. The user writes only the transformations; Mergus
writes everything around them. A model whose steps are all DuckDB is a `.sql` file; a model
with any Polars step is a `.py` file. The two forms hold the same steps:

```sql
-- models/work/sales/sales_by_customer.sql
-- Parse the date
WITH _step1 AS (
    SELECT *, try_strptime(date_text, '%d/%m/%Y')::DATE AS sale_date
    FROM erp__sales
)
SELECT customer, SUM(amount) AS total
FROM _step1
GROUP BY ALL
```

```python
# models/work/sales/sales_by_customer.py
import duckdb
import polars as pl

# Parse the date
_step1 = duckdb.sql("""
    SELECT *, try_strptime(date_text, '%d/%m/%Y')::DATE AS sale_date
    FROM erp__sales
""").pl(lazy=True)

_step2 = (
    _step1
    .filter(pl.col("amount") > 0)
)

_step3 = duckdb.sql("""
    SELECT customer, SUM(amount) AS total
    FROM _step2
    GROUP BY ALL
""").pl(lazy=True)
```

A model file is a notation that Mergus reads. Mergus never imports or executes it.

### MG-REQ-0671 · A model is an ordered list of steps

Every model MUST be an ordered list of one or more steps. Each step has a name, an engine
(`duckdb` or `polars`), a text and an optional title. The output of the last step is the
model:

1. MG-REQ-0671.1: in a `.sql` file, each top-level common table expression is a step, in the
   order written, and the final `SELECT` is the last step. A `.sql` file without a top-level
   `WITH` is a model of one step. A common table expression written inside a step belongs to
   that step and is not a step.
2. MG-REQ-0671.2: in a `.py` file, each top-level assignment is a step, in the order written
   (MG-REQ-0673).
3. MG-REQ-0671.3: a top-level `WITH RECURSIVE` is a validation error with the next free
   `MG-06xx` code and exit code 1, with the fix "write the recursive expression inside a
   step".
4. MG-REQ-0671.4: a file with no step is a validation error with the next free `MG-06xx` code
   and exit code 1. Its message says that a model needs at least one step.
5. MG-REQ-0671.5: the title of a step is the block of comment lines written directly before
   it, without the comment marker (`--` or `#`). Comments inside a step's text belong to the
   text.

- Kind: behavior
- Verify: test `mg_req_0671_model_is_ordered_steps`
- Decision: 0106

### MG-REQ-0672 · Step names

Every step MUST have a name that is unique in its model. Mergus MUST name a step
`_step<N>`, where N is its position counted from 1, until the user names it:

1. MG-REQ-0672.1: a name the user gives matches `^[a-z][a-z0-9_]*$`, differs from every other
   step of the model, and differs from every model, raw table and seed of the project as
   code names them (MG-REQ-0307). Names starting with `_step` are reserved for Mergus.
2. MG-REQ-0672.2: the last step is always named `_step<N>`. In a `.sql` file its name is not
   written. The user renames the result by renaming the model.
3. MG-REQ-0672.3: a step named `_step<M>` at a position other than M is a validation error.
   So are a name that breaks MG-REQ-0672.1 and a name used twice. Each has its own next free
   `MG-06xx` code and exit code 1, and names the file, the line and the expected name.

- Kind: behavior
- Verify: test `mg_req_0672_step_names_checked`
- Decision: 0106

### MG-REQ-0673 · The Python form

A `.py` model MUST hold only the import lines, comments and one assignment per step. Any
other statement MUST be a validation error:

1. MG-REQ-0673.1: the import lines are `import duckdb` when the model has a DuckDB step and
   `import polars as pl` when it has a Polars step, in that order, and no other.
2. MG-REQ-0673.2: a DuckDB step is `<name> = duckdb.sql(<literal>).pl(lazy=True)`, where the
   literal is one string literal and the step's text is its value. An f-string, a
   concatenation or any other expression in its place is a validation error.
3. MG-REQ-0673.3: a Polars step is `<name> = <expression>`, and the step's text is the
   expression (MG-REQ-0675).
4. MG-REQ-0673.4: a function, a class, a loop, a condition, a `with` or `try` block, an
   assignment to several names, an augmented assignment, a bare expression, a missing or
   extra import, and any other statement are each a validation error with the next free
   `MG-06xx` code and exit code 1. It names the file and the line, and says that a model
   holds only steps.
5. MG-REQ-0673.5: a Python syntax error is a validation error with the next free `MG-06xx`
   code and exit code 1. It names the file, the line and the column, and gives Python's
   message.

- Kind: behavior
- Verify: test `mg_req_0673_python_form_holds_only_steps`
- Decision: 0106

### MG-REQ-0674 · A DuckDB step is one query

The text of a DuckDB step MUST be exactly one query statement, as MG-REQ-0601 defines.
MG-REQ-0307, MG-REQ-0308, MG-REQ-0373 and MG-REQ-0374 apply to each DuckDB step, in a `.sql`
file and in a `.py` file alike. Run parameters are bound (MG-REQ-0603), and Mergus obtains
the step's output schema by preparing it (MG-REQ-0604).

- Kind: behavior
- Verify: test `mg_req_0674_duckdb_step_is_one_checked_query`
- Decision: 0106

### MG-REQ-0675 · A Polars step is one Polars expression

The text of a Polars step MUST be one Python expression built only from the Polars library
and the names of MG-REQ-0676. Mergus MUST check it on the syntax tree, without executing it:

1. MG-REQ-0675.1: the expression may contain names, attribute access, calls with positional
   and keyword arguments, number, string, bytes, boolean and `None` literals, lists, tuples,
   sets, dictionaries, subscripts, slices, and unary, binary, boolean and comparison
   operators.
2. MG-REQ-0675.2: a name is `pl`, `True`, `False`, `None` or a name of MG-REQ-0676.
3. MG-REQ-0675.3: a `lambda`, a comprehension, a generator expression, an f-string, a
   conditional expression, an assignment expression, `await`, `yield`, a starred argument, a
   `**` argument, and an attribute whose name starts with `_` are rejected.
4. MG-REQ-0675.4: these attribute names are rejected wherever they appear: names starting
   with `read_`, `scan_`, `write_`, `sink_`, `collect`, `map_` or `register_`; and `fetch`,
   `apply`, `pipe`, `deserialize`, `to_pandas`, `to_arrow`, `to_dicts`, `to_numpy`,
   `DataFrame`, `SQLContext`, `Config`, `api` and `plugins`. `pl.sql` is rejected.
5. MG-REQ-0675.5: the method `sql` is allowed with one string literal as its only argument.
   Its query may name only the relation `self` and may call no table function.
6. MG-REQ-0675.6: each rejection is a validation error with the next free `MG-06xx` code and
   exit code 1. It names the file, the step, the line and the rejected construct, and says
   that a Polars step is one Polars expression.
7. MG-REQ-0675.7: the value of the expression must be a LazyFrame; MG-REQ-0679 checks it.

- Kind: behavior
- Verify: test `mg_req_0675_polars_step_is_one_expression`
- Decision: 0106

### MG-REQ-0676 · Each step starts from the one before

Every step after the first MUST read the step directly before it. A step MAY also read
earlier steps, models, raw tables and seeds, and nothing else:

1. MG-REQ-0676.1: a name in a step resolves to an earlier step of the same model, a model, a
   raw table or a seed, in that order. Raw tables and seeds are named without the schema:
   `erp__sales` for `raw.erp__sales`, `seed__countries` for `raw.seed__countries`.
2. MG-REQ-0676.2: the first step reads at least one model, raw table or seed.
3. MG-REQ-0676.3: a step that does not read the step before it, a first step that reads no
   project relation, and a step that names itself or a later step are each a validation
   error with its own next free `MG-06xx` code and exit code 1. Each names the file, the
   step, the line and the name the step is expected to read.
4. MG-REQ-0676.4: an unresolved name is the error of MG-REQ-0307. The closest match is the
   known name with the smallest edit distance (Levenshtein), ties broken by name order. A
   name farther than 3 edits from every known name gets no suggestion.
5. MG-REQ-0676.5: the references of a model, for MG-REQ-0375, are the models its steps name.
   The line of a reference is the line of the name in the step.

- Kind: behavior
- Verify: test `mg_req_0676_steps_chain_and_resolve`
- Decision: 0106

### MG-REQ-0677 · One canonical file per list of steps

Mergus MUST write a model as a `.sql` file when every step is DuckDB and as a `.py` file
otherwise. The same list of steps MUST always give the same bytes, and reading a written
file MUST give back the same names, engines, texts and titles:

1. MG-REQ-0677.1: `mergus fmt` and every step operation of MG-REQ-0377 write this form. When
   the form changes, the file with the other extension is removed in the same operation. The
   model's name and identifier (MG-REQ-0368) do not change.
2. MG-REQ-0677.2: a step's text is stored without its common leading indentation and without
   trailing blank lines, and is written indented by four spaces. A Polars step is written
   between `<name> = (` and `)`. A DuckDB step in a `.py` file is written between
   `<name> = duckdb.sql("""` and `""").pl(lazy=True)`, with the prefix `r` before the quotes
   when the text holds a backslash. A DuckDB step in a `.sql` file is written between
   `<name> AS (` and `)`, the first after `WITH` and the others after a comma; the last step
   is written bare.
3. MG-REQ-0677.3: a title is written directly before its step, each line after `-- ` in a
   `.sql` file and after `# ` in a `.py` file. One blank line separates the steps of a `.py`
   file and separates the imports from the first step.
4. MG-REQ-0677.4: a DuckDB step whose text holds `"""` is a validation error with the next
   free `MG-06xx` code and exit code 1.
5. MG-REQ-0677.5: validation accepts a file written by hand in either form with any layout
   that gives the same syntax tree, including a `.py` file whose steps are all DuckDB. Two
   files of one model, `.sql` and `.py`, are a validation error with the next free `MG-06xx`
   code and exit code 1.

- Kind: behavior
- Verify: test `mg_req_0677_steps_round_trip_both_forms`
- Decision: 0106

### MG-REQ-0678 · The code of a model is its steps

For the fingerprint (MG-REQ-0711) and the definition hash, the code of a model MUST be the
list of its steps, each with its name, its engine and its text. The file's extension, its
layout, the import lines and the titles MUST NOT change the fingerprint.

- Kind: behavior
- Verify: test `mg_req_0678_fingerprint_ignores_file_form`
- Decision: 0106

### MG-REQ-0679 · Polars steps are planned and run in a child process

Mergus MUST obtain a Polars step's output schema, and run the step, by evaluating its
expression in a Python child process started through the Python port:

1. MG-REQ-0679.1: the child's environment is only the allowlisted one of MG-REQ-0006, and
   its working directory is the step's own directory under the run's work directory, fresh
   for each step and each run. The child runs a program that Mergus writes: it imports
   `polars` as `pl`, binds each name the step reads to a LazyFrame, and evaluates the step's
   expression. The child never reads the model file.
2. MG-REQ-0679.2: for planning, each name is an empty LazyFrame with its input's schema. The
   child writes the schema of the result as a zero-row Arrow IPC file in its working
   directory, and Mergus reads the output schema from that file.
3. MG-REQ-0679.3: for execution, each name is a lazy scan of a file that Mergus writes in
   that directory, and the child writes the result to a file there without holding the whole
   table in memory.
4. MG-REQ-0679.4: an exception while the expression is evaluated or its result is written,
   and a result that is not a LazyFrame, are a typed error with the next free `MG-06xx` code
   and exit code 1. It names the model, the step, and the exception's type and message. A
   child that cannot import `polars`, and a project where no interpreter is found (the
   configured `[python] interpreter`, the project's `.venv`, then `python3` on the search
   path), share another next free `MG-06xx` code and exit code 1, with the fix "set
   `[python] interpreter` or create the project's `.venv` with polars".

- Kind: behavior
- Verify: test `mg_req_0679_polars_step_evaluated_in_child`
- Decision: 0106
- Depends: MG-REQ-0006

### MG-REQ-0680 · Preview of any step on all rows

`mergus preview <model> [--step <name>]` MUST show the output of the named step, or of the
last step, computed in work on all the rows of its inputs, never on a sample. It MUST never
publish:

1. MG-REQ-0680.1: the output is the step's columns with their types, its row count, and its
   rows. The rows are read on demand, `--limit <n>` (default 100) from `--offset <n>`
   (default 0), without loading the rest.
2. MG-REQ-0680.2: a step that fails gives the error of that step: the model, the step, the
   engine's message with the value that failed when the engine gives it, and exit code 1.
   The steps after it are not computed.
3. MG-REQ-0680.3: the result of a step is kept in work under the fingerprint of the steps up
   to it and of their inputs. A later preview reuses it when that fingerprint is unchanged,
   so a change to a step recomputes only that step and the ones after it.
4. MG-REQ-0680.4: with `--json` the command emits the same content as events (MG-REQ-0010).

- Kind: behavior
- Verify: test `mg_req_0680_preview_step_on_all_rows`
- Decision: 0106
